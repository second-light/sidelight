use std::fs;
use std::path::{Path, PathBuf};

use apple_codesign::SigningSettings;
use apple_codesign::cryptography::{InMemoryPrivateKey, PrivateKey};
use rand::rngs::OsRng;
use rcgen::{CertificateParams, DnType, KeyPair, PKCS_RSA_SHA256};
use rsa::RsaPrivateKey;
use rsa::pkcs1::EncodeRsaPublicKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use sha1::{Digest, Sha1};
use x509_certificate::{CapturedX509Certificate, X509Certificate};

use crate::Error;
use crate::developer::DeveloperSession;
use crate::developer::qh::certs::{Cert, Csr};

/// The machine name development certificates are requested under unless another is given (AltStore's, which
/// SideStore and AltStore look for).
const MACHINE_NAME: &str = "AltStore";

/// The certificate and private key apps are signed with: read from PEM files, or this computer's development
/// certificate for a team, made with Apple when it has none.
pub struct CertificateIdentity {
    pub cert: Option<CapturedX509Certificate>,
    pub key: Option<Box<dyn PrivateKey>>,
    machine_id: Option<String>,
    pub serial_number: Option<String>,
    /// The certificate and key as a PKCS#12 file, for apps such as SideStore that sign apps themselves.
    pub p12_data: Option<Vec<u8>>,
    /// Whether Apple made the certificate just now.
    pub new: bool,
}

/// The developer services the identity uses, so tests can stand in for Apple.
trait CertificateService {
    async fn list(&self, team_id: &String) -> Result<Vec<Cert>, Error>;
    async fn submit(&self, team_id: &String, csr: String, machine: &String) -> Result<Csr, Error>;
    async fn revoke(&self, team_id: &String, serial_number: &String) -> Result<(), Error>;
}

impl CertificateService for DeveloperSession {
    async fn list(&self, team_id: &String) -> Result<Vec<Cert>, Error> {
        Ok(self.qh_list_certs(team_id).await?.certificates)
    }

    async fn submit(&self, team_id: &String, csr: String, machine: &String) -> Result<Csr, Error> {
        Ok(self
            .qh_submit_cert_csr(team_id, csr, machine)
            .await?
            .cert_request)
    }

    async fn revoke(&self, team_id: &String, serial_number: &String) -> Result<(), Error> {
        self.qh_revoke_cert(team_id, serial_number).await.map(drop)
    }
}

impl CertificateIdentity {
    fn empty() -> Self {
        Self {
            cert: None,
            key: None,
            machine_id: None,
            serial_number: None,
            p12_data: None,
            new: false,
        }
    }

    /// Reads certificates and keys from PEM files; a later file's certificate or key replaces an earlier one's.
    pub async fn new_with_paths(paths: Option<Vec<PathBuf>>) -> Result<Self, Error> {
        let mut identity = Self::empty();
        for path in paths.unwrap_or_default() {
            for pem in pem::parse_many(fs::read(path)?)? {
                match pem.tag() {
                    "CERTIFICATE" => {
                        identity.cert = Some(CapturedX509Certificate::from_der(pem.contents())?)
                    }
                    "PRIVATE KEY" => {
                        identity.key = Some(Box::new(InMemoryPrivateKey::from_pkcs8_der(
                            pem.contents(),
                        )?))
                    }
                    "RSA PRIVATE KEY" => {
                        identity.key = Some(Box::new(InMemoryPrivateKey::from_pkcs1_der(
                            pem.contents(),
                        )?))
                    }
                    tag => log::debug!("(unhandled PEM tag {}; ignoring)", tag),
                }
            }
        }
        Ok(identity)
    }

    /// This computer's development certificate for `team_id`. Only its key is kept, in
    /// `<config_path>/keys/<team_id>/key.pem`; the certificate is found again among the team's by that key. Without
    /// one, Apple makes a new certificate, first revoking an old one when the team has too many and
    /// `on_certificate_reset` (if given) agrees. `is_export` leaves the PKCS#12 file without a password.
    pub async fn new_with_session(
        session: &DeveloperSession,
        config_path: PathBuf,
        machine_name: Option<String>,
        team_id: &String,
        is_export: bool,
        on_certificate_reset: Option<&mut dyn FnMut() -> bool>,
    ) -> Result<Self, Error> {
        let machine_name = machine_name.unwrap_or_else(|| MACHINE_NAME.to_string());
        Self::from_service(
            session,
            &config_path,
            &machine_name,
            team_id,
            is_export,
            on_certificate_reset,
            || Ok(RsaPrivateKey::new(&mut OsRng, 2048)?),
        )
        .await
    }

    async fn from_service(
        service: &impl CertificateService,
        config_path: &Path,
        machine_name: &String,
        team_id: &String,
        is_export: bool,
        on_certificate_reset: Option<&mut dyn FnMut() -> bool>,
        new_key: impl FnOnce() -> Result<RsaPrivateKey, Error>,
    ) -> Result<Self, Error> {
        let keys = config_path.join("keys").join(team_id);
        fs::create_dir_all(&keys)?;
        let key_path = keys.join("key.pem");

        let mut identity = Self::empty();
        let certs = service.list(team_id).await?;
        let saved = match key_path.exists() {
            true => Some(RsaPrivateKey::from_pkcs8_pem(&fs::read_to_string(
                &key_path,
            )?)?),
            false => None,
        };
        let found = match &saved {
            Some(key) => identity.find_certificate(&certs, key, machine_name)?,
            None => None,
        };
        let (cert, key) = match (found, saved) {
            (Some(cert), Some(key)) => (cert, key),
            _ => {
                let key = new_key()?;
                let cert = identity
                    .request_certificate(
                        service,
                        team_id,
                        machine_name,
                        &certs,
                        &key,
                        on_certificate_reset,
                    )
                    .await?;
                (cert, key)
            }
        };

        let cert_der = cert.cert_content.ok_or(Error::CertificatePemMissing)?;
        let key_der = key.to_pkcs8_der()?;
        if identity.new {
            fs::write(&key_path, key.to_pkcs8_pem(Default::default())?.as_bytes())?;
        }
        let password = match is_export {
            true => "",
            false => identity.machine_id.as_deref().unwrap_or(""),
        };
        identity.p12_data = pkcs12(cert_der.as_ref(), key_der.as_bytes(), password);
        identity.cert = Some(CapturedX509Certificate::from_der(cert_der.as_ref())?);
        identity.key = Some(Box::new(InMemoryPrivateKey::from_pkcs8_der(
            key_der.as_bytes(),
        )?));
        Ok(identity)
    }

    /// The team's certificate made under `machine_name` for this key, if there is one.
    fn find_certificate(
        &mut self,
        certs: &[Cert],
        key: &RsaPrivateKey,
        machine_name: &str,
    ) -> Result<Option<Cert>, Error> {
        let public_key = key.to_public_key().to_pkcs1_der()?;
        for cert in certs {
            let Some(content) = cert
                .cert_content
                .as_ref()
                .filter(|_| cert.machine_name.as_deref() == Some(machine_name))
            else {
                continue;
            };
            if X509Certificate::from_der(content)?
                .public_key_data()
                .as_ref()
                == public_key.as_bytes()
            {
                if let Some(id) = &cert.machine_id {
                    self.machine_id = Some(id.clone());
                }
                self.serial_number = Some(cert.serial_number.clone());
                return Ok(Some(cert.clone()));
            }
        }
        Ok(None)
    }

    /// Asks Apple for a certificate for `key`. Error 7460 means the team has as many as it may: one of `certs` is
    /// revoked to make room (the first Apple agrees to), and the request made again.
    async fn request_certificate(
        &mut self,
        service: &impl CertificateService,
        team_id: &String,
        machine_name: &String,
        certs: &[Cert],
        key: &RsaPrivateKey,
        mut on_certificate_reset: Option<&mut dyn FnMut() -> bool>,
    ) -> Result<Cert, Error> {
        let csr = signing_request(key)?;
        let mut asked = false;
        let request = loop {
            let error = match service.submit(team_id, csr.clone(), machine_name).await {
                Ok(request) => break request,
                Err(error) => error,
            };
            if !matches!(
                error,
                Error::DeveloperApi {
                    result_code: 7460,
                    ..
                }
            ) {
                return Err(error);
            }
            if !asked {
                if let Some(agree) = on_certificate_reset.as_deref_mut()
                    && !agree()
                {
                    return Err(Error::Certificate("Certificate reset cancelled".into()));
                }
                asked = true;
            }
            let mut revoked = false;
            for cert in certs {
                if service.revoke(team_id, &cert.serial_number).await.is_ok() {
                    log::warn!(
                        "Revoked certificate with serial number {}",
                        cert.serial_number
                    );
                    revoked = true;
                    break;
                }
            }
            if !revoked {
                return Err(Error::Certificate(
                    "Too many certificates and failed to revoke any".into(),
                ));
            }
        };

        if let Some(id) = &request.machine_id {
            self.machine_id = Some(id.clone());
        }
        self.serial_number = Some(request.serial_num.clone());
        self.new = true;
        // Expected to be in the team's list straight away.
        service
            .list(team_id)
            .await?
            .into_iter()
            .find(|c| c.certificate_id == request.certificate_id)
            .ok_or(Error::CertificatePemMissing)
    }

    /// Hands the certificate and key to the signer, with Apple's chain and the team ID the certificate names.
    pub fn load_into_signing_settings<'settings, 'slf: 'settings>(
        &'slf self,
        settings: &'settings mut SigningSettings<'slf>,
    ) -> Result<(), Error> {
        let cert = self.cert.clone().ok_or(Error::CertificatePemMissing)?;
        let key = self.key.as_ref().ok_or(Error::CertificatePemMissing)?;
        settings.set_signing_key(key.as_key_info_signer(), cert);
        settings.chain_apple_certificates();
        settings.set_team_id_from_signing_certificate();
        Ok(())
    }

    /// A PKCS#12 file of a PEM certificate (`pems[0]`) and PEM key (`pems[1]`), locked with this identity's machine
    /// ID unless `is_export`; none if either can't be read.
    pub fn create_pkcs12(&self, pems: &[Vec<u8>; 2], is_export: bool) -> Option<Vec<u8>> {
        let cert = pem::parse(&pems[0]).ok()?;
        let key = pem::parse(&pems[1]).ok()?;
        let password = match is_export {
            true => "",
            false => self.machine_id.as_deref().unwrap_or(""),
        };
        pkcs12(cert.contents(), key.contents(), password)
    }
}

/// A certificate signing request for `key`. Apple sets the certificate's own names, so these are placeholders.
fn signing_request(key: &RsaPrivateKey) -> Result<String, Error> {
    let mut params = CertificateParams::new(Vec::new());
    params.alg = &PKCS_RSA_SHA256;
    params.key_pair = Some(KeyPair::from_der(key.to_pkcs8_der()?.as_bytes())?);
    for (kind, value) in [
        (DnType::CountryName, "US"),
        (DnType::StateOrProvinceName, "STATE"),
        (DnType::LocalityName, "LOCAL"),
        (DnType::OrganizationName, "ORGNIZATION"),
        (DnType::CommonName, "CN"),
    ] {
        params.distinguished_name.push(kind, value);
    }
    Ok(rcgen::Certificate::from_params(params)?.serialize_request_pem()?)
}

/// The key and certificate in one PKCS#12 file under the name "plume", the key identified by its SHA-1's first 8
/// bytes.
fn pkcs12(cert_der: &[u8], key_der: &[u8], password: &str) -> Option<Vec<u8>> {
    let cert = p12_keystore::Certificate::from_der(cert_der).ok()?;
    let key_id = Sha1::digest(key_der)[..8].to_vec();
    let chain = p12_keystore::PrivateKeyChain::new(key_der.to_vec(), key_id, vec![cert]);
    let mut store = p12_keystore::KeyStore::new();
    store.add_entry("plume", p12_keystore::KeyStoreEntry::PrivateKeyChain(chain));
    store.writer(password).write().ok()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;
    use crate::developer::qh::certs::{CertsResponse, CsrResponse};

    const IDENTITY: &str =
        include_str!("../../../../apps/plumesign/tests/fixtures/signing/identity.pem");

    /// Apple, scripted: each list and submit takes the next reply; only `revokable` serial numbers can be revoked.
    #[derive(Default)]
    struct Apple {
        lists: RefCell<VecDeque<Vec<Cert>>>,
        submits: RefCell<VecDeque<Result<Csr, Error>>>,
        revokable: Vec<&'static str>,
        calls: RefCell<Vec<String>>,
    }

    impl CertificateService for Apple {
        async fn list(&self, _: &String) -> Result<Vec<Cert>, Error> {
            self.calls.borrow_mut().push("list".into());
            Ok(self.lists.borrow_mut().pop_front().unwrap())
        }

        async fn submit(&self, _: &String, csr: String, machine: &String) -> Result<Csr, Error> {
            assert!(csr.starts_with("-----BEGIN CERTIFICATE REQUEST-----"));
            self.calls.borrow_mut().push(format!("submit {machine}"));
            self.submits.borrow_mut().pop_front().unwrap()
        }

        async fn revoke(&self, _: &String, serial: &String) -> Result<(), Error> {
            let ok = self.revokable.contains(&serial.as_str());
            self.calls
                .borrow_mut()
                .push(format!("revoke {serial} {ok}"));
            if ok { Ok(()) } else { Err(Error::Parse) }
        }
    }

    fn key() -> RsaPrivateKey {
        let pem = &IDENTITY[IDENTITY.find("-----BEGIN PRIVATE KEY").unwrap()..];
        RsaPrivateKey::from_pkcs8_pem(pem).unwrap()
    }

    fn cert(serial: &str, id: &str, machine: Option<&str>, with_content: bool) -> Cert {
        let list: CertsResponse = plist::from_bytes(include_bytes!(
            "../../tests/fixtures/apple/qh-listAllDevelopmentCerts.plist"
        ))
        .unwrap();
        let mut cert = list.certificates[0].clone();
        cert.serial_number = serial.into();
        cert.certificate_id = id.into();
        cert.machine_name = machine.map(Into::into);
        cert.machine_id = Some(format!("machine-of-{serial}"));
        if !with_content {
            cert.cert_content = None;
        }
        cert
    }

    fn csr(id: &str, serial: &str) -> Result<Csr, Error> {
        let reply: CsrResponse = plist::from_bytes(include_bytes!(
            "../../tests/fixtures/apple/qh-submitDevelopmentCSR.plist"
        ))
        .unwrap();
        let mut csr = reply.cert_request;
        csr.certificate_id = id.into();
        csr.serial_num = serial.into();
        csr.machine_id = Some("new-machine".into());
        Ok(csr)
    }

    fn too_many() -> Result<Csr, Error> {
        Err(Error::DeveloperApi {
            url: String::new(),
            result_code: 7460,
            http_code: None,
            message: "too many".into(),
        })
    }

    struct Run {
        identity: Result<CertificateIdentity, Error>,
        key_file: Option<String>,
        asked: usize,
        new_keys: usize,
    }

    /// Runs the identity against `apple`, with a key file holding `saved` and a reset question answered `answer`.
    fn run(apple: &Apple, saved: Option<&str>, answer: Option<bool>, export: bool) -> Run {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "sidelight-certificate-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let key_path = dir.join("keys/TEAM/key.pem");
        if let Some(text) = saved {
            fs::create_dir_all(key_path.parent().unwrap()).unwrap();
            fs::write(&key_path, text).unwrap();
        }
        let (mut asked, mut new_keys) = (0, 0);
        let mut agree = || {
            asked += 1;
            answer.unwrap()
        };
        let reset: Option<&mut dyn FnMut() -> bool> = answer.map(|_| &mut agree as _);
        let identity =
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(CertificateIdentity::from_service(
                    apple,
                    &dir,
                    &"AltStore".to_string(),
                    &"TEAM".to_string(),
                    export,
                    reset,
                    || {
                        new_keys += 1;
                        Ok(key())
                    },
                ));
        let key_file = fs::read_to_string(&key_path).ok();
        fs::remove_dir_all(&dir).unwrap();
        Run {
            identity,
            key_file,
            asked,
            new_keys,
        }
    }

    fn calls(apple: &Apple) -> Vec<String> {
        apple.calls.borrow().clone()
    }

    fn saved_key() -> String {
        key()
            .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
            .unwrap()
            .to_string()
    }

    fn opens_with(identity: &CertificateIdentity, password: &str) -> bool {
        let p12 = identity.p12_data.as_ref().unwrap();
        p12_keystore::KeyStore::from_pkcs12(p12, password).is_ok_and(|s| {
            s.private_key_chain()
                .is_some_and(|(alias, _)| alias == "plume")
        })
    }

    #[test]
    fn saved_key_finds_its_certificate() {
        // A saved key is used as it is: with other line endings, a rewrite would show.
        let crlf = saved_key().replace('\n', "\r\n");
        for (export, saved) in [(false, saved_key()), (true, saved_key()), (false, crlf)] {
            let apple = Apple {
                lists: RefCell::new(
                    [vec![
                        cert("S0", "C0", Some("Elsewhere"), true),
                        cert("S9", "C9", Some("AltStore"), false),
                        cert("S1", "C1", Some("AltStore"), true),
                    ]]
                    .into(),
                ),
                ..Default::default()
            };
            let run = run(&apple, Some(&saved), Some(true), export);
            let id = run.identity.unwrap();
            assert_eq!(calls(&apple), ["list"]);
            assert_eq!(run.key_file, Some(saved));
            assert_eq!(run.new_keys, 0);
            assert!(!id.new && id.cert.is_some() && id.key.is_some());
            assert_eq!(id.serial_number.as_deref(), Some("S1"));
            assert_eq!(id.machine_id.as_deref(), Some("machine-of-S1"));
            let password = if export { "" } else { "machine-of-S1" };
            assert!(opens_with(&id, password) && !opens_with(&id, "wrong"));
            assert_eq!(run.asked, 0);
        }
    }

    #[test]
    fn no_saved_certificate_asks_for_one() {
        // The new key is the saved one, written in the system's line endings; saved in the others, a rewrite shows.
        let written = key().to_pkcs8_pem(Default::default()).unwrap().to_string();
        let crlf = saved_key().replace('\n', "\r\n");
        for saved in [None, Some(saved_key()), Some(crlf)] {
            let apple = Apple {
                lists: RefCell::new(
                    [
                        vec![cert("S1", "C1", Some("Elsewhere"), true)],
                        vec![cert("S1", "C1", None, true), cert("S2", "C2", None, true)],
                    ]
                    .into(),
                ),
                submits: RefCell::new([csr("C2", "S2")].into()),
                ..Default::default()
            };
            let run = run(&apple, saved.as_deref(), None, false);
            let id = run.identity.unwrap();
            assert_eq!(calls(&apple), ["list", "submit AltStore", "list"]);
            assert!(id.new && id.cert.is_some() && id.key.is_some());
            assert_eq!(id.serial_number.as_deref(), Some("S2"));
            assert_eq!(id.machine_id.as_deref(), Some("new-machine"));
            assert_eq!(run.key_file.as_ref(), Some(&written));
            assert_eq!(run.new_keys, 1);
            assert!(opens_with(&id, "new-machine"));
        }
    }

    #[test]
    fn too_many_certificates_revokes_one() {
        let apple = Apple {
            lists: RefCell::new(
                [
                    vec![cert("S1", "C1", None, true), cert("S2", "C2", None, true)],
                    vec![cert("S3", "C3", None, true)],
                ]
                .into(),
            ),
            submits: RefCell::new([too_many(), too_many(), csr("C3", "S3")].into()),
            revokable: vec!["S2"],
            ..Default::default()
        };
        let run = run(&apple, None, Some(true), false);
        assert!(run.identity.unwrap().new);
        assert_eq!(run.asked, 1);
        assert_eq!(run.new_keys, 1);
        assert_eq!(
            calls(&apple),
            [
                "list",
                "submit AltStore",
                "revoke S1 false",
                "revoke S2 true",
                "submit AltStore",
                "revoke S1 false",
                "revoke S2 true",
                "submit AltStore",
                "list"
            ]
        );
    }

    #[test]
    fn refusals() {
        let cases: [(
            Vec<Result<Csr, Error>>,
            Option<bool>,
            Vec<&'static str>,
            &str,
            &[&str],
        ); 5] = [
            (
                vec![too_many()],
                Some(false),
                vec!["S1"],
                "Certificate error: Certificate reset cancelled",
                &["list", "submit AltStore"],
            ),
            (
                vec![too_many()],
                None,
                vec![],
                "Certificate error: Too many certificates and failed to revoke any",
                &["list", "submit AltStore", "revoke S1 false"],
            ),
            (
                vec![Err(Error::DeveloperApi {
                    url: "u".into(),
                    result_code: 7000,
                    http_code: Some(200),
                    message: "no".into(),
                })],
                Some(true),
                vec!["S1"],
                "Developer API error 7000 (HTTP Some(200)): no [URL: u]",
                &["list", "submit AltStore"],
            ),
            (
                vec![csr("C9", "S9")],
                None,
                vec![],
                "Missing certificate PEM data",
                &["list", "submit AltStore", "list"],
            ),
            (
                vec![Err(Error::Parse)],
                None,
                vec![],
                "Failed to parse",
                &["list", "submit AltStore"],
            ),
        ];
        for (submits, answer, revokable, error, want) in cases {
            let apple = Apple {
                lists: RefCell::new([vec![cert("S1", "C1", None, true)], vec![]].into()),
                submits: RefCell::new(submits.into()),
                revokable,
                ..Default::default()
            };
            let run = run(&apple, None, answer, false);
            assert_eq!(
                run.identity.err().map(|e| e.to_string()).as_deref(),
                Some(error)
            );
            assert_eq!(calls(&apple), want);
            assert_eq!(run.key_file, None, "{error}");
        }

        let apple = Apple {
            lists: RefCell::new([vec![]].into()),
            ..Default::default()
        };
        let broken = run(&apple, Some("not a key"), None, false);
        assert!(matches!(broken.identity, Err(Error::PKCS8(_))));
        assert_eq!(calls(&apple), ["list"]);
    }
}

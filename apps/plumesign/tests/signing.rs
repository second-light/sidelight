//! The signing reference: plumesign signs the test app (`fixtures/signing`, all made up: a self-signed certificate
//! and a profile it signed) and every part of the result that must never change is compared with what was recorded
//! in `fixtures/signing/expected-*.txt`: the file list, every file's contents, each program's code directories
//! (with their hash of every page), entitlements, requirements, the embedded profile and the CMS signature, all but
//! its signing time. Recording (`SIDELIGHT_RECORD_SIGNING=1`) is for a deliberate change of behaviour only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use apple_codesign::cryptography::DigestType;
use apple_codesign::{Blob, CodeSigningSlot, MachFile};
use cryptographic_message_syntax::SignedData;
use sha1::{Digest as _, Sha1};
use sha2::{Digest, Sha256};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signing")
}

fn sha256(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// A fresh folder for one case, emptied first.
fn work(case: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("signing-{case}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("config")).unwrap();
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    dir
}

/// Runs plumesign with its data and work folders inside `dir`, so nothing outside the test is read or written.
fn plumesign(dir: &Path, args: &[&std::ffi::OsStr]) {
    let out = Command::new(env!("CARGO_BIN_EXE_plumesign"))
        .args(args)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("APPDATA", dir.join("config"))
        .env("TMPDIR", dir.join("tmp"))
        .env("TMP", dir.join("tmp"))
        .env("TEMP", dir.join("tmp"))
        .env("RUST_LOG", "off")
        .output()
        .expect("plumesign runs");
    assert!(
        out.status.success(),
        "plumesign {args:?} failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn unzip(ipa: &Path, to: &Path) -> PathBuf {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(ipa).unwrap()).unwrap();
    zip.extract(to).unwrap();
    to.join("Payload/UpdateTest.app")
}

/// Every file under `app`, by its path inside it with `/` between folders, in name order.
fn files(app: &Path) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    let mut dirs = vec![app.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let name: Vec<_> = path
                    .strip_prefix(app)
                    .unwrap()
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                found.insert(name.join("/"), path);
            }
        }
    }
    found
}

fn is_macho(data: &[u8]) -> bool {
    data.len() >= 4
        && matches!(
            u32::from_be_bytes(data[..4].try_into().unwrap()),
            0xfeedfacf | 0xcffaedfe | 0xfeedface | 0xcefaedfe | 0xcafebabe
        )
}

/// A property list as XML, line by line (binary ones converted), for reading a difference.
fn plist_lines(value: &plist::Value, out: &mut Vec<String>) {
    let mut xml = Vec::new();
    value.to_writer_xml(&mut xml).unwrap();
    for line in String::from_utf8(xml).unwrap().lines() {
        out.push(format!("  | {line}"));
    }
}

fn parse_plist(data: &[u8]) -> plist::Value {
    plist::Value::from_reader(std::io::Cursor::new(data)).expect("a property list")
}

/// The signed app's files, each read once, and the hash of each seal (`_CodeSignature/CodeResources`) by its path.
struct App {
    files: BTreeMap<String, Vec<u8>>,
    seals: BTreeMap<String, String>,
}

impl App {
    fn read(dir: &Path) -> Self {
        let files: BTreeMap<_, _> = files(dir)
            .into_iter()
            .map(|(n, p)| (n, std::fs::read(p).unwrap()))
            .collect();
        let seals = files
            .iter()
            .filter(|(n, _)| n.ends_with("_CodeSignature/CodeResources"))
            .map(|(n, d)| (sha256(d), n.clone()))
            .collect();
        Self { files, seals }
    }

    /// A seal whose entries for programs hold their whole hash, signing time and all: each is checked against the
    /// program beside it and written as whether it matches.
    fn seal_lines(&self, seal: &str, data: &[u8], out: &mut Vec<String>) {
        let base = seal.trim_end_matches("_CodeSignature/CodeResources");
        let mut value = parse_plist(data);
        for (section, key) in [("files", "hash"), ("files2", "hash2")] {
            let Some(entries) = value
                .as_dictionary_mut()
                .and_then(|d| d.get_mut(section))
                .and_then(|v| v.as_dictionary_mut())
            else {
                continue;
            };
            for (name, entry) in entries.iter_mut() {
                let Some(program) = self
                    .files
                    .get(&format!("{base}{name}"))
                    .filter(|d| is_macho(d))
                else {
                    continue;
                };
                let hash = match entry {
                    plist::Value::Data(h) => h,
                    plist::Value::Dictionary(d) => match d.get_mut(key) {
                        Some(plist::Value::Data(h)) => h,
                        _ => continue,
                    },
                    _ => continue,
                };
                let actual = if key == "hash" {
                    Sha1::digest(program).to_vec()
                } else {
                    Sha256::digest(program).to_vec()
                };
                let verdict = if *hash == actual {
                    "the program's own hash"
                } else {
                    "NOT the program's hash"
                };
                *hash = verdict.as_bytes().to_vec();
            }
        }
        plist_lines(&value, out);
    }

    /// One signed program: each code directory in full (its fields, the hash of every page, the special slots, the
    /// seal's slot checked against the seals), the entitlements, the requirements and the CMS signature without its
    /// signing time. A code directory's own hash is not kept: through the seal it can hold nested programs' signing
    /// times; the CMS's message digest is checked against it instead.
    fn macho_lines(&self, name: &str, data: &[u8], out: &mut Vec<String>) {
        let file = MachFile::parse(data).expect("a Mach-O file");
        for (i, macho) in file.iter_macho().enumerate() {
            out.push(format!(
                "macho {name} slice {i} code sha256={}",
                sha256(macho.digested_code_data().unwrap())
            ));
            let Some(sig) = macho.code_signature().unwrap() else {
                out.push("  unsigned".into());
                continue;
            };
            let mut cds = Vec::new();
            if let Some(cd) = sig.code_directory().unwrap() {
                cds.push((CodeSigningSlot::CodeDirectory, cd));
            }
            cds.extend(sig.alternate_code_directories().unwrap());
            let mut cdhashes = Vec::new();
            for (slot, cd) in cds {
                cdhashes.push(cd.digest_with(DigestType::Sha256).unwrap());
                let pages: Vec<u8> = cd
                    .code_digests
                    .iter()
                    .flat_map(|d| d.data.iter().copied())
                    .collect();
                out.push(format!(
                    "  cd {slot:?} type={} version=0x{:x} flags={:?} ident={} team={} pages={} pages_sha256={} page_size={} code_limit={} exec_seg={:?}/{:?}/{:?} runtime={:?} platform={}",
                    cd.digest_type,
                    cd.version,
                    cd.flags,
                    cd.ident,
                    cd.team_name.as_deref().unwrap_or("-"),
                    cd.code_digests.len(),
                    sha256(&pages),
                    cd.page_size,
                    cd.code_limit,
                    cd.exec_seg_base,
                    cd.exec_seg_limit,
                    cd.exec_seg_flags,
                    cd.runtime,
                    cd.platform,
                ));
                for (special, digest) in &cd.special_digests {
                    let value = hex::encode(&digest.data);
                    if *special == CodeSigningSlot::ResourceDir
                        && digest.data.iter().any(|b| *b != 0)
                    {
                        let seal = self.seals.get(&value).map_or("nothing", String::as_str);
                        out.push(format!("    special {special:?} the hash of {seal}"));
                    } else {
                        out.push(format!("    special {special:?} {value}"));
                    }
                }
            }
            for (label, slot) in [
                ("requirements", CodeSigningSlot::RequirementSet),
                ("entitlements", CodeSigningSlot::Entitlements),
                ("entitlements-der", CodeSigningSlot::EntitlementsDer),
            ] {
                match sig.find_slot(slot) {
                    Some(blob) => out.push(format!("  {label} sha256={}", sha256(blob.data))),
                    None => out.push(format!("  {label} none")),
                }
            }
            if let Some(ent) = sig.entitlements().unwrap() {
                for line in ent.as_str().lines() {
                    out.push(format!("  | {line}"));
                }
            }
            match sig.signature_data().unwrap() {
                None => out.push("  cms none".into()),
                Some([]) => out.push("  cms empty".into()),
                Some(der) => {
                    let signed = SignedData::parse_ber(der).expect("CMS signed data");
                    let certs: Vec<_> = signed
                        .certificates()
                        .map(|c| c.subject_common_name().unwrap_or_default())
                        .collect();
                    out.push(format!("  cms certificates {certs:?}"));
                    for signer in signed.signers() {
                        let attrs = signer.signed_attributes().expect("signed attributes");
                        out.push(format!(
                            "  cms signer digest={:?} content={} digest_is_a_cdhash={} signing_time={} verifies={}",
                            signer.digest_algorithm(),
                            attrs.content_type(),
                            cdhashes.iter().any(|h| h.as_slice() == attrs.message_digest()),
                            if attrs.signing_time().is_some() { "present" } else { "none" },
                            signer.verify_signature_with_signed_data(&signed).is_ok(),
                        ));
                    }
                }
            }
        }
    }
}

/// Everything about a signed app that must stay the same, one line each.
fn describe(dir: &Path) -> Vec<String> {
    let profile = std::fs::read(fixtures().join("profile.mobileprovision")).unwrap();
    let app = App::read(dir);
    let mut out = Vec::new();
    for (name, data) in &app.files {
        if is_macho(data) {
            // Not the whole file's hash: the signature in it holds its signing time.
            out.push(format!("file {name} size={}", data.len()));
            app.macho_lines(name, data, &mut out);
        } else if name.ends_with("_CodeSignature/CodeResources") {
            out.push(format!("file {name} size={}", data.len()));
            app.seal_lines(name, data, &mut out);
        } else {
            out.push(format!(
                "file {name} size={} sha256={}",
                data.len(),
                sha256(data)
            ));
            if name.ends_with("Info.plist") {
                plist_lines(&parse_plist(data), &mut out);
            } else if name.ends_with("embedded.mobileprovision") {
                out.push(format!("  the fixture's profile: {}", *data == profile));
            }
        }
    }
    out
}

/// Each file's contents, a program by its code directories' hashes (its pages and all it seals, without the signing
/// time): what decides whether an update sends it. Only for apps without nested programs, whose own signing times
/// would reach the seal.
fn content_ids(dir: &Path) -> BTreeMap<String, String> {
    let app = App::read(dir);
    let mut ids = BTreeMap::new();
    for (name, data) in &app.files {
        let id = if is_macho(data) {
            let file = MachFile::parse(data).unwrap();
            let mut hashes = Vec::new();
            for macho in file.iter_macho() {
                let sig = macho.code_signature().unwrap().expect("signed");
                hashes.push(hex::encode(
                    sig.code_directory()
                        .unwrap()
                        .unwrap()
                        .digest_with(DigestType::Sha256)
                        .unwrap(),
                ));
            }
            hashes.join(",")
        } else {
            sha256(data)
        };
        ids.insert(name.clone(), id);
    }
    ids
}

/// Compares with the recorded lines (or records them), naming every line that differs.
fn check(lines: &[String], expected: &str) {
    let path = fixtures().join(expected);
    let text = lines.join("\n") + "\n";
    if std::env::var_os("SIDELIGHT_RECORD_SIGNING").is_some() {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    if want == text {
        return;
    }
    let (want, got): (Vec<_>, Vec<_>) = (want.lines().collect(), text.lines().collect());
    let mut report = String::new();
    for i in 0..want.len().max(got.len()) {
        let (w, g) = (
            want.get(i).copied().unwrap_or("<none>"),
            got.get(i).copied().unwrap_or("<none>"),
        );
        if w != g {
            report.push_str(&format!(
                "line {}:\n  recorded {w}\n  now      {g}\n",
                i + 1
            ));
        }
    }
    panic!("signing differs from {expected}:\n{report}");
}

fn sign(case: &str, extra: &[&str]) -> PathBuf {
    let dir = work(case);
    let fx = fixtures();
    let out = dir.join("signed.ipa");
    let mut args: Vec<std::ffi::OsString> = vec![
        "sign".into(),
        "--package".into(),
        fx.join("UpdateTest.ipa").into(),
    ];
    args.extend(extra.iter().map(|a| match *a {
        "PEM" => fx.join("identity.pem").into_os_string(),
        "PROFILE" => fx.join("profile.mobileprovision").into_os_string(),
        "TWEAK" => fx.join("Tweak.dylib").into_os_string(),
        a => a.into(),
    }));
    args.extend(["--output".into(), out.clone().into_os_string()]);
    let args: Vec<_> = args.iter().map(|a| a.as_os_str()).collect();
    plumesign(&dir, &args);
    unzip(&out, &dir.join("unzipped"))
}

#[test]
fn signs_with_a_certificate_and_profile() {
    let app = sign("pem", &["--pem", "PEM", "--provision", "PROFILE"]);
    check(&describe(&app), "expected-pem.txt");
}

#[test]
fn signs_with_a_tweak() {
    let app = sign(
        "tweak",
        &[
            "--pem",
            "PEM",
            "--provision",
            "PROFILE",
            "--tweaks",
            "TWEAK",
        ],
    );
    check(&describe(&app), "expected-tweak.txt");
}

#[test]
fn signs_ad_hoc() {
    let app = sign("adhoc", &[]);
    check(&describe(&app), "expected-adhoc.txt");
}

/// An update sends only the files that differ from the version on the device: a new note must change only the note,
/// the seal over the app's files and the program (whose signature holds the seal's hash), signed in place as a
/// folder this time.
#[test]
fn a_new_version_changes_only_what_it_must() {
    let first = content_ids(&sign(
        "update-first",
        &["--pem", "PEM", "--provision", "PROFILE"],
    ));

    let dir = work("update-second");
    let app = unzip(&fixtures().join("UpdateTest.ipa"), &dir.join("unzipped"));
    std::fs::write(app.join("note.txt"), "second").unwrap();
    let fx = fixtures();
    plumesign(
        &dir,
        &[
            "sign".as_ref(),
            "--package".as_ref(),
            app.as_os_str(),
            "--pem".as_ref(),
            fx.join("identity.pem").as_os_str(),
            "--provision".as_ref(),
            fx.join("profile.mobileprovision").as_os_str(),
        ],
    );
    let second = content_ids(&app);

    let mut out = Vec::new();
    for name in first
        .keys()
        .chain(second.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        if first.get(name) != second.get(name) {
            out.push(format!("changed {name}"));
        }
    }
    check(&out, "expected-update.txt");
}

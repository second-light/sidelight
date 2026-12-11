//! Apple's replies (made-up data, `fixtures/apple`), read into today's types the way the requests read them. Each
//! is checked for the values the app uses, and everything it read is kept as text beside it (`<name>.txt`): a change
//! of types may rename or drop fields nothing uses, never lose a value. `SIDELIGHT_RECORD_REPLIES=1` writes the text
//! (and the sign-in's token reply) again, for a deliberate change only.

use std::path::{Path, PathBuf};

use aes_gcm::aes::Aes256;
use aes_gcm::{AeadInOut, AesGcm, KeyInit, Nonce, aes::cipher::consts::U16};
use plist::{Dictionary, Value};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use sidelight_core::Error;
use sidelight_core::auth::account::{check_error, parse_response};
use sidelight_core::developer::qh::{
    QHResponseMeta, account::ViewDeveloperResponse, app_groups, app_ids, certs, devices,
    profile::ProfilesResponse, teams::TeamsResponse,
};
use sidelight_core::developer::v1::{self, V1ErrorResponse, capabilities::CapabilitiesResponse};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/apple")
        .join(name)
}

fn recording() -> bool {
    std::env::var("SIDELIGHT_RECORD_REPLIES").as_deref() == Ok("1")
}

/// A QH reply, read as `qh_send_request` and the request read it; its result code must be 0, as that checks.
fn qh<T: DeserializeOwned>(name: &str) -> T {
    let bytes = std::fs::read(fixture(&format!("{name}.plist"))).unwrap();
    let dict: Dictionary = plist::from_bytes(&bytes).unwrap();
    let meta: QHResponseMeta = plist::from_value(&Value::Dictionary(dict.clone())).unwrap();
    assert_eq!(meta.result_code.as_signed(), Some(0), "{name}");
    plist::from_value(&Value::Dictionary(dict)).unwrap()
}

/// A v1 reply, read as `v1_send_request` and the request read it; it must not read as an error, as that checks.
fn v1<T: DeserializeOwned>(name: &str) -> T {
    let text = std::fs::read_to_string(fixture(&format!("{name}.json"))).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        serde_json::from_value::<V1ErrorResponse>(json.clone()).is_err(),
        "{name}"
    );
    serde_json::from_value(json).unwrap()
}

/// `{:#?}` with each list of bytes on one line, by its length and hash.
fn printed(value: &impl std::fmt::Debug) -> String {
    let text = format!("{value:#?}");
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let is_byte = |l: &str| l.trim().trim_end_matches(',').parse::<u8>().is_ok();
        if line.ends_with('[') && lines.peek().is_some_and(|l| is_byte(l)) {
            let mut bytes = Vec::new();
            while let Some(l) = lines.next_if(|l| is_byte(l)) {
                bytes.push(l.trim().trim_end_matches(',').parse::<u8>().unwrap());
            }
            let close = lines.next().unwrap().trim();
            out.push(format!(
                "{}<{} bytes, sha256 {}>{}",
                line.trim_end_matches('['),
                bytes.len(),
                hex::encode(Sha256::digest(&bytes)),
                close.trim_start_matches(']')
            ));
        } else {
            out.push(line.to_string());
        }
    }
    out.join("\n") + "\n"
}

/// Compares with what was read when recorded, naming the first line that differs.
fn check(name: &str, value: &impl std::fmt::Debug) {
    let path = fixture(&format!("{name}.txt"));
    let text = printed(value);
    if recording() && std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        std::fs::write(&path, &text).unwrap();
        panic!(
            "recorded {name}.txt: read its difference, then run again without SIDELIGHT_RECORD_REPLIES"
        );
    }
    let want = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    if let Some((i, (w, g))) = want
        .lines()
        .zip(text.lines())
        .enumerate()
        .find(|(_, (w, g))| w != g)
    {
        panic!(
            "{name} read differently, line {}:\n  recorded {w}\n  now      {g}",
            i + 1
        );
    }
    assert_eq!(
        want.lines().count(),
        text.lines().count(),
        "{name}: a different number of lines"
    );
}

#[test]
fn teams() {
    let r: TeamsResponse = qh("qh-listTeams");
    let t: Vec<_> = r
        .teams
        .iter()
        .map(|t| (&*t.team_id, &*t.name, &*t._type, &*t.status))
        .collect();
    assert_eq!(
        t,
        [
            (
                "ABCDE12345",
                "Test Person (Personal Team)",
                "Individual",
                "active"
            ),
            ("KLMNO24680", "Test Team", "Company/Organization", "active")
        ]
    );
    check("qh-listTeams", &r);
}

#[test]
fn developer() {
    let r: ViewDeveloperResponse = qh("qh-viewDeveloper");
    let d = &r.developer;
    assert_eq!(
        (&*d.first_name, &*d.last_name, &*d.email),
        ("Test", "Person", "name@example.com")
    );
    assert_eq!(
        (&*d.ds_first_name, &*d.ds_last_name, &*d.developer_status),
        ("Test", "Person", "active")
    );
    check("qh-viewDeveloper", &r);
}

#[test]
fn certificates() {
    let r: certs::CertsResponse = qh("qh-listAllDevelopmentCerts");
    let (a, b) = (&r.certificates[0], &r.certificates[1]);
    assert_eq!(
        (&*a.certificate_id, &*a.serial_number, &*a.status),
        ("CERT000001", "1A2B3C4D5E6F7081", "Issued")
    );
    assert_eq!(a.machine_name.as_deref(), Some("AltStore"));
    assert_eq!(
        a.machine_id.as_deref(),
        Some("00000000-0000-4000-A000-000000000001")
    );
    assert_eq!(
        a.cert_type.as_ref().map(|t| &*t.name),
        Some("Apple Development")
    );
    let der = a.cert_content.as_ref().expect("the certificate").as_ref();
    let cert = x509_certificate::X509Certificate::from_der(der).unwrap();
    assert_eq!(
        cert.subject_common_name().as_deref(),
        Some("Apple Development: Test Person (FGHIJ67890)")
    );
    assert_eq!(a.expiration_date.to_xml_format(), "2027-12-10T09:00:00Z");
    assert!(b.cert_content.is_none() && b.cert_type.is_none() && b.machine_id.is_none());
    check("qh-listAllDevelopmentCerts", &r);

    let r: certs::CsrResponse = qh("qh-submitDevelopmentCSR");
    let c = &r.cert_request;
    assert_eq!(
        (&*c.certificate_id, &*c.serial_num),
        ("CERT000003", "2B3C4D5E6F708192")
    );
    assert_eq!(c.machine_name.as_deref(), Some("AltStore"));
    check("qh-submitDevelopmentCSR", &r);
}

#[test]
fn replies_with_nothing_but_the_result() {
    for name in [
        "qh-revokeDevelopmentCert",
        "qh-deleteAppId",
        "qh-assignApplicationGroupToAppId",
    ] {
        let r: QHResponseMeta = qh(name);
        assert_eq!(r.protocol_version, "QH65B2");
        check(name, &r);
    }
}

#[test]
fn app_ids() {
    let r: app_ids::AppIDsResponse = qh("qh-listAppIds");
    let ids: Vec<_> = r
        .app_ids
        .iter()
        .map(|a| (&*a.app_id_id, &*a.identifier))
        .collect();
    assert_eq!(
        ids,
        [
            ("APPID00001", "io.github.second-light.UpdateTest.ABCDE12345"),
            ("APPID00002", "com.example.game.ABCDE12345")
        ]
    );
    check("qh-listAppIds", &r);
    for (name, id) in [
        ("qh-addAppId", "APPID00003"),
        ("qh-updateAppId", "APPID00001"),
    ] {
        let r: app_ids::AppIDResponse = qh(name);
        assert_eq!(r.app_id.app_id_id, id);
        check(name, &r);
    }
}

#[test]
fn app_groups() {
    let r: app_groups::AppGroupsResponse = qh("qh-listApplicationGroups");
    let g = &r.application_group_list[0];
    assert_eq!(
        (&*g.application_group, &*g.identifier),
        (
            "GRP0000001",
            "group.io.github.second-light.UpdateTest.ABCDE12345"
        )
    );
    assert_eq!(
        (&*g.name, &*g.status),
        ("groupiogithubsecondlightUpdateTestABCDE", "current")
    );
    check("qh-listApplicationGroups", &r);
    let r: app_groups::AppGroupResponse = qh("qh-addApplicationGroup");
    assert_eq!(
        r.application_group.identifier,
        "group.com.example.game.ABCDE12345"
    );
    check("qh-addApplicationGroup", &r);
}

#[test]
fn devices() {
    let r: devices::DevicesResponse = qh("qh-listDevices");
    let names: Vec<_> = r.devices.iter().map(|d| &*d.name).collect();
    assert_eq!(names, ["Test iPhone", "Test iPad"]);
    check("qh-listDevices", &r);
    let r: devices::DeviceResponse = qh("qh-addDevice");
    assert_eq!(r.device.name, "Test iPhone 2");
    check("qh-addDevice", &r);
}

#[test]
fn profile() {
    let r: ProfilesResponse = qh("qh-downloadTeamProvisioningProfile");
    let p = &r.provisioning_profile;
    assert_eq!(p.filename, "iOS_Team_Provisioning_Profile_.mobileprovision");
    assert_eq!(p.date_expire.to_xml_format(), "2026-12-17T09:00:00Z");
    // The app writes it into the app and reads its entitlements.
    let prov =
        sidelight_core::MobileProvision::load_with_bytes(p.encoded_profile.as_ref().to_vec())
            .unwrap();
    assert_eq!(prov.bundle_id().as_deref(), Some("*"));
    assert_eq!(
        prov.expiration_date().to_xml_format(),
        "2099-12-31T00:00:00Z"
    );
    check("qh-downloadTeamProvisioningProfile", &r);
}

#[test]
fn qh_error() {
    let bytes = std::fs::read(fixture("qh-error.plist")).unwrap();
    let dict: Dictionary = plist::from_bytes(&bytes).unwrap();
    let meta: QHResponseMeta = plist::from_value(&Value::Dictionary(dict)).unwrap();
    assert_eq!(meta.result_code.as_signed(), Some(9401));
    let error = meta.to_error(
        "https://developerservices2.apple.com/services/QH65B2/ios/addAppId.action".into(),
    );
    match &error {
        Error::DeveloperApi {
            url,
            result_code,
            http_code,
            message,
        } => {
            assert!(url.ends_with("/ios/addAppId.action"));
            assert_eq!((*result_code, *http_code), (9401, Some(200)));
            assert!(message.starts_with("Your maximum App ID limit has been reached."));
        }
        other => panic!("not a developer error: {other:?}"),
    }
    check("qh-error", &(format!("{error}"), &error));
}

#[test]
fn v1_replies() {
    let r: v1::app_ids::AppIDsResponse = v1("v1-bundleIds");
    let a = &r.data[0];
    assert_eq!(
        (&*a.id, &*a.attributes.identifier, &*a.attributes.seed_id),
        (
            "BUNDLE0001",
            "io.github.second-light.UpdateTest.ABCDE12345",
            "ABCDE12345"
        )
    );
    assert_eq!(
        (&*a.attributes.name, a.attributes.wildcard),
        ("UpdateTest", false)
    );
    check("v1-bundleIds", &r);

    let r: v1::app_ids::AppIDResponse = v1("v1-bundleId-update");
    assert_eq!(r.data.id, "BUNDLE0001");
    check("v1-bundleId-update", &r);

    let r: CapabilitiesResponse = v1("v1-capabilities");
    let caps: Vec<_> = r
        .data
        .iter()
        .map(|c| {
            let keys: Option<Vec<_>> = c
                .attributes
                .entitlements
                .as_ref()
                .map(|e| e.iter().map(|e| &*e.profile_key).collect());
            (&*c.id, keys)
        })
        .collect();
    assert_eq!(
        caps[0],
        (
            "APP_GROUPS",
            Some(vec!["com.apple.security.application-groups"])
        )
    );
    assert_eq!(caps[3], ("GAME_CENTER", None));
    check("v1-capabilities", &r);
}

#[test]
fn v1_error() {
    let text = std::fs::read_to_string(fixture("v1-error.json")).unwrap();
    let r: V1ErrorResponse = serde_json::from_str(&text).unwrap();
    let error =
        r.errors[0].to_error("https://developerservices2.apple.com/services/v1/bundleIds".into());
    match &error {
        Error::DeveloperApi {
            result_code,
            http_code,
            message,
            ..
        } => {
            assert_eq!((*result_code, *http_code), (9401, Some(409)));
            assert!(
                message
                    .starts_with("An App ID with Identifier 'com.example.taken' is not available.")
            );
        }
        other => panic!("not a developer error: {other:?}"),
    }
    check("v1-error", &(format!("{error}"), &error));
}

// ---- The sign-in's token step (`Account::get_app_token`): Apple's reply and the token sealed in it ----

/// The made-up key the token is sealed with (`sk` in the sign-in's data), and what it seals.
const SESSION_KEY: [u8; 32] = [0x11; 32];
const IV: [u8; 16] = [0x22; 16];
const APP: &str = "com.apple.gs.xcode.auth";
const TOKEN: &str = "made-up-xcode-token";

fn reply(body: Vec<u8>, status: u16) -> reqwest::Response {
    http::Response::builder()
        .status(status)
        .body(body)
        .unwrap()
        .into()
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// Seals the token as Apple does: "XYZ", the IV, then AES-256-GCM with a 16-byte nonce and "XYZ" as extra data.
fn sealed_token() -> Vec<u8> {
    let mut inner = Dictionary::new();
    inner.insert("token".into(), Value::String(TOKEN.into()));
    inner.insert("duration".into(), Value::Integer(31536000.into()));
    let mut apps = Dictionary::new();
    apps.insert(APP.into(), Value::Dictionary(inner));
    let mut t = Dictionary::new();
    t.insert("t".into(), Value::Dictionary(apps));
    let mut plain = Vec::new();
    Value::Dictionary(t).to_writer_xml(&mut plain).unwrap();
    let cipher = AesGcm::<Aes256, U16>::new(
        &aes_gcm::Key::<AesGcm<Aes256, U16>>::try_from(SESSION_KEY.as_slice()).unwrap(),
    );
    let mut buf = plain;
    cipher
        .encrypt_in_place(
            &Nonce::<U16>::try_from(IV.as_slice()).unwrap(),
            b"XYZ",
            &mut buf,
        )
        .unwrap();
    [b"XYZ".as_slice(), &IV, &buf].concat()
}

#[test]
fn token_reply() {
    let path = fixture("gsa-apptokens.plist");
    if recording() && !path.exists() {
        let mut status = Dictionary::new();
        for (k, v) in [
            ("ec", Value::Integer(0.into())),
            ("em", Value::String(String::new())),
            ("hb", Value::Integer(0.into())),
        ] {
            status.insert(k.into(), v);
        }
        let mut response = Dictionary::new();
        response.insert("Status".into(), Value::Dictionary(status));
        response.insert("et".into(), Value::Data(sealed_token()));
        let mut top = Dictionary::new();
        top.insert("Response".into(), Value::Dictionary(response));
        Value::Dictionary(top).to_file_xml(&path).unwrap();
    }
    let res = runtime()
        .block_on(parse_response(Ok(reply(
            std::fs::read(&path).unwrap(),
            200,
        ))))
        .unwrap();
    check_error(&res).unwrap();
    let et = res.get("et").and_then(Value::as_data).expect("et");
    // Opened as get_app_token does (that sits inside a network call).
    assert_eq!(&et[..3], b"XYZ");
    let cipher = AesGcm::<Aes256, U16>::new(
        &aes_gcm::Key::<AesGcm<Aes256, U16>>::try_from(SESSION_KEY.as_slice()).unwrap(),
    );
    let mut buf = et[19..].to_vec();
    cipher
        .decrypt_in_place(
            &Nonce::<U16>::try_from(&et[3..19]).unwrap(),
            &et[..3],
            &mut buf,
        )
        .unwrap();
    let opened: Dictionary = plist::from_bytes(&buf).unwrap();
    let token = opened
        .get("t")
        .and_then(Value::as_dictionary)
        .and_then(|t| t.get(APP))
        .and_then(Value::as_dictionary);
    assert_eq!(
        token
            .and_then(|t| t.get("token"))
            .and_then(Value::as_string),
        Some(TOKEN)
    );
}

#[test]
fn token_reply_refused() {
    let body = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Response</key><dict><key>Status</key><dict>
<key>ec</key><integer>-22406</integer><key>em</key><string>Your Apple ID or password was entered incorrectly.</string>
</dict></dict></dict></plist>"#;
    let res = runtime()
        .block_on(parse_response(Ok(reply(body.to_vec(), 200))))
        .unwrap();
    let error = check_error(&res).unwrap_err();
    assert!(
        matches!(&error, Error::AuthSrpWithMessage(-22406, m) if m == "Your Apple ID or password was entered incorrectly.")
    );
    check("gsa-refused", &(format!("{error}"), &error));

    let error = runtime()
        .block_on(parse_response(Ok(reply(Vec::new(), 503))))
        .unwrap_err();
    assert!(matches!(error, Error::GeneralHttpError { status: 503, .. }));
}

//! Takes personal details out of log lines: emails, the home folder, signing-certificate names and phone names.

use std::io::Write;
use std::sync::{LazyLock, RwLock};

use regex::Regex;

static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+").unwrap());
static CERTIFICATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?m)((?:Apple|iPhone|iOS|Mac) (?:Development|Developer|Distribution)): [^("\n]+?( \(|"|$)"#).unwrap()
});
static HOME: LazyLock<Option<String>> = LazyLock::new(|| {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok()
        .filter(|home| home.len() > 1)
});
/// Longest first, so a name inside a longer one doesn't leave part of the longer one showing.
static HIDDEN: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Starts the log, every line masked; `default` is the level when `RUST_LOG` isn't set.
pub fn init_logging(default: &str) {
    hide_computer_name();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default))
        .format(|buf, record| {
            let time = buf.timestamp();
            let line = mask(&record.args().to_string());
            writeln!(
                buf,
                "[{time} {:<5} {}] {line}",
                record.level(),
                record.target()
            )
        })
        .init();
}

/// The computer's name often holds a person's name ("Jo's MacBook"); macOS keeps that form apart from the host name.
fn hide_computer_name() {
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    hide(host.split('.').next().unwrap_or_default());
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
    {
        hide(&String::from_utf8_lossy(&out.stdout));
    }
}

/// Adds a phone's name to those shown as `<device>`.
pub fn hide(name: &str) {
    let name = name.trim();
    if name.chars().count() < 3 {
        return;
    }
    let mut hidden = HIDDEN.write().unwrap_or_else(|e| e.into_inner());
    if !hidden.iter().any(|h| h == name) {
        hidden.push(name.to_string());
        hidden.sort_by_key(|h| std::cmp::Reverse(h.len()));
    }
}

pub fn mask(line: &str) -> String {
    mask_with(line, HOME.as_deref())
}

fn mask_with(line: &str, home: Option<&str>) -> String {
    let mut out = line.to_string();
    for name in HIDDEN.read().unwrap_or_else(|e| e.into_inner()).iter() {
        out = out.replace(name.as_str(), "<device>");
    }
    if let Some(home) = home {
        out = out.replace(home, "~");
    }
    out = CERTIFICATE.replace_all(&out, "$1: <name>$2").into_owned();
    EMAIL.replace_all(&out, "<email>").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_hides_email() {
        assert_eq!(
            mask("Restoring session for name@example.com (team 1)"),
            "Restoring session for <email> (team 1)"
        );
    }

    #[test]
    fn mask_hides_home_folder() {
        let line = r"Signing bundle: C:\Users\Jo\AppData\Local\Temp\plume_stage_1\Payload";
        assert_eq!(
            mask_with(line, Some(r"C:\Users\Jo")),
            r"Signing bundle: ~\AppData\Local\Temp\plume_stage_1\Payload"
        );
        assert_eq!(
            mask_with("at /Users/jo/Library/x", Some("/Users/jo")),
            "at ~/Library/x"
        );
    }

    #[test]
    fn mask_hides_certificate_name() {
        assert_eq!(
            mask(
                "creating cryptographic signature with certificate iPhone Developer: Jo Bloggs (AB12CD34EF)"
            ),
            "creating cryptographic signature with certificate iPhone Developer: <name> (AB12CD34EF)"
        );
        assert_eq!(
            mask("Apple Development: Jo Bloggs (AB12CD34EF)"),
            "Apple Development: <name> (AB12CD34EF)"
        );
        assert_eq!(
            mask("        name: \"iOS Development: Jo Bloggs\","),
            "        name: \"iOS Development: <name>\","
        );
        assert_eq!(
            mask("Apple Distribution: Jo Bloggs\nnext"),
            "Apple Distribution: <name>\nnext"
        );
    }

    #[test]
    fn mask_hides_device_names() {
        hide("Jo\u{2019}s Test Phone");
        hide("Jo\u{2019}s Test Phone Mini");
        assert_eq!(
            mask("Registering device: Jo\u{2019}s Test Phone Mini (00008150-001A)"),
            "Registering device: <device> (00008150-001A)"
        );
        assert_eq!(
            mask("Installing to device: Jo\u{2019}s Test Phone"),
            "Installing to device: <device>"
        );
    }

    #[test]
    fn mask_keeps_plain_lines() {
        hide("");
        for line in [
            "Installation progress: 57%",
            "Sending 6 of 6 files, 1155194 of 1155194 bytes",
            "sealing regular file note.txt",
        ] {
            assert_eq!(mask(line), line);
        }
    }
}

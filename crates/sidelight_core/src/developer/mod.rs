//! Apple's developer services, as Xcode uses them: `qh` (plists) and `v1` (JSON).

pub mod qh;
mod session;
pub mod v1;

pub use qh::Platform;
pub use session::DeveloperSession;

const SERVICES: &str = "https://developerservices2.apple.com/services";

/// Letters only: the services refuse other characters in names.
fn letters_only(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphabetic).collect()
}

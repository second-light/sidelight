//! Apple's own error words, in plain words where Sidelight knows what they mean (REDESIGN.md, "Apple's own errors").
use rust_i18n::t;

/// What the failed screen shows: its title, the words in the box, and any apps it names (bundle IDs).
#[derive(Debug, Clone, PartialEq)]
pub struct PlainError {
    pub title: String,
    pub body: String,
    pub apps: Vec<String>,
}

/// iOS's limit of 3 apps at once from a free Apple ID, as the device words it.
const THREE_APPS: &str = "maximum number of installed apps using a free developer profile";

pub fn plain_error(raw: &str) -> PlainError {
    let title = t!("progress_failed").to_string();
    let Some(at) = raw.find(THREE_APPS) else {
        return PlainError {
            title,
            body: raw.to_string(),
            apps: Vec::new(),
        };
    };
    // The device lists the apps as quoted bundle IDs after its words.
    let apps = raw[at + THREE_APPS.len()..]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect();
    PlainError {
        title,
        body: t!("progress_three_apps").to_string(),
        apps,
    }
}

/// The step's percentage, or none when the number isn't one (-1 marks a failure).
pub fn percent_text(progress: i32) -> Option<String> {
    (0..=100)
        .contains(&progress)
        .then(|| format!("{progress}%"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_text_hides_minus_one() {
        assert_eq!(percent_text(-1), None);
    }

    #[test]
    fn percent_text_shows_0_to_100() {
        assert_eq!(percent_text(42).as_deref(), Some("42%"));
        assert_eq!(percent_text(0).as_deref(), Some("0%"));
        assert_eq!(percent_text(100).as_deref(), Some("100%"));
    }

    #[test]
    fn percent_text_hides_over_100() {
        assert_eq!(percent_text(101), None);
    }

    #[test]
    fn plain_error_three_apps() {
        let raw = "Install error: This device has reached the maximum number of installed apps using a free \
            developer profile: {(\n    \"com.example.one\",\n    \"com.example.two\",\n    \"com.example.three\"\n)}";
        let e = plain_error(raw);
        assert_eq!(
            e.body,
            "This device already has 3 apps from a free Apple ID. Delete one of them, then try again."
        );
        assert_eq!(
            e.apps,
            ["com.example.one", "com.example.two", "com.example.three"]
        );
    }

    #[test]
    fn plain_error_passes_unknown_text_through() {
        let raw = "Error: Developer API error 1100: Your session has expired. Please log in.";
        let e = plain_error(raw);
        assert_eq!(e.body, raw);
        assert!(e.apps.is_empty());
        assert_eq!(e.title, "Installation Failed");
    }
}

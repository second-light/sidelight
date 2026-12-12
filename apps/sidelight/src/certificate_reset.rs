//! Questions the background work puts to the person at the window (revoking a certificate at Apple's limit, an app
//! installed from another Apple ID). The work waits for the answer.
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::SystemTime;

use rust_i18n::t;
use sidelight_core::AtTheLimit;
use sidelight_core::developer::qh::certs::Cert;

/// A question shown over the window, and where its answer goes: yes or no, or one of `choices` picked.
#[derive(Debug, Clone)]
pub struct ConfirmationRequest {
    pub title: String,
    pub message: String,
    /// Rows to pick one from (each a name and a line below it); none for a plain yes or no.
    pub choices: Vec<(String, String)>,
    /// The row picked so far.
    pub chosen: Option<usize>,
    answer: mpsc::Sender<Option<usize>>,
}

impl ConfirmationRequest {
    pub fn new(title: &str, message: &str) -> (Self, mpsc::Receiver<Option<usize>>) {
        Self::with_choices(title, message, Vec::new())
    }

    pub fn with_choices(
        title: &str,
        message: &str,
        choices: Vec<(String, String)>,
    ) -> (Self, mpsc::Receiver<Option<usize>>) {
        let (answer, answered) = mpsc::channel();
        let request = Self {
            title: title.to_string(),
            message: message.to_string(),
            choices,
            chosen: None,
            answer,
        };
        (request, answered)
    }

    /// Continue (the row picked, or 0 for a plain yes; a list with none picked counts as Cancel) or Cancel; dropped
    /// quietly if nobody waits.
    pub fn respond(&self, accepted: bool) {
        let plain = self.choices.is_empty().then_some(0);
        let _ = self
            .answer
            .send(accepted.then_some(self.chosen.or(plain)).flatten());
    }
}

/// Asked from any thread, taken by the window's listener.
struct Questions {
    ask: mpsc::Sender<ConfirmationRequest>,
    waiting: Mutex<mpsc::Receiver<ConfirmationRequest>>,
}

fn questions() -> &'static Questions {
    static QUESTIONS: OnceLock<Questions> = OnceLock::new();
    QUESTIONS.get_or_init(|| {
        let (ask, waiting) = mpsc::channel();
        Questions {
            ask,
            waiting: Mutex::new(waiting),
        }
    })
}

/// Asks and waits; no answer counts as no.
pub fn ask(title: &str, message: &str) -> bool {
    choose(title, message, Vec::new()).is_some()
}

/// Asks for one of `choices` and waits; Cancel, or no answer, gives none.
pub fn choose(title: &str, message: &str, choices: Vec<(String, String)>) -> Option<usize> {
    let (request, answered) = ConfirmationRequest::with_choices(title, message, choices);
    questions().ask.send(request).ok()?;
    answered.recv().ok().flatten()
}

/// The next question for the window, waiting until one is asked.
pub fn next_question() -> Option<ConfirmationRequest> {
    questions().waiting.lock().ok()?.recv().ok()
}

/// The question before Sidelight revokes one of its own certificates, which runs out at `ends`.
pub fn message(ends: SystemTime) -> String {
    message_in(ends, &rust_i18n::locale())
}

pub fn message_in(ends: SystemTime, lang: &str) -> String {
    let date = crate::screen::remote::date_with_year(ends.into(), lang);
    t!("cert_reset_message", locale = lang, ends = date).to_string()
}

/// Other tools' certificates as rows to pick from: who made each, and when (without its content, when it runs out).
pub fn rows(certs: &[Cert], lang: &str) -> Vec<(String, String)> {
    let date = |at: SystemTime| crate::screen::remote::date_with_year(at.into(), lang);
    let row = |cert: &Cert| {
        let name = match &cert.machine_name {
            Some(name) => name.clone(),
            None => t!("cert_choose_no_name", locale = lang).to_string(),
        };
        let below = match cert.made_on() {
            Some(made) => t!("cert_choose_made", locale = lang, made = date(made)),
            None => t!(
                "cert_choose_ends",
                locale = lang,
                ends = date(cert.expiration_date.into())
            ),
        };
        (name, below.to_string())
    };
    certs.iter().map(row).collect()
}

/// The window's questions at Apple's limit on certificates.
#[derive(Default)]
pub struct Asked<'a> {
    /// Also given each question's words, for the progress page while it waits.
    show: Option<&'a dyn Fn(String)>,
    /// The person said no to one.
    pub cancelled: bool,
}

impl<'a> Asked<'a> {
    pub fn showing(show: &'a dyn Fn(String)) -> Self {
        Self {
            show: Some(show),
            cancelled: false,
        }
    }

    fn show(&self, words: String) {
        if let Some(show) = self.show {
            show(words);
        }
    }
}

impl AtTheLimit for Asked<'_> {
    fn revoke_own(&mut self, cert: &Cert) -> bool {
        let message = message(cert.expiration_date.into());
        log::warn!("{message}");
        self.show(message.clone());
        let yes = ask(&t!("cert_reset_title"), &message);
        self.cancelled |= !yes;
        yes
    }

    fn revoke_other(&mut self, certs: &[Cert]) -> Option<usize> {
        let title = t!("cert_choose_title").to_string();
        self.show(title.clone());
        let rows = rows(certs, &rust_i18n::locale());
        let picked = choose(&title, &t!("cert_choose_message"), rows);
        self.cancelled |= picked.is_none();
        picked
    }
}

#[cfg(test)]
mod tests {
    use sidelight_core::developer::qh::certs::CertsResponse;

    use super::ConfirmationRequest;

    /// A plain question's yes is 0; a list's is the row picked, and with none picked it counts as Cancel.
    #[test]
    fn a_list_answers_only_the_row_picked() {
        let rows = vec![("a".into(), "1".into()), ("b".into(), "2".into())];
        let answer = |choices: Vec<(String, String)>, chosen, accepted| {
            let (mut request, answered) = ConfirmationRequest::with_choices("t", "m", choices);
            request.chosen = chosen;
            request.respond(accepted);
            answered.recv().unwrap()
        };
        assert_eq!(answer(vec![], None, true), Some(0));
        assert_eq!(answer(vec![], None, false), None);
        assert_eq!(answer(rows.clone(), Some(1), true), Some(1));
        assert_eq!(answer(rows.clone(), None, true), None);
        assert_eq!(answer(rows, Some(1), false), None);
    }

    /// Each language's rows name the maker (a word for none) and give a whole date: made, or without the certificate's
    /// content, when it runs out.
    #[test]
    fn every_language_says_who_made_each_certificate_and_when() {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/sidelight_core/tests/fixtures/apple/qh-listAllDevelopmentCerts.plist"
        );
        let mut certs = plist::from_file::<_, CertsResponse>(file)
            .unwrap()
            .certificates;
        certs.truncate(2);
        certs[0].machine_name = Some("iloader".into());
        certs[1].machine_name = None;
        certs[1].cert_content = None;
        let made = certs[0].made_on().unwrap();
        let ends: std::time::SystemTime = certs[1].expiration_date.into();
        for lang in rust_i18n::available_locales!() {
            let date = |at| crate::screen::remote::date_with_year(at, &lang);
            let rows = super::rows(&certs, &lang);
            assert_eq!(rows[0].0, "iloader");
            assert!(rows[0].1.contains(&date(made.into())), "{lang}: {rows:?}");
            assert!(!rows[1].0.is_empty(), "{lang}: {rows:?}");
            assert!(rows[1].1.contains(&date(ends.into())), "{lang}: {rows:?}");
            assert!(rows.iter().all(|r| !r.1.contains("%{")), "{lang}: {rows:?}");
        }
        assert_eq!(super::rows(&certs, "en")[1].0, "No name");
    }
}

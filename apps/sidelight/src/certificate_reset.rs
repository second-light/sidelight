//! Questions the background work puts to the person at the window (revoking one of Sidelight's certificates, an app
//! installed from another Apple ID). The work waits for the answer.
use std::sync::{Mutex, OnceLock, mpsc};

use rust_i18n::t;
use sidelight_core::developer::qh::certs::Cert;

/// A question shown over the window, and where its answer goes.
#[derive(Debug, Clone)]
pub struct ConfirmationRequest {
    pub title: String,
    pub message: String,
    answer: mpsc::Sender<bool>,
}

impl ConfirmationRequest {
    pub fn new(title: &str, message: &str) -> (Self, mpsc::Receiver<bool>) {
        let (answer, answered) = mpsc::channel();
        let request = Self {
            title: title.to_string(),
            message: message.to_string(),
            answer,
        };
        (request, answered)
    }

    /// Yes or no (dropped quietly if nobody waits).
    pub fn respond(&self, accepted: bool) {
        let _ = self.answer.send(accepted);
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
    let (request, answered) = ConfirmationRequest::new(title, message);
    questions().ask.send(request).is_ok() && answered.recv().unwrap_or(false)
}

/// The next question for the window, waiting until one is asked.
pub fn next_question() -> Option<ConfirmationRequest> {
    questions().waiting.lock().ok()?.recv().ok()
}

/// The question before Sidelight revokes one of its own certificates, which runs out at `ends`.
pub fn message(ends: std::time::SystemTime) -> String {
    message_in(ends, &rust_i18n::locale())
}

pub fn message_in(ends: std::time::SystemTime, lang: &str) -> String {
    let date = crate::screen::remote::date_with_year(ends.into(), lang);
    t!("cert_reset_message", locale = lang, ends = date).to_string()
}

pub fn confirm(cert: &Cert) -> bool {
    let message = message(cert.expiration_date.into());
    log::warn!("{message}");
    ask(&t!("cert_reset_title"), &message)
}

use plume_core::developer::qh::certs::Cert;
use rust_i18n::t;
use std::sync::{Mutex, OnceLock, mpsc};

#[derive(Debug, Clone)]
pub struct ConfirmationRequest {
    pub title: String,
    pub message: String,
    responder: mpsc::Sender<bool>,
}

impl ConfirmationRequest {
    /// A question, and where its answer arrives.
    pub fn new(title: &str, message: &str) -> (Self, mpsc::Receiver<bool>) {
        let (responder, answer) = mpsc::channel();
        let request = Self {
            title: title.to_string(),
            message: message.to_string(),
            responder,
        };
        (request, answer)
    }

    pub fn respond(&self, accepted: bool) {
        let _ = self.responder.send(accepted);
    }
}

static REQUEST_TX: OnceLock<mpsc::Sender<ConfirmationRequest>> = OnceLock::new();
static REQUEST_RX: OnceLock<Mutex<mpsc::Receiver<ConfirmationRequest>>> = OnceLock::new();

fn request_channel() -> (
    &'static mpsc::Sender<ConfirmationRequest>,
    &'static Mutex<mpsc::Receiver<ConfirmationRequest>>,
) {
    REQUEST_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let _ = REQUEST_RX.set(Mutex::new(rx));
        tx
    });

    (
        REQUEST_TX
            .get()
            .expect("request sender should be initialized"),
        REQUEST_RX
            .get()
            .expect("request receiver should be initialized"),
    )
}

pub fn request_confirmation(title: &str, message: &str) -> bool {
    let (request, response_rx) = ConfirmationRequest::new(title, message);
    let (request_tx, _) = request_channel();
    if request_tx.send(request).is_err() {
        return false;
    }

    response_rx.recv().unwrap_or(false)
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
    request_confirmation(&t!("cert_reset_title"), &message)
}

pub fn wait_for_request() -> Option<ConfirmationRequest> {
    let (_, request_rx) = request_channel();
    request_rx.lock().ok()?.recv().ok()
}

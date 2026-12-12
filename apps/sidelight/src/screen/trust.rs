//! The main page's line while a phone on the cable doesn't trust this computer yet, and the watch behind it
//! (`sidelight_utils::trust`).

use iced::Element;
use iced::Length::Shrink;
use rust_i18n::t;
use sidelight_utils::Device;
use sidelight_utils::trust::Seen;

use super::Message;
use super::device_service::panel;
use super::remote::{Tone, status};
use crate::appearance::Look;

/// Watches a phone just plugged in by cable, telling the app each change.
pub fn watch(device: Device) -> iced::Task<Message> {
    use iced::futures::{SinkExt, StreamExt, channel::mpsc};
    let id = device.device_id;
    let messages = iced::stream::channel(10, move |mut output: mpsc::Sender<Message>| async move {
        let (tx, mut rx) = mpsc::unbounded::<Seen>();
        std::thread::spawn(move || {
            match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt.block_on(sidelight_utils::trust::watch(&device, |seen| {
                    let _ = tx.unbounded_send(seen);
                })),
                Err(e) => log::warn!("Trust: {e}"),
            }
        });
        while let Some(seen) = rx.next().await {
            let _ = output.send(Message::Trust(id, seen)).await;
        }
    });
    iced::Task::run(messages, |message| message)
}

/// The line for a phone that doesn't trust this computer yet.
pub fn view<'a>(look: Look, phone: &str, seen: Seen) -> Element<'a, Message> {
    let (tone, words, help) = match seen {
        Seen::Refused => (
            Tone::Bad,
            t!("trust_refused", phone = phone),
            t!("trust_refused_help"),
        ),
        _ => (
            Tone::Action,
            t!("trust_waiting", phone = phone),
            t!("trust_waiting_help"),
        ),
    };
    panel(
        look,
        status(look, tone, words.into(), vec![(help.into(), false)], Shrink),
    )
}

/// A test build's Trust line on the previews that list a phone: `SIDELIGHT_PREVIEW_TRUST` = `waiting` or `refused`.
pub fn preview() -> Option<Seen> {
    option_env!("SIDELIGHT_TEST_SWITCHES")?;
    match std::env::var("SIDELIGHT_PREVIEW_TRUST").ok()?.as_str() {
        "waiting" => Some(Seen::Waiting),
        "refused" => Some(Seen::Refused),
        _ => None,
    }
}

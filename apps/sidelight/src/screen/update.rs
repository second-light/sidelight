//! The update box: a newer Sidelight on GitHub, offered over the window before anything else can be pressed; then
//! its download and install, or why it stopped.
use iced::Alignment::Center;
use iced::Length::Fill;
use iced::widget::{button, column, container, hover, progress_bar, row, text};
use iced::{Element, Padding};
use rust_i18n::t;

use super::parts;
use crate::appearance::{self, INTER_SEMIBOLD, Look, Symbol, style, symbol};

/// Where an offered update stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stage {
    Offered,
    Downloading {
        done: u64,
        total: u64,
    },
    Checking,
    /// Windows' admin box is showing, for the installed copy's installer.
    Allow,
    Installing,
    /// Stopped, with the reason in plain words; nothing was changed.
    Failed(String),
}

#[derive(Debug, Clone)]
pub(crate) struct UpdateBox {
    pub version: String,
    pub stage: Stage,
}

#[derive(Debug, Clone)]
pub enum Message {
    Later,
    Update,
    WhatsNew,
    Cancel,
}

impl UpdateBox {
    pub fn view(&self, look: Look) -> Element<'_, Message> {
        let failed = matches!(self.stage, Stage::Failed(_));
        let (mark, tint, title) = match failed {
            true => (Symbol::Alert, look.amber_dot, t!("update_failed_title")),
            false => (
                Symbol::Import,
                look.accent,
                t!("update_title", version = &self.version),
            ),
        };
        let title = row![
            symbol(mark, 16.0, tint),
            text(title).size(14).font(INTER_SEMIBOLD),
        ]
        .spacing(9)
        .align_y(Center);
        let said = |words: String| {
            text(words)
                .size(appearance::TEXT)
                .line_height(1.45)
                .color(look.dim)
        };
        // Under the words, one line: the link to what's new, then how the update is going (the box keeps its size).
        let mb = |bytes: u64| (bytes as f64 / 1e6).round() as u64;
        let going = |words: String| text(words).size(12).color(look.dim);
        let line: Element<'_, Message> = match &self.stage {
            Stage::Offered => whats_new(look, &self.version),
            Stage::Downloading { done, total } => row![
                going(t!("update_downloading", done = mb(*done), total = mb(*total)).into()),
                progress_bar(0.0..=(*total).max(1) as f32, *done as f32)
                    .girth(4)
                    .style(move |_| style::bar(look, 4.0)),
            ]
            .spacing(12)
            .align_y(Center)
            .into(),
            Stage::Checking => going(t!("update_checking").into()).into(),
            Stage::Allow => going(t!("update_allow").into()).into(),
            Stage::Installing => going(t!("update_installing").into()).into(),
            Stage::Failed(_) => iced::widget::Space::new().into(),
        };
        let body: Element<'_, Message> = match &self.stage {
            Stage::Failed(why) => said(format!("{}\n{why}", t!("update_unchanged"))).into(),
            _ => column![
                said(t!("update_message", have = env!("CARGO_PKG_VERSION")).into()),
                container(line).height(16).align_y(Center),
            ]
            .spacing(10)
            .into(),
        };
        let answers = match &self.stage {
            Stage::Offered => parts::choices(
                look,
                (t!("update_later").into(), Some(Message::Later)),
                (t!("update_now").into(), Some(Message::Update)),
            ),
            Stage::Failed(_) => parts::choices(
                look,
                (t!("update_close").into(), Some(Message::Later)),
                (t!("update_try_again").into(), Some(Message::Update)),
            ),
            // Once the download is checked, the swap runs to its end.
            stage => parts::choices(
                look,
                (
                    t!("cancel").into(),
                    matches!(stage, Stage::Downloading { .. }).then_some(Message::Cancel),
                ),
                (t!("update_updating").into(), None),
            ),
        };
        let dialog = container(
            column![
                title,
                container(body).padding(Padding::ZERO.top(8).bottom(16).left(25)),
                answers,
            ]
            .width(Fill),
        )
        .width(400)
        .padding(Padding::new(18.0).bottom(16.0))
        .style(move |_| style::menu_box(look, 14.0));
        // Over the whole window, title bar too; opaque, so nothing behind it can be pressed meanwhile.
        iced::widget::opaque(
            container(dialog)
                .center(Fill)
                .style(move |_| style::scrim(look)),
        )
    }
}

/// "What's new in 1.1.0": the release's page on GitHub, dim, and the text colour under the pointer.
fn whats_new(look: Look, version: &str) -> Element<'static, Message> {
    let words = t!("update_whats_new", version = version).to_string();
    let drawn = move |colour| {
        button(
            row![
                symbol(Symbol::Link, 13.0, colour),
                text(words.clone()).size(12)
            ]
            .spacing(6)
            .align_y(Center),
        )
        .padding(0)
        .style(move |_, status| button::Style {
            text_color: colour,
            ..style::bare(look, status)
        })
        .on_press(Message::WhatsNew)
    };
    hover(drawn(look.dim), drawn(look.text))
}

/// Test builds: `SIDELIGHT_PREVIEW_UPDATE` = `offered`, `downloading`, `checking`, `allow`, `installing` or `failed`
/// shows the box in that state, offering 1.1.0.
pub(crate) fn preview() -> Option<UpdateBox> {
    option_env!("SIDELIGHT_TEST_SWITCHES")?;
    let stage = match std::env::var("SIDELIGHT_PREVIEW_UPDATE").ok()?.as_str() {
        "offered" => Stage::Offered,
        "downloading" => Stage::Downloading {
            done: 13_400_000,
            total: 36_600_000,
        },
        "checking" => Stage::Checking,
        "allow" => Stage::Allow,
        "installing" => Stage::Installing,
        "failed" => Stage::Failed(t!("update_failed_download").into()),
        _ => return None,
    };
    Some(UpdateBox {
        version: "1.1.0".into(),
        stage,
    })
}

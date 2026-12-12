//! The update box: a newer Sidelight on GitHub, offered over the window before anything else can be pressed; then
//! its download and install, or why it stopped.
use iced::Alignment::Center;
use iced::Length::Fill;
use iced::widget::{Column, button, column, container, hover, progress_bar, row, text};
use iced::{Element, Padding};
use rust_i18n::t;

use super::parts;
use crate::appearance::{self, INTER, INTER_SEMIBOLD, Look, Symbol, balance, style, symbol};

/// The box's width, and the room its words have beside the title's mark.
const WIDTH: f32 = 400.0;
const PAD: f32 = 18.0;
const INDENT: f32 = 25.0;
pub(crate) const WORDS_W: f32 = WIDTH - 2.0 * PAD - INDENT;
/// The offered box's title and words, so the working steps keep the box the same size.
const BODY_H: f32 = 69.0;

/// Where an offered update stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stage {
    Offered,
    Downloading {
        done: u64,
        total: u64,
    },
    /// Windows' admin box is showing, for the installed copy's installer.
    Allow,
    /// Checked and being put in place; Sidelight closes and opens again.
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
    /// The tray's Update Available: the box, even after Later.
    Show,
}

impl UpdateBox {
    pub fn view(&self, look: Look) -> Element<'_, Message> {
        let mb = |bytes: u64| (bytes as f64 / 1e6).round() as u64;
        let (top, answers) = match &self.stage {
            Stage::Offered => (
                headed(
                    (Symbol::Import, look.accent),
                    t!("update_title", version = &self.version).into(),
                    column![said(look, t!("update_message").into()), whats_new(look)].spacing(8),
                ),
                parts::choices(
                    look,
                    (t!("update_later").into(), Some(Message::Later)),
                    (t!("update_now").into(), Some(Message::Update)),
                ),
            ),
            Stage::Failed(why) => (
                headed(
                    (Symbol::Alert, look.amber_dot),
                    t!("update_failed_title").into(),
                    column![said(look, why.clone())],
                ),
                parts::choices(
                    look,
                    (t!("update_close").into(), Some(Message::Later)),
                    (t!("devsvc_try_again").into(), Some(Message::Update)),
                ),
            ),
            // Once Update is pressed: only how it's going, in the middle. Once the download is checked, the swap
            // runs to its end.
            stage => {
                let (headline, bar, below) = match *stage {
                    Stage::Downloading { done, total } => (
                        t!("update_downloading"),
                        Some(done as f32 / total.max(1) as f32),
                        t!(
                            "devsvc_downloading_help",
                            done = mb(done),
                            total = mb(total)
                        ),
                    ),
                    Stage::Allow => (t!("update_allow"), None, t!("update_allow_help")),
                    _ => (t!("update_installing"), Some(1.0), t!("update_reopens")),
                };
                let mut going = column![
                    text(headline)
                        .size(appearance::TEXT_TITLE)
                        .font(INTER_SEMIBOLD)
                        .color(look.text)
                ]
                .spacing(10)
                .align_x(Center);
                if let Some(done) = bar {
                    going = going.push(
                        progress_bar(0.0..=1.0, done)
                            .girth(6.0)
                            .style(move |_| style::bar(look, 6.0)),
                    );
                }
                let going = going.push(text(below).size(12.5).color(look.dim));
                (
                    container(going).center_x(Fill).center_y(BODY_H).into(),
                    parts::choices(
                        look,
                        (
                            t!("cancel").into(),
                            matches!(stage, Stage::Downloading { .. }).then_some(Message::Cancel),
                        ),
                        (t!("update_updating").into(), None),
                    ),
                )
            }
        };
        let dialog = container(column![top, answers].spacing(16).width(Fill))
            .width(WIDTH)
            .padding(Padding::new(PAD).bottom(16.0))
            .style(move |_| style::menu_box(look, 14.0));
        // Over the whole window, title bar too; opaque, so nothing behind it can be pressed meanwhile.
        iced::widget::opaque(
            container(dialog)
                .center(Fill)
                .style(move |_| style::scrim(look)),
        )
    }
}

/// The mark and title, with the words under the title.
fn headed<'a>(
    (mark, tint): (Symbol, iced::Color),
    title: String,
    words: Column<'a, Message>,
) -> Element<'a, Message> {
    column![
        row![
            symbol(mark, 16.0, tint),
            text(title).size(14).font(INTER_SEMIBOLD),
        ]
        .spacing(9)
        .align_y(Center),
        container(words).padding(Padding::ZERO.top(8).left(INDENT)),
    ]
    .into()
}

/// Words under a title, each sentence the box sets on its own line wrapped evenly.
fn said<'a>(look: Look, words: String) -> Element<'a, Message> {
    let lines: Vec<String> = words
        .lines()
        .map(|line| balance(line, WORDS_W, appearance::TEXT, INTER))
        .collect();
    text(lines.join("\n"))
        .size(appearance::TEXT)
        .line_height(1.45)
        .color(look.dim)
        .into()
}

/// "What's New": the release's page on GitHub, dim, and the text colour under the pointer.
fn whats_new(look: Look) -> Element<'static, Message> {
    let drawn = move |colour| {
        button(
            row![
                symbol(Symbol::Link, 13.0, colour),
                text(t!("update_whats_new")).size(12)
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

/// Test builds: `SIDELIGHT_PREVIEW_UPDATE` = `offered`, `downloading`, `allow`, `installing` or `failed` shows the
/// box in that state, offering 1.1.0.
pub(crate) fn preview() -> Option<UpdateBox> {
    option_env!("SIDELIGHT_TEST_SWITCHES")?;
    let stage = match std::env::var("SIDELIGHT_PREVIEW_UPDATE").ok()?.as_str() {
        "offered" => Stage::Offered,
        "downloading" => Stage::Downloading {
            done: 13_400_000,
            total: 36_600_000,
        },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::{TEXT_TITLE, text_width};

    /// Every language keeps the box one size from offer to install (titles, the question and each step's two lines
    /// on one line each, every label inside its button) and says why it stopped in at most two lines a sentence:
    /// measured in Inter, with 4 points spare for Windows' rendering.
    #[test]
    fn every_translation_keeps_the_box_its_size() {
        use appearance::TEXT;
        iced::advanced::graphics::text::font_system()
            .write()
            .unwrap()
            .load_font(
                include_bytes!("../appearance/InterVariable.ttf")
                    .as_slice()
                    .into(),
            );
        const SPARE: f32 = 4.0;
        let (beside_mark, across) = (WIDTH - 2.0 * PAD - 16.0 - 9.0, WIDTH - 2.0 * PAD);
        let button = (across - 10.0) / 2.0 - 2.0 * 10.0;
        let failures = [
            "update_failed_download",
            "update_failed_saving",
            "update_failed_check",
            "update_failed_allow",
            "update_failed_replace",
            "update_failed_move",
            "update_failed_installer",
            "update_failed_gone",
        ];
        let mut wrong = Vec::new();
        for locale in rust_i18n::available_locales!() {
            let said = |key: &str| {
                t!(
                    key,
                    locale = locale,
                    version = "1.10.0",
                    done = 100,
                    total = 100
                )
                .to_string()
            };
            let lines = [
                ("update_title", 14.0, INTER_SEMIBOLD, beside_mark),
                ("update_failed_title", 14.0, INTER_SEMIBOLD, beside_mark),
                ("update_message", TEXT, INTER, WORDS_W),
                ("update_downloading", TEXT_TITLE, INTER_SEMIBOLD, across),
                ("update_allow", TEXT_TITLE, INTER_SEMIBOLD, across),
                ("update_installing", TEXT_TITLE, INTER_SEMIBOLD, across),
                ("devsvc_downloading_help", 12.5, INTER, across),
                ("update_allow_help", 12.5, INTER, across),
                ("update_reopens", 12.5, INTER, across),
                ("update_later", TEXT, INTER_SEMIBOLD, button),
                ("update_now", TEXT, INTER_SEMIBOLD, button),
                ("update_close", TEXT, INTER_SEMIBOLD, button),
                ("devsvc_try_again", TEXT, INTER_SEMIBOLD, button),
                ("cancel", TEXT, INTER_SEMIBOLD, button),
                ("update_updating", TEXT, INTER_SEMIBOLD, button),
            ];
            for (key, size, font, room) in lines {
                let words = said(key);
                let width = text_width(&words, size, font);
                if width > room - SPARE || words.contains(key) {
                    wrong.push(format!("{locale} {key}: {width:.0} > {room:.0}: {words}"));
                }
            }
            for key in failures.into_iter().chain(["update_tray", "update_notice"]) {
                let words = said(key);
                let long = words
                    .lines()
                    .any(|line| balance(line, WORDS_W - SPARE, TEXT, INTER).lines().count() > 2);
                if long || words.contains(key) {
                    wrong.push(format!("{locale} {key}: {words}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

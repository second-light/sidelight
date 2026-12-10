//! The main page (boards 2 and 3): the drop area for an app file, Import, and the links under it.
use std::path::PathBuf;

use iced::widget::{Space, button, column, container, hover, row, stack, text};
use iced::{Center, Element, Fill, Task, padding};
use rust_i18n::t;
use sidelight_utils::Package;

use super::parts::main_button;
use crate::appearance::{self, INTER_SEMIBOLD, Look, Symbol, style, symbol, symbol_stroke};

const GITHUB_URL: &str = "https://github.com/second-light/sidelight";
const DONATE_URL: &str = "https://github.com/sponsors/claration";
/// The app files Sidelight opens.
const KINDS: [&str; 2] = ["ipa", "tipa"];

#[derive(Debug, Clone)]
pub enum Message {
    /// A file is held over the window (true), or taken away again.
    Hovered(bool),
    Dropped(Vec<PathBuf>),
    /// Import: the file picker, then the file chosen in it, if any.
    Import,
    Picked(Option<PathBuf>),
    /// An app file read: the install page takes over (screen/mod.rs).
    Opened(Package),
    GitHub,
    Support,
}

#[derive(Debug, Clone, Default)]
pub struct GeneralScreen {
    /// A file is held over the window: the drop area lights up (board 3).
    lit: bool,
}

/// The first of `files` that reads as an app, as the message that opens it.
fn first_app(files: impl IntoIterator<Item = PathBuf>) -> Task<Message> {
    match files.into_iter().find_map(|file| Package::new(file).ok()) {
        Some(app) => Task::done(Message::Opened(app)),
        None => Task::none(),
    }
}

async fn pick_file() -> Option<PathBuf> {
    let picker = rfd::AsyncFileDialog::new()
        .add_filter(t!("ipa"), &KINDS)
        .set_title(t!("select_ipa"));
    picker
        .pick_file()
        .await
        .map(|file| file.path().to_path_buf())
}

impl GeneralScreen {
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Hovered(lit) => {
                self.lit = lit;
                Task::none()
            }
            Message::Dropped(files) => {
                self.lit = false;
                let is_app = |file: &PathBuf| {
                    let kind = file.extension().and_then(|kind| kind.to_str());
                    kind.is_some_and(|kind| KINDS.contains(&kind))
                };
                first_app(files.into_iter().filter(is_app))
            }
            Message::Import => Task::perform(pick_file(), Message::Picked),
            Message::Picked(file) => first_app(file),
            Message::GitHub => {
                let _ = open::that(GITHUB_URL);
                Task::none()
            }
            Message::Support => {
                let _ = open::that(DONATE_URL);
                Task::none()
            }
            Message::Opened(_) => Task::none(),
        }
    }

    /// Board 2: the drop area and, under it, the quiet links and Import; board 3 while a file is held over it.
    pub fn view(&self, look: Look, scale: f32) -> Element<'_, Message> {
        let lit = self.lit;
        let (title, help) = if lit {
            (t!("drop_let_go"), t!("drop_let_go_help"))
        } else {
            (t!("drop_here"), t!("drop_kinds"))
        };
        let well = container(symbol_stroke(
            Symbol::Import,
            28.0,
            1.6,
            if lit { look.on_accent } else { look.accent },
        ))
        .center(64)
        .style(move |_| style::well(if lit { look.accent } else { look.well }));
        let words = column![
            container(well).padding(padding::bottom(8)),
            text(title)
                .size(appearance::TEXT_DROP)
                .font(INTER_SEMIBOLD)
                .line_height(appearance::LINE),
            text(help)
                .size(12.5)
                .color(look.dim)
                .line_height(appearance::LINE),
        ]
        .spacing(6)
        .align_x(Center);
        let area = stack![
            appearance::drop_back(look, lit, scale),
            container(words).center(Fill),
        ];

        let link = |s: Symbol, words: String, message: Message| {
            let drawn = move |colour| {
                button(
                    row![symbol(s, 13.0, colour), text(words.clone()).size(12)]
                        .spacing(6)
                        .align_y(Center),
                )
                .padding(0)
                .style(move |_, status| button::Style {
                    text_color: colour,
                    ..style::bare(look, status)
                })
                .on_press(message.clone())
            };
            // Dim, and the text colour (symbol too) under the pointer.
            hover(drawn(look.dim), drawn(look.text))
        };
        let import = main_button(
            look,
            Symbol::Import,
            t!("import").into(),
            true,
            Some(Message::Import),
        )
        .width(200);
        let foot = row![
            container(
                row![
                    link(Symbol::Star, t!("star_on_github").into(), Message::GitHub),
                    link(Symbol::Heart, t!("support").into(), Message::Support),
                ]
                .spacing(16)
            )
            .padding(padding::left(2)),
            Space::new().width(Fill),
            import,
        ]
        .spacing(16)
        .align_y(Center);

        column![area, foot].spacing(appearance::GAP).into()
    }
}

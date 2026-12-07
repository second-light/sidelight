use iced::widget::{Space, button, column, container, hover, row, stack, text};
use iced::{Center, Element, Fill, Padding, Task};
use plume_utils::Package;
use rust_i18n::t;

use crate::appearance::{self, INTER_SEMIBOLD, Look, Symbol, style, symbol, symbol_stroke};

const GITHUB_URL: &str = "https://github.com/second-light/sidelight";
const DONATE_URL: &str = "https://github.com/sponsors/claration";

#[derive(Debug, Clone)]
pub enum Message {
    FilesHovered,
    FilesHoveredLeft,
    FilesDropped(Vec<std::path::PathBuf>),
    OpenFileDialog,
    FileSelected(Option<std::path::PathBuf>),
    NavigateToInstaller(plume_utils::Package),
    OpenGitHub,
    OpenDonate,
}

#[derive(Debug, Clone, Default)]
pub struct GeneralScreen {
    /// A file is held over the window: the drop area lights up (board 3).
    lit: bool,
}

impl GeneralScreen {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenFileDialog => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter(t!("ipa"), &["ipa", "tipa"])
                            .set_title(t!("select_ipa"))
                            .pick_file()
                            .await
                            .map(|file| file.path().to_path_buf())
                    },
                    Message::FileSelected,
                );
            }
            Message::FileSelected(path) => {
                if let Some(path) = path {
                    if let Ok(package) = Package::new(path) {
                        return Task::done(Message::NavigateToInstaller(package));
                    }
                }
                Task::none()
            }
            Message::FilesHovered | Message::FilesHoveredLeft => {
                self.lit = matches!(message, Message::FilesHovered);
                Task::none()
            }
            Message::FilesDropped(paths) => {
                self.lit = false;
                for path in paths {
                    if let Some(ext) = path.extension() {
                        if ext == "ipa" || ext == "tipa" {
                            if let Ok(package) = Package::new(path) {
                                return Task::done(Message::NavigateToInstaller(package));
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::OpenGitHub => {
                let _ = open::that(GITHUB_URL);
                Task::none()
            }
            Message::OpenDonate => {
                let _ = open::that(DONATE_URL);
                Task::none()
            }
            _ => Task::none(),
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
            container(well).padding(Padding {
                bottom: 8.0,
                ..Padding::ZERO
            }),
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
                .style(move |_, _| button::Style {
                    text_color: colour,
                    ..style::link(look, button::Status::Active)
                })
                .on_press(message.clone())
            };
            // Dim, and the text colour (symbol too) under the pointer.
            hover(drawn(look.dim), drawn(look.text))
        };
        let import = button(
            container(
                row![
                    symbol(Symbol::Import, 16.0, look.on_accent),
                    text(t!("import")).font(INTER_SEMIBOLD),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .center(Fill),
        )
        .padding(0)
        .on_press(Message::OpenFileDialog)
        .width(200)
        .height(appearance::MAIN_H)
        .style(move |_, status| style::primary(look, status));
        let foot = row![
            container(
                row![
                    link(
                        Symbol::Star,
                        t!("star_on_github").into(),
                        Message::OpenGitHub
                    ),
                    link(Symbol::Heart, t!("support").into(), Message::OpenDonate),
                ]
                .spacing(16)
            )
            .padding(Padding {
                left: 2.0,
                ..Padding::ZERO
            }),
            Space::new().width(Fill),
            import,
        ]
        .spacing(16)
        .align_y(Center);

        column![area, foot].spacing(appearance::GAP).into()
    }
}

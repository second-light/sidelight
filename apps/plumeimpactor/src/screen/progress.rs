//! Installing, finished and failed (boards 11, 12 and 13).
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

use iced::Alignment::Center;
use iced::Length::Fill;
use iced::widget::{Column, button, column, container, image, progress_bar, row, text};
use iced::{Border, Color, Element, Font, Padding, Shadow, Task, Vector};
use plume_utils::Device;
use rust_i18n::t;

use super::package::IOS_ICON_CORNER_RADIUS_FACTOR;
use super::plain_error::{PlainError, percent_text, plain_error};
use crate::appearance::{
    self, INTER, INTER_MEDIUM, INTER_SEMIBOLD, LINE, Look, Symbol, balance, style, symbol,
    symbol_stroke, text_width,
};

type ProgressReceiver = Arc<Mutex<mpsc::Receiver<(String, i32)>>>;

const ICON: f32 = 64.0;
const BAR_W: f32 = 360.0;
const NOTE_W: f32 = 320.0;
/// The error box's width (420) less its padding and border.
const ERROR_MARGIN: f32 = 16.0;
const ERROR_W: f32 = 420.0 - 2.0 * ERROR_MARGIN - 2.0;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Message {
    InstallationProgress(String, i32),
    InstallationError(String),
    InstallationFinished,
    /// The device's own names for the apps a failure lists.
    AppNames(HashMap<String, String>),
    Back,
}

#[derive(Debug, Clone)]
pub struct ProgressScreen {
    pub status: String,
    pub progress: i32,
    pub is_installing: bool,
    pub progress_rx: Option<ProgressReceiver>,
    pub app: String,
    pub icon: Option<image::Handle>,
    pub device: Option<Device>,
    pub failure: Option<PlainError>,
    names: HashMap<String, String>,
}

impl ProgressScreen {
    pub fn new() -> Self {
        Self {
            status: String::new(),
            progress: 0,
            is_installing: false,
            progress_rx: None,
            app: String::new(),
            icon: None,
            device: None,
            failure: None,
            names: HashMap::new(),
        }
    }

    pub fn start_installation(
        &mut self,
        rx: ProgressReceiver,
        app: String,
        icon: Option<image::Handle>,
        device: Option<Device>,
    ) {
        *self = Self {
            is_installing: true,
            progress_rx: Some(rx),
            app,
            icon,
            device,
            ..Self::new()
        };
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::InstallationProgress(status, progress) => {
                if progress == -1 {
                    return self.fail(&status);
                }
                self.status = status;
                self.progress = progress;
                if progress >= 100 {
                    self.progress_rx = None;
                    self.is_installing = false;
                    return Task::done(Message::InstallationFinished);
                }
                Task::none()
            }
            Message::InstallationError(error) => self.fail(&error),
            Message::InstallationFinished => {
                self.progress = 100;
                self.progress_rx = None;
                self.is_installing = false;
                Task::none()
            }
            Message::AppNames(names) => {
                self.names = names;
                Task::none()
            }
            Message::Back => Task::none(),
        }
    }

    /// The device as the device menu names it ("This Mac", or iPhone or iPad when it gave no name).
    fn device_name(&self) -> String {
        self.device.as_ref().map(super::top_bar::name).unwrap_or_default()
    }

    /// The failed state; when the words name apps, asks the device what it calls them.
    fn fail(&mut self, raw: &str) -> Task<Message> {
        let failure = plain_error(raw);
        self.progress = -1;
        self.progress_rx = None;
        self.is_installing = false;
        let ask = (!failure.apps.is_empty())
            .then(|| self.device.clone())
            .flatten();
        self.failure = Some(failure);
        match ask {
            Some(device) => Task::perform(
                async move { device.app_names().await.unwrap_or_default() },
                Message::AppNames,
            ),
            None => Task::none(),
        }
    }

    pub fn view(&self, look: Look) -> Element<'_, Message> {
        let device = self.device_name();
        let centre = match (&self.failure, self.progress >= 100) {
            (Some(failure), _) => self.failed(look, failure),
            (None, true) => column![
                well(look.green, Symbol::Check),
                words(t!("progress_finished"), appearance::TEXT_TITLE, look.text)
                    .font(INTER_SEMIBOLD),
                words(
                    t!("progress_now_on", app = self.app, device = device),
                    12.5,
                    look.dim
                ),
            ],
            (None, false) => self.installing(look, &device),
        };
        column![
            container(centre.spacing(4).align_x(Center)).center(Fill),
            self.back(look)
        ]
        .spacing(appearance::GAP)
        .into()
    }

    fn installing(&self, look: Look, device: &str) -> Column<'_, Message> {
        let step = match percent_text(self.progress) {
            Some(percent) if !self.status.is_empty() => format!("{} · {percent}", self.status),
            Some(percent) => percent,
            None => self.status.clone(),
        };
        let bar = progress_bar(0.0..=100.0, self.progress.clamp(0, 100) as f32)
            .length(BAR_W)
            .girth(6.0)
            .style(move |_| style::bar(look));
        let note = balance(
            &t!("progress_keep_connected"),
            NOTE_W,
            appearance::TEXT_HELP,
            INTER,
        );
        column![
            gap_below(app_icon(look, self.icon.clone()), 10.0),
            words(
                t!("progress_installing", app = self.app),
                appearance::TEXT_TITLE,
                look.text
            )
            .font(INTER_SEMIBOLD),
            words(t!("progress_on", device = device), 12.5, look.dim),
            container(bar).padding(Padding {
                top: 14.0,
                bottom: 4.0,
                ..Padding::ZERO
            }),
            words(step, 12.5, look.dim),
            container(centred(note, appearance::TEXT_HELP, 1.4, look.dim, INTER)).padding(
                Padding {
                    top: 10.0,
                    ..Padding::ZERO
                }
            ),
        ]
    }

    /// The error's words in a box, and the apps it names by the device's own names where it gave them.
    fn failed(&self, look: Look, failure: &PlainError) -> Column<'_, Message> {
        let body = balance(&failure.body, ERROR_W, appearance::TEXT_HELP, INTER);
        let names: Vec<String> = failure
            .apps
            .iter()
            .map(|id| self.names.get(id).unwrap_or(id).clone())
            .collect();
        // As wide as the widest line, words or app name, with an even margin: no empty band either side.
        let widest = body
            .lines()
            .map(|line| text_width(line, appearance::TEXT_HELP, INTER))
            .chain(
                names
                    .iter()
                    .map(|name| text_width(name, appearance::TEXT_HELP, INTER_MEDIUM)),
            )
            .fold(0.0, f32::max);
        let mut inside = column![centred(body, appearance::TEXT_HELP, 1.45, look.text, INTER)]
            .spacing(6)
            .width(Fill)
            .align_x(Center);
        if !names.is_empty() {
            inside = inside.push(
                Column::from_iter(names.into_iter().map(|name| {
                    centred(name, appearance::TEXT_HELP, 1.45, look.text, INTER_MEDIUM).into()
                }))
                .align_x(Center),
            );
        }
        let error = container(inside)
            .padding([10.0, ERROR_MARGIN])
            .width(widest.ceil().min(ERROR_W) + 2.0 * ERROR_MARGIN + 2.0)
            .style(move |_| style::field_box(look, false));
        column![
            well(look.red, Symbol::X),
            words(failure.title.clone(), appearance::TEXT_TITLE, look.text).font(INTER_SEMIBOLD),
            container(error).padding(Padding {
                top: 12.0,
                ..Padding::ZERO
            }),
        ]
    }

    /// Back, which waits while the app is installing.
    fn back(&self, look: Look) -> Element<'_, Message> {
        let ready = !self.is_installing;
        let ink = if ready {
            look.text
        } else {
            look.text.scale_alpha(0.4)
        };
        let label = row![
            symbol(Symbol::Back, 16.0, ink),
            text(t!("back")).font(INTER_SEMIBOLD)
        ]
        .spacing(8)
        .align_y(Center);
        button(container(label).center(Fill))
            .width(Fill)
            .height(appearance::MAIN_H)
            .padding(0)
            .style(move |_, status| style::secondary(look, status))
            .on_press_maybe(ready.then_some(Message::Back))
            .into()
    }
}

impl Default for ProgressScreen {
    fn default() -> Self {
        Self::new()
    }
}

fn words<'a>(content: impl Into<String>, size: f32, color: Color) -> text::Text<'a> {
    text(content.into())
        .size(size)
        .color(color)
        .line_height(LINE)
}

/// Lines already balanced, each centred.
fn centred<'a>(lines: String, size: f32, height: f32, color: Color, font: Font) -> text::Text<'a> {
    text(lines)
        .size(size)
        .line_height(height)
        .color(color)
        .font(font)
        .align_x(Center)
}

fn gap_below<'a>(part: impl Into<Element<'a, Message>>, gap: f32) -> Element<'a, Message> {
    container(part)
        .padding(Padding {
            bottom: gap,
            ..Padding::ZERO
        })
        .into()
}

/// The finished tick or the failed cross in its tinted round well.
fn well<'a>(color: Color, mark: Symbol) -> Element<'a, Message> {
    gap_below(
        container(symbol_stroke(mark, 28.0, 1.6, color))
            .center(ICON)
            .style(move |_| style::well(color.scale_alpha(0.14))),
        10.0,
    )
}

/// The app's icon with the boards' soft shadow, or the grid when it has none.
fn app_icon<'a>(look: Look, icon: Option<image::Handle>) -> Element<'a, Message> {
    let radius = ICON * IOS_ICON_CORNER_RADIUS_FACTOR;
    let picture: Element<'a, Message> = match icon {
        Some(handle) => image(handle).width(ICON).height(ICON).into(),
        None => container(symbol(Symbol::Grid, ICON * 0.4, look.dim))
            .center(ICON)
            .style(move |_| container::Style {
                background: Some(look.raised.into()),
                border: Border {
                    color: look.line,
                    width: 1.0,
                    radius: radius.into(),
                },
                ..container::Style::default()
            })
            .into(),
    };
    container(picture)
        .style(move |_| container::Style {
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
                offset: Vector::new(0.0, 6.0),
                blur_radius: 14.0,
            },
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_is_named_as_the_device_menu_names_it() {
        let mut screen = ProgressScreen::new();
        let device = |name: &str, is_mac: bool| Device {
            name: name.into(),
            udid: "u".into(),
            device_id: 1,
            usbmuxd_device: None,
            tunnel: None,
            is_mac,
            tablet: true,
        };
        screen.device = Some(device("", false));
        assert_eq!(screen.device_name(), "iPad");
        screen.device = Some(device("Studio Mac", true));
        assert_eq!(screen.device_name(), "This Mac");
        screen.device = Some(device("Fern's iPad", false));
        assert_eq!(screen.device_name(), "Fern's iPad");
    }
}

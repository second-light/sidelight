//! The top row (boards 2, 4, 5, 14): the device menu and the cogwheel on the start screen and its pages; on Settings,
//! the back arrow and the page's name first, the device menu on the right.
use iced::Alignment::Center;
use iced::Length::Fill;
use iced::widget::{Row, Space, button, column, container, row, text};
use iced::{Element, Padding};
use idevice::usbmuxd::Connection;
use plume_utils::Device;
use rust_i18n::t;

use super::{ImpactorScreen, ImpactorScreenType, Message, Sidelight};

// iced draws a border inside the padding, the boards' web pages outside it: so each padding here is the board's plus
// the 1-point border.
use crate::appearance::{self, Align, INTER_SEMIBOLD, Look, Symbol, style, symbol};

/// The widest a device's name is drawn, in the menu and on its button.
const NAME_W: f32 = 200.0;
/// The menu's own width on the boards, wider only for a long name.
const MENU_W: f32 = 250.0;
const TAG_SIZE: f32 = 10.5;

/// The name shown for `device`: "This Mac" in the reader's language, and a bare iPhone or iPad when the device didn't
/// say its name.
fn name(device: &Device) -> String {
    let name = if device.is_mac {
        t!("this_mac").to_string()
    } else if device.name.trim().is_empty() {
        if device.tablet { "iPad" } else { "iPhone" }.to_string()
    } else {
        device.name.clone()
    };
    appearance::fit(&name, NAME_W, appearance::TEXT, INTER_SEMIBOLD)
}

/// How `device` is connected: USB or Wi-Fi; none for this Mac or a device reached from anywhere.
fn tag(device: &Device) -> Option<String> {
    match device.usbmuxd_device.as_ref()?.connection_type {
        Connection::Usb => Some("USB".into()),
        Connection::Network(_) => Some(t!("wifi").to_string()),
        Connection::Unknown(_) => None,
    }
}

/// A device's symbol in the accent, its name in 600 and its connection as a small tag.
fn parts<'a>(look: Look, device: &Device) -> Row<'a, Message> {
    let kind = if device.is_mac {
        Symbol::Laptop
    } else if device.tablet {
        Symbol::Tablet
    } else {
        Symbol::Phone
    };
    let mut parts = row![
        symbol(kind, 16.0, look.accent),
        text(name(device)).font(INTER_SEMIBOLD),
    ];
    if let Some(tag) = tag(device) {
        parts = parts.push(
            container(
                text(tag)
                    .size(TAG_SIZE)
                    .font(INTER_SEMIBOLD)
                    .line_height(1.2),
            )
            .padding([2, 6])
            .style(move |_| style::tag(look)),
        );
    }
    parts.spacing(8).align_y(Center)
}

/// The menu's width: the boards' 250, or enough for the longest name and its tag.
fn menu_width(devices: &[Device]) -> f32 {
    let widest = devices
        .iter()
        .map(|d| {
            let tag = tag(d).map_or(0.0, |t| {
                appearance::text_width(&t, TAG_SIZE, INTER_SEMIBOLD) + 12.0
            });
            appearance::text_width(&name(d), appearance::TEXT, INTER_SEMIBOLD) + tag
        })
        .fold(0.0, f32::max);
    // Around the name and tag: the menu's padding and border 12, a row's padding 18, symbol 16, tick 14, gaps 32.
    MENU_W.max((92.0 + widest).ceil())
}

fn square<'a>(look: Look, s: Symbol, message: Message) -> Element<'a, Message> {
    button(container(symbol(s, 16.0, look.text)).center(Fill))
        .width(appearance::SQUARE)
        .height(appearance::SQUARE)
        .padding(0)
        .style(move |_, status| style::square(look, status))
        .on_press(message)
        .into()
}

impl Sidelight {
    pub(super) fn view_top_bar(&self) -> Element<'_, Message> {
        let look = self.look();
        let title = match &self.current_screen {
            ImpactorScreen::Settings(_) => Some(t!("settings")),
            ImpactorScreen::Utilities(_) => Some(t!("utilities")),
            _ => None,
        };
        let align = if title.is_some() {
            Align::Right
        } else {
            Align::Left
        };
        let devices = self.device_menu_button(look, align);
        let top = match title {
            Some(title) => row![
                square(look, Symbol::Back, Message::PreviousScreen),
                text(title)
                    .size(appearance::TEXT_TITLE)
                    .font(INTER_SEMIBOLD),
                Space::new().width(Fill),
                devices,
            ],
            None => row![
                devices,
                Space::new().width(Fill),
                square(
                    look,
                    Symbol::Cog,
                    Message::NavigateToScreen(ImpactorScreenType::Settings)
                ),
            ],
        };
        top.spacing(10)
            .height(appearance::SQUARE)
            .align_y(Center)
            .into()
    }

    fn device_menu_button(&self, look: Look, align: Align) -> Element<'_, Message> {
        let chev = symbol(Symbol::Chev, 14.0, look.dim);
        let label = match &self.selected_device {
            Some(device) => parts(look, device).push(chev),
            None => row![
                symbol(Symbol::Phone, 16.0, look.dim),
                text(t!("no_device")).color(look.dim),
                chev,
            ]
            .spacing(8)
            .align_y(Center),
        };
        let open = self.device_menu;
        let mut chip = button(container(label).height(Fill).align_y(Center))
            .height(appearance::SQUARE)
            .padding(Padding {
                left: 12.0,
                right: 11.0,
                ..Padding::ZERO
            })
            .style(move |_, status| style::chip(look, open, status));
        if !self.devices.is_empty() {
            chip = chip.on_press(Message::DeviceMenu(true));
        }
        appearance::popover(
            appearance::ringed(open, look, appearance::RADIUS, chip),
            open.then(|| self.device_menu(look)),
            align,
            Message::DeviceMenu(false),
        )
    }

    fn device_menu(&self, look: Look) -> Element<'_, Message> {
        let chosen = self.selected_device.as_ref().map(|d| d.device_id);
        let rows = self.devices.iter().map(|device| {
            let on = chosen == Some(device.device_id);
            let mut row = parts(look, device).push(Space::new().width(Fill));
            if on {
                row = row.push(symbol(Symbol::Check, 14.0, look.accent));
            }
            button(container(row).height(Fill).align_y(Center))
                .width(Fill)
                .height(appearance::SQUARE)
                .padding([0, 9])
                .style(move |_, status| style::menu_row(look, on, status))
                .on_press(Message::DeviceChosen(device.device_id))
                .into()
        });
        container(column(rows).spacing(2))
            .padding(6)
            .width(menu_width(&self.devices))
            .style(move |_| style::menu_box(look, appearance::RADIUS_GROUP))
            .into()
    }
}

//! Pieces the install page and Settings share: a group with its heading, a setting's row, the small buttons, a field
//! you choose from and its menu.
use iced::Alignment::Center;
use iced::Length::{self, Fill, Shrink};
use iced::widget::{Column, Row, Space, button, column, container, row, rule, text};
use iced::{Color, Element, Padding};

use crate::appearance::{
    self, Align, INTER_MEDIUM, INTER_SEMIBOLD, LINE, Look, RADIUS, Symbol, popover, ringed, style, symbol,
};

/// Cancel and the main button below a question or sign-in: two halves of the full width, at the main buttons' height.
pub(super) fn choices<'a, M: Clone + 'a>(
    look: Look,
    cancel: (String, M),
    go: (String, Option<M>),
) -> Element<'a, M> {
    let choice = |label: String, primary: bool| {
        button(text(label).font(INTER_SEMIBOLD).center())
            .width(Fill)
            .height(appearance::MAIN_H)
            .padding(0)
            .style(move |_, status| {
                if primary {
                    style::primary(look, status)
                } else {
                    style::secondary(look, status)
                }
            })
    };
    row![
        choice(cancel.0, false).on_press(cancel.1),
        choice(go.0, true).on_press_maybe(go.1),
    ]
    .spacing(10)
    .into()
}

pub(super) fn words<'a>(content: impl Into<String>, size: f32, color: Color) -> text::Text<'a> {
    text(content.into())
        .size(size)
        .color(color)
        .line_height(LINE)
}

/// An options group: its name, then its box.
pub(super) fn group<'a, M: 'a>(
    look: Look,
    title: impl Into<String>,
    body: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    headed(look, title, None, false, body)
}

/// A group whose heading carries a control on its right (a switch, a small button); `strong` is the
/// heading Refresh from anywhere has, 13 points in the text colour.
pub(super) fn headed<'a, M: 'a>(
    look: Look,
    title: impl Into<String>,
    control: Option<Element<'a, M>>,
    strong: bool,
    body: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let name = if strong {
        words(title, appearance::TEXT, look.text)
    } else {
        words(title, appearance::TEXT_HELP, look.dim)
    };
    let mut head = Row::new()
        .push(name.font(INTER_SEMIBOLD).width(Fill))
        .align_y(Center);
    if let Some(control) = control {
        head = head.push(control);
    }
    column![
        container(head).padding(Padding {
            left: 4.0,
            bottom: if strong { 8.0 } else { 6.0 },
            ..Padding::ZERO
        }),
        container(body)
            .width(Fill)
            .padding(1)
            .style(move |_| style::group(look)),
    ]
    .into()
}

pub(super) fn line<'a, M: 'a>(look: Look) -> Element<'a, M> {
    rule::horizontal(1)
        .style(move |_| style::divider(look))
        .into()
}

/// A setting's row: its name (and a line of help) on the left, its control on the right.
pub(super) fn setting<'a, M: 'a>(
    look: Look,
    name: impl Into<String>,
    help: Option<String>,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let mut names = column![words(name, appearance::TEXT, look.text)]
        .spacing(1)
        .width(Fill);
    if let Some(help) = help {
        names = names.push(words(help, appearance::TEXT_HELP, look.dim));
    }
    // At least 40 points tall, as a row with only a switch is.
    let tall = Space::new().height(appearance::SMALL_H);
    container(row![names, Space::new().width(12), control.into(), tall].align_y(Center))
        .padding([6, 12])
        .into()
}

pub(super) fn note<'a>(look: Look, words: impl Into<String>) -> text::Text<'a> {
    text(words.into())
        .size(appearance::TEXT_HELP)
        .color(look.dim)
        .line_height(1.4)
}

/// The small 28-point buttons; an empty label makes a square one for its symbol.
pub(super) fn small<M: Clone + 'static>(
    look: Look,
    label: String,
    mark: Option<Symbol>,
    message: Option<M>,
) -> Element<'static, M> {
    let ink = if message.is_some() {
        look.text
    } else {
        look.text.scale_alpha(0.4)
    };
    let square = label.is_empty();
    let mut inside = row![].spacing(6).align_y(Center);
    if let Some(mark) = mark {
        inside = inside.push(symbol(mark, 13.0, ink));
    }
    if !square {
        inside = inside.push(text(label).size(12.5).font(INTER_MEDIUM).line_height(LINE));
    }
    button(container(inside).center_y(Fill).center_x(if square {
        Fill
    } else {
        iced::Length::Shrink
    }))
    .height(appearance::SMALL_H)
    .width(if square {
        iced::Length::Fixed(appearance::SMALL_H)
    } else {
        iced::Length::Shrink
    })
    .padding(Padding::from([0.0, if square { 0.0 } else { 13.0 }]))
    .style(move |_, status| style::small(look, status))
    .on_press_maybe(message)
    .into()
}

/// A menu's row: its name, a line of help if it has one, and a tick when chosen.
pub(super) fn menu_row<M: Clone + 'static>(
    look: Look,
    name: String,
    help: Option<String>,
    chosen: bool,
    message: M,
) -> Element<'static, M> {
    let tall = help.is_some();
    let mut names = column![words(name, appearance::TEXT, look.text)].spacing(1);
    if let Some(help) = help {
        names = names.push(
            text(help)
                .size(appearance::TEXT_HELP)
                .color(look.dim)
                .line_height(1.35),
        );
    }
    let mut row = row![names.width(Fill)].align_y(Center);
    if chosen {
        row = row.push(symbol(Symbol::Check, 14.0, look.accent));
    }
    button(container(row).center_y(if tall { iced::Length::Shrink } else { Fill }))
        .width(Fill)
        .height(if tall {
            iced::Length::Shrink
        } else {
            iced::Length::Fixed(appearance::SQUARE)
        })
        .padding(if tall { [6, 9] } else { [0, 9] })
        .style(move |_, status| style::menu_row(look, chosen, status))
        .on_press(message)
        .into()
}


/// A field you choose from: its value and a chevron, ringed while `menu` shows under it. 26 points tall when `width`
/// is `Shrink` (the team picker, on the raised fill), else a 32-point field.
pub(super) fn select<M: Clone + 'static>(
    look: Look,
    open: bool,
    value: String,
    width: Length,
    toggle: M,
    dismiss: M,
    menu: Element<'static, M>,
) -> Element<'static, M> {
    let mini = width == Shrink;
    let radius = if mini { 7.0 } else { RADIUS };
    let value = words(value, if mini { 12.0 } else { appearance::TEXT }, look.text);
    let field = button(
        row![
            value.width(if mini { Shrink } else { Fill }),
            symbol(Symbol::Chev, 14.0, look.dim)
        ]
        .spacing(8)
        .height(Fill)
        .align_y(Center),
    )
    .width(width)
    .height(if mini { 26.0 } else { appearance::FIELD_H })
    .padding(Padding {
        left: 11.0,
        right: 10.0,
        ..Padding::ZERO
    })
    .style(move |_, status| {
        let mut s = style::select(look, open, status);
        if mini {
            s.background = Some(
                match status {
                    button::Status::Hovered => look.hover(look.raised),
                    button::Status::Pressed => look.press(look.raised),
                    _ => look.raised,
                }
                .into(),
            );
            s.border.radius = radius.into();
        }
        s
    })
    .on_press(toggle);
    popover(ringed(open, look, radius, field), open.then_some(menu), Align::Right, dismiss)
}

/// A menu's box round its rows.
pub(super) fn menu<M: 'static>(
    look: Look,
    width: f32,
    rows: impl IntoIterator<Item = Element<'static, M>>,
) -> Element<'static, M> {
    container(Column::from_iter(rows).spacing(2))
        .padding(6)
        .width(width)
        .style(move |_| style::menu_box(look, appearance::RADIUS_GROUP))
        .into()
}

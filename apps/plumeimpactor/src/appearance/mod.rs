use iced::{Color, Theme, color};

mod button;
mod drop;
mod fonts;
mod look;
mod picklist;
pub(crate) mod style;
mod symbols;
mod widgets;

pub(crate) use button::{p_button, s_button};
#[allow(unused)]
pub(crate) use fonts::{
    HACK, INTER, INTER_MEDIUM, INTER_SEMIBOLD, CHEVRON_BACK, DOWNLOAD, FILE, GEAR, MINUS, PLUS, SHARE, STAR, WRENCH, icon, icon_text,
    balance, fit, load_fonts, text_width,
};
pub(crate) use drop::drop_back;
pub(crate) use look::Look;
pub(crate) use picklist::s_pick_list;
#[allow(unused)]
pub(crate) use symbols::{Symbol, symbol, symbol_stroke};
#[allow(unused)]
pub(crate) use widgets::{Align, dot, nudge, popover, radio, ringed, shift, standby, switch, tick};

// The new look's measures (REDESIGN.md, "The look, written down").
pub(crate) const MARGIN: f32 = 16.0;
/// The page's top margin: 8 under the Mac's 28-point title bar (the page runs under it), 12 under Windows' own.
pub(crate) const PAGE_TOP: f32 = if cfg!(target_os = "macos") { 36.0 } else { 12.0 };
pub(crate) const GAP: f32 = 12.0;
/// Room at the page's right edge for a list's scroll handle: lists run into it, everything else stops short of it.
pub(crate) const GUTTER: f32 = 10.0;
pub(crate) const INNER: f32 = 8.0;
pub(crate) const RADIUS: f32 = 10.0;
pub(crate) const RADIUS_GROUP: f32 = 12.0;
pub(crate) const RADIUS_DROP: f32 = 16.0;
pub(crate) const RADIUS_SMALL: f32 = 8.0;
pub(crate) const MAIN_H: f32 = 38.0;
pub(crate) const MAIN_H_POPUP: f32 = 32.0;
pub(crate) const SMALL_H: f32 = 28.0;
pub(crate) const SQUARE: f32 = 34.0;
pub(crate) const FIELD_H: f32 = 32.0;
pub(crate) const TEXT_NOTE: f32 = 11.0;
pub(crate) const TEXT_HELP: f32 = 12.0;
pub(crate) const TEXT: f32 = 13.0;
pub(crate) const TEXT_TITLE: f32 = 15.0;
pub(crate) const TEXT_DROP: f32 = 17.0;
/// Inter's own line height (the boards' "normal"); iced's default is 1.3. For lines stacked one on another.
pub(crate) const LINE: f32 = 1.21;

pub(crate) const THEME_CORNER_RADIUS: f32 = 4.0;
pub(crate) const THEME_FONT_SIZE: f32 = 12.0;
pub(crate) const THEME_PADDING: f32 = 9.0;
pub(crate) const THEME_ICON_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlumeTheme {
    PlumeDark,
}

impl PlumeTheme {
    pub(crate) fn to_iced_theme(self) -> Theme {
        Self::plume_dark()
    }

    fn plume_dark() -> Theme {
        Theme::custom(
            "Plume Dark".to_string(),
            iced::theme::Palette {
                background: color!(0x282021),
                text: color!(0xf2d5cf),
                primary: color!(0xd3869b),
                success: color!(0xd9a6b3),
                danger: color!(0xe78a8a),
                warning: color!(0xf4b8c4),
            },
        )
    }
}

impl Default for PlumeTheme {
    fn default() -> Self {
        Self::PlumeDark
    }
}

pub(crate) fn lighten(color: Color, amount: f32) -> Color {
    Color {
        r: (color.r + amount).min(1.0),
        g: (color.g + amount).min(1.0),
        b: (color.b + amount).min(1.0),
        a: color.a,
    }
}

pub(crate) fn darken(color: Color, amount: f32) -> Color {
    Color {
        r: (color.r - amount).max(0.0),
        g: (color.g - amount).max(0.0),
        b: (color.b - amount).max(0.0),
        a: color.a,
    }
}

mod drop;
mod fonts;
mod look;
pub(crate) mod style;
mod symbols;
mod widgets;

#[allow(unused)]
pub(crate) use fonts::{
    HACK, INTER, INTER_MEDIUM, INTER_SEMIBOLD, CHEVRON_BACK, DOWNLOAD, FILE, GEAR, MINUS, PLUS, SHARE, STAR, WRENCH, icon, icon_text,
    balance, fit, load_fonts, text_width,
};
pub(crate) use drop::drop_back;
pub(crate) use look::Look;
#[allow(unused)]
pub(crate) use symbols::{Symbol, symbol, symbol_stroke};
#[allow(unused)]
pub(crate) use widgets::{Align, dot, field_ring, nudge, popover, popover_near, radio, ringed, shift, standby, switch, tick};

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
pub(crate) const SMALL_H: f32 = 28.0;
pub(crate) const SQUARE: f32 = 34.0;
pub(crate) const FIELD_H: f32 = 32.0;
pub(crate) const TEXT_HELP: f32 = 12.0;
pub(crate) const TEXT: f32 = 13.0;
pub(crate) const TEXT_TITLE: f32 = 15.0;
pub(crate) const TEXT_DROP: f32 = 17.0;
/// Inter's own line height (the boards' "normal"); iced's default is 1.3. For lines stacked one on another.
pub(crate) const LINE: f32 = 1.21;

pub(crate) const THEME_ICON_SIZE: f32 = 12.0;

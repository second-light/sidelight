use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use iced::widget::{Row, Text};
use iced::{Alignment::Center, Font, Length::Fixed, font};
use iced::{Color, Element};

use super::THEME_ICON_SIZE;

pub(crate) fn load_fonts() -> Vec<std::borrow::Cow<'static, [u8]>> {
    vec![
        include_bytes!("./InterVariable.ttf").as_slice().into(),
        include_bytes!("./plume_icons.ttf").as_slice().into(),
        include_bytes!("./Hack-Regular.ttf").as_slice().into(),
    ]
}

/// Inter (one variable file: the text engine draws each weight from it), and Hack for the UDID only.
pub(crate) const INTER: Font = Font::with_name("Inter Variable");
pub(crate) const INTER_MEDIUM: Font = Font { weight: font::Weight::Medium, ..INTER };
pub(crate) const INTER_SEMIBOLD: Font = Font { weight: font::Weight::Semibold, ..INTER };
pub(crate) const HACK: Font = Font::with_name("Hack");

/// How wide `text` is drawn at `size` in `font`, measured by the text engine that draws it.
pub(crate) fn text_width(text: &str, size: f32, font: Font) -> f32 {
    use iced::advanced::graphics::text::{cosmic_text as ct, font_system, to_attributes};
    let mut system = font_system().write().unwrap_or_else(|e| e.into_inner());
    let raw = system.raw();
    let mut buffer = ct::Buffer::new(raw, ct::Metrics::new(size, size * 1.3));
    buffer.set_size(raw, None, None);
    buffer.set_text(raw, text, &to_attributes(font), ct::Shaping::Advanced, None);
    buffer.layout_runs().map(|run| run.line_w).fold(0.0, f32::max)
}

/// `text` in the fewest lines that fit `width`, each as near the same length as can be (the boards' `text-wrap: balance`).
pub(crate) fn balance(text: &str, width: f32, size: f32, font: Font) -> String {
    type Key = (String, u32, u32, Font);
    static MADE: LazyLock<Mutex<HashMap<Key, String>>> = LazyLock::new(Default::default);
    let key = (text.to_string(), width.to_bits(), size.to_bits(), font);
    if let Some(found) = MADE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return found.clone();
    }
    let wrap = |w: f32| {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            match lines.last_mut() {
                Some(line) if text_width(&format!("{line} {word}"), size, font) <= w => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(word.to_string()),
            }
        }
        lines
    };
    let count = wrap(width).len();
    let (mut low, mut high) = (0.0, width);
    for _ in 0..12 {
        let mid = (low + high) / 2.0;
        if wrap(mid).len() <= count { high = mid } else { low = mid }
    }
    let made = wrap(high).join("\n");
    MADE.lock().unwrap_or_else(|e| e.into_inner()).insert(key, made.clone());
    made
}

/// `text` cut to fit `width`, ending in "…" when cut (iced draws no ellipsis of its own). Kept, as names are few.
pub(crate) fn fit(text: &str, width: f32, size: f32, font: Font) -> String {
    type Key = (String, u32, u32, Font);
    static FITTED: LazyLock<Mutex<HashMap<Key, String>>> = LazyLock::new(Default::default);
    let key = (text.to_string(), width.to_bits(), size.to_bits(), font);
    if let Some(found) = FITTED.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return found.clone();
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |n: usize| format!("{}…", chars[..n].iter().collect::<String>().trim_end());
    let fitted = if chars.is_empty() || text_width(text, size, font) <= width {
        text.to_string()
    } else {
        let (mut lo, mut hi) = (0, chars.len() - 1);
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if text_width(&cut(mid), size, font) <= width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        cut(lo)
    };
    FITTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, fitted.clone());
    fitted
}

pub(crate) const GEAR: &str = "\u{e800}";
pub(crate) const CHEVRON_BACK: &str = "\u{e801}";
pub(crate) const DOWNLOAD: &str = "\u{e802}";
pub(crate) const STAR: &str = "\u{e803}";
pub(crate) const WRENCH: &str = "\u{e804}";
pub(crate) const PLUS: &str = "\u{e805}";
pub(crate) const MINUS: &str = "\u{e806}";
pub(crate) const SHARE: &str = "\u{e807}";
pub(crate) const FILE: &str = "\u{f15b}";

pub(crate) fn icon_text<M: 'static>(
    icon: &'static str,
    label: std::borrow::Cow<'_, str>,
    color: Option<Color>,
) -> Element<'static, M> {
    let icon_font = Font {
        family: iced::font::Family::Name("plume_icons".into()),
        weight: iced::font::Weight::Normal,
        stretch: iced::font::Stretch::Normal,
        style: iced::font::Style::Normal,
    };

    let mut row = Row::new().spacing(10).align_y(Center);

    let mut icon_text_widget = Text::new(icon)
        .font(icon_font)
        .width(Fixed(THEME_ICON_SIZE));
    if let Some(c) = color {
        icon_text_widget = icon_text_widget.color(c);
    }
    row = row.push(icon_text_widget);
    let str = label.to_string();

    let mut label_widget = Text::new(str);
    if let Some(c) = color {
        label_widget = label_widget.color(c);
    }
    row = row.push(label_widget);

    row.into()
}

pub(crate) fn icon(icon: &'static str) -> Text<'static> {
    let icon_font = Font {
        family: font::Family::Name("plume_icons".into()),
        weight: font::Weight::Normal,
        stretch: font::Stretch::Normal,
        style: font::Style::Normal,
    };

    Text::new(icon)
        .font(icon_font)
        .align_x(Center)
        .width(Fixed(THEME_ICON_SIZE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_label_truncates() {
        iced::advanced::graphics::text::font_system()
            .write()
            .unwrap()
            .load_font(include_bytes!("./InterVariable.ttf").as_slice().into());
        let long = "iPhone 17 Pro Max of the Design Studio";
        let (size, font) = (13.0, INTER_SEMIBOLD);
        assert!(text_width("iPhone 17", size, font) > 40.0);
        assert_eq!(fit("iPhone 17", 120.0, size, font), "iPhone 17");
        let cut = fit(long, 120.0, size, font);
        assert!(cut.ends_with('…') && cut.chars().count() < long.chars().count(), "{cut}");
        assert!(text_width(&cut, size, font) <= 120.0);
        let wider = fit(long, 160.0, size, font);
        assert!(wider.chars().count() > cut.chars().count(), "{wider}");
        assert_eq!(fit("", 10.0, size, font), "");
    }
}

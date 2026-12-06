//! Settings' "Refresh from anywhere" section (docs/refresh-from-anywhere.md).

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use iced::widget::{Space, button, checkbox, column, container, image, row, rule, text, text_input, toggler};
use iced::{Alignment, Element, Fill, Task, Theme};
use plume_store::{AccountStore, RefreshDevice};
use rust_i18n::t;

use super::settings::Message;
use crate::appearance;
use crate::remote::tailnet::{BackendState, Peer, TailnetStatus};
use crate::remote::{PhoneState, Snapshot};

/// The QR code in the theme's colours: its background on its text colour.
const QR_DARK: [u8; 4] = [0x28, 0x20, 0x21, 0xff];
const QR_LIGHT: [u8; 4] = [0xf2, 0xd5, 0xcf, 0xff];
/// Pixels a module; shown at half that, so it stays sharp on Retina screens.
const QR_SCALE: u32 = 8;

/// The section's state between polls.
#[derive(Debug, Default)]
pub struct RemoteSection {
    snapshot: Option<Snapshot>,
    /// The QR picture of the link waiting now, its side in pixels.
    qr: Option<(String, image::Handle, u32)>,
    pub polling: bool,
    pub checking: bool,
    pub signing_out: bool,
    /// Names being typed, by phone.
    drafts: HashMap<String, String>,
    /// What the Tailscale side last showed, as the log says it.
    shown: String,
}

impl RemoteSection {
    pub fn status(&self) -> Option<&Result<TailnetStatus, String>> {
        self.snapshot.as_ref().map(|s| &s.status)
    }

    /// The login link waiting now.
    pub fn login_link(&self) -> Option<String> {
        self.qr.as_ref().map(|(url, ..)| url.clone())
    }

    pub fn set_snapshot(&mut self, snapshot: Snapshot) {
        let url = snapshot.status.as_ref().ok().and_then(|s| s.auth_url.clone());
        if url.as_ref() != self.qr.as_ref().map(|(u, ..)| u) {
            self.qr = url.and_then(|u| {
                qr_pixels(&u, QR_SCALE, QR_DARK, QR_LIGHT)
                    .map(|(side, px)| (u, image::Handle::from_rgba(side, side, px), side))
            });
        }
        let now_shown = shown(&snapshot.status);
        if now_shown != self.shown {
            log::info!("Refresh from anywhere: Tailscale shows {now_shown}");
            self.shown = now_shown;
        }
        self.snapshot = Some(snapshot);
        self.polling = false;
    }

    /// "Check now"'s answers, kept until the next poll brings the same from the hub.
    pub fn checked(&mut self, states: Vec<(String, PhoneState)>) {
        if let Some(s) = self.snapshot.as_mut() {
            s.phones.extend(states);
        }
        self.checking = false;
    }

    pub fn edit_name(&mut self, udid: String, typed: String) {
        self.drafts.insert(udid, typed);
    }

    pub fn name_saved(&mut self, udid: &str) {
        self.drafts.remove(udid);
    }

    /// Laid out like the install page: the switch across the top, then two columns, Tailscale on
    /// the left and the devices on the right, each under a small heading.
    pub fn view<'a>(&'a self, store: &'a AccountStore) -> Element<'a, Message> {
        let on = store.remote_refresh();
        let head = column![
            row![text(t!("remote_title")).width(Fill), toggler(on).on_toggle(Message::ToggleRemote)]
                .align_y(Alignment::Center),
            dim(t!("remote_help")),
        ]
        .spacing(LINE * 2.0);
        let mut section = column![rule::horizontal(1), head].spacing(GROUP);
        if !on {
            return section.into();
        }

        let now = Utc::now();
        let status = self.status();
        let ok = status.and_then(|s| s.as_ref().ok());
        let line = tailscale_line(status);
        let tailscale = column![heading(t!("remote_tailscale")), self.view_tailscale(&line, ok, now)]
            .spacing(HEADING)
            .width(Fill);
        let devices = column![heading(t!("remote_devices")), self.view_devices(store, &line, ok, now)]
            .spacing(HEADING)
            .width(Fill);
        section = section.push(row![tailscale, devices].spacing(GROUP + appearance::THEME_PADDING));

        if cfg!(target_os = "macos") {
            section = section.push(
                checkbox(store.remind_on_phone())
                    .label(t!("remote_remind"))
                    .on_toggle(Message::ToggleRemindOnPhone),
            );
        }
        section.padding(iced::Padding { bottom: appearance::THEME_PADDING, ..Default::default() }).into()
    }

    fn view_tailscale(&self, line: &TailscaleLine, status: Option<&TailnetStatus>, now: DateTime<Utc>) -> Element<'_, Message> {
        match line {
            TailscaleLine::Qr(_) => {
                let mut words = column![].spacing(LINE * 2.0);
                if let Some((_, handle, side)) = &self.qr {
                    let shown = *side as f32 / 2.0;
                    words = words.push(
                        image(handle.clone()).width(shown).height(shown).filter_method(image::FilterMethod::Nearest),
                    );
                }
                words = words.push(column![text(t!("remote_scan")), dim(t!("remote_scan_help"))].spacing(LINE));
                column![
                    words,
                    row![
                        small_button(t!("remote_open_link"), Some(Message::OpenLoginLink)),
                        small_button(t!("remote_copy_link"), Some(Message::CopyLoginLink)),
                    ]
                    .spacing(appearance::THEME_PADDING),
                ]
                .spacing(BUTTONS)
                .into()
            }
            TailscaleLine::SignedIn(name) => {
                let runs_out = status.and_then(|s| expiring(s.key_expiry, now));
                let mut lines = column![status_line(Tone::Good, text(t!("remote_signed_in"))), indented(dim(name.clone()))]
                    .spacing(LINE);
                let mut buttons = row![].spacing(appearance::THEME_PADDING);
                if let Some(at) = runs_out {
                    lines = lines.push(indented(warn(computer_key_line(at))));
                    buttons = buttons.push(small_button(t!("remote_sign_in_again"), Some(Message::SignInAgain)));
                }
                buttons = buttons
                    .push(small_button(t!("remote_sign_out"), (!self.signing_out).then_some(Message::SignOutTailscale)));
                column![lines, buttons].spacing(BUTTONS).into()
            }
            TailscaleLine::NotSignedIn => column![
                status_line(Tone::Action, text(t!("remote_not_signed_in"))),
                small_button(t!("remote_sign_in"), Some(Message::SignInAgain)),
            ]
            .spacing(BUTTONS)
            .into(),
            TailscaleLine::Starting => status_line(Tone::Quiet, dim(t!("remote_starting"))),
            TailscaleLine::Broken(why) => {
                column![status_line(Tone::Action, text(t!("remote_broken"))), indented(dim(why.clone()))]
                    .spacing(LINE)
                    .into()
            }
        }
    }

    /// Each iPhone and iPad with Auto Refresh apps: a dot and its name, its state under it, then
    /// "Check now".
    fn view_devices<'a>(
        &'a self,
        store: &'a AccountStore,
        line: &TailscaleLine,
        status: Option<&TailnetStatus>,
        now: DateTime<Utc>,
    ) -> Element<'a, Message> {
        let Some(snapshot) = &self.snapshot else {
            return status_line(Tone::Quiet, dim(t!("remote_starting")));
        };
        let rows = phone_rows(store.refreshes(), &snapshot.phones, |u| snapshot.paired.contains(u), status, now);
        if rows.is_empty() {
            return dim(t!("remote_no_phones")).into();
        }
        let mut list = column![].spacing(DEVICE);
        for r in rows {
            let mut block = column![
                status_line(r.tone, text(r.name.clone())),
                indented(match r.tone {
                    Tone::Action => warn(r.line.clone()),
                    _ => dim(r.line.clone()),
                }),
            ]
            .spacing(LINE);
            if let Some(key) = r.key_line {
                block = block.push(indented(warn(key)));
            }
            if r.name_box {
                block = block.push(indented(self.view_name_box(&r.udid, store, status)));
            }
            list = list.push(block);
        }
        let signed_in = matches!(line, TailscaleLine::SignedIn(_));
        let check = if self.checking { t!("remote_checking") } else { t!("remote_check_now") };
        column![list, small_button(check, (signed_in && !self.checking).then_some(Message::CheckNow))]
            .spacing(GROUP)
            .into()
    }

    /// The name box under a device Sidelight can't find, with the account's iPhones and iPads to pick.
    fn view_name_box<'a>(
        &'a self,
        udid: &str,
        store: &AccountStore,
        status: Option<&TailnetStatus>,
    ) -> Element<'a, Message> {
        let stored = store.get_refresh_device(udid).and_then(|d| d.remote.typed_name.clone());
        let draft = self.drafts.get(udid).cloned().or(stored).unwrap_or_default();
        let id = udid.to_string();
        let input = text_input(&t!("remote_name_placeholder"), &draft)
            .on_input(move |typed| Message::EditName(id.clone(), typed))
            .on_submit(Message::TypedName(udid.to_string(), draft.clone()))
            .size(appearance::THEME_FONT_SIZE - 1.0)
            .padding(6);
        let mut boxes = column![
            row![input, small_button(t!("remote_name_save"), Some(Message::TypedName(udid.to_string(), draft)))]
                .spacing(appearance::THEME_PADDING)
                .align_y(Alignment::Center),
        ]
        .spacing(LINE * 2.0);
        let offered = status.map(|s| offered_names(s, store.refreshes(), udid)).unwrap_or_default();
        if !offered.is_empty() {
            let mut picks = row![].spacing(appearance::THEME_PADDING);
            for name in offered {
                picks = picks.push(small_button(name.clone(), Some(Message::TypedName(udid.to_string(), name))));
            }
            boxes = boxes.push(dim(t!("remote_name_pick"))).push(picks.wrap());
        }
        column![boxes].padding(iced::Padding { top: LINE, ..Default::default() }).into()
    }
}

/// The section's spacing: between lines of one thing, under a heading, between devices, above a
/// row of buttons, and between groups.
pub(super) const LINE: f32 = 4.0;
const HEADING: f32 = 12.0;
const DEVICE: f32 = 16.0;
pub(super) const BUTTONS: f32 = 12.0;
const GROUP: f32 = 18.0;
/// The status dot, and the room after it: lines under a dotted one start where its words do.
const DOT: f32 = 7.0;
const DOT_GAP: f32 = 9.0;

/// How a device or Tailscale stands, shown by the dot's colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    /// Working.
    Good,
    /// Needs the user (plug in, Trust, a name, a sign-in).
    Action,
    /// Nothing to do now (away, or not reached yet).
    Quiet,
}

/// A device's tone from its state.
pub fn tone(state: Option<&PhoneState>) -> Tone {
    match state {
        Some(PhoneState::Ready(_)) => Tone::Good,
        Some(PhoneState::NeedsCable | PhoneState::NeedsTrust | PhoneState::NoTailscale) => Tone::Action,
        Some(PhoneState::NotReachable) | None => Tone::Quiet,
    }
}

/// The line under this computer's name when its Tailscale sign-in runs out soon.
pub fn computer_key_line(at: DateTime<Utc>) -> String {
    t!("remote_key_computer_short", day = date(at)).to_string()
}

/// A column's heading, as the install page and "Language:" have them.
fn heading<'a>(words: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(words)
}

/// A dot coloured by `tone`, then the words (Settings and the main page's device-service line).
pub(super) fn status_line<'a, M: 'a>(tone: Tone, words: iced::widget::Text<'a>) -> Element<'a, M> {
    let dot = container(Space::new().width(DOT).height(DOT)).style(move |theme: &Theme| {
        let p = theme.palette();
        let color = match tone {
            Tone::Good => p.primary,
            Tone::Action => p.danger,
            Tone::Quiet => p.text.scale_alpha(0.3),
        };
        container::Style {
            background: Some(color.into()),
            border: iced::Border { radius: (DOT / 2.0).into(), ..Default::default() },
            ..Default::default()
        }
    });
    row![dot, words].spacing(DOT_GAP).align_y(Alignment::Center).into()
}

/// Lines under a dotted one start where its words do.
pub(super) fn indented<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(content).padding(iced::Padding { left: DOT + DOT_GAP, ..Default::default() }).into()
}

pub(super) fn dim<'a>(words: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(words)
        .size(appearance::THEME_FONT_SIZE - 1.0)
        .style(|theme: &Theme| text::Style { color: Some(theme.palette().text.scale_alpha(0.6)) })
}

fn warn<'a>(words: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(words)
        .size(appearance::THEME_FONT_SIZE - 1.0)
        .style(|theme: &Theme| text::Style { color: Some(theme.palette().warning) })
}

pub(super) fn small_button<'a, M: Clone + 'a>(
    words: impl text::IntoFragment<'a>,
    press: Option<M>,
) -> iced::widget::Button<'a, M> {
    button(text(words).size(appearance::THEME_FONT_SIZE))
        .on_press_maybe(press)
        .padding([5, 12])
        .style(appearance::s_button)
}

/// Runs `work` on a thread of its own with a Tokio runtime (the helper's client and the tunnel
/// need one), then gives its result to the screen.
pub fn on_thread<T, F>(
    work: impl FnOnce() -> F + Send + 'static,
    done: impl Fn(T) -> super::Message + Send + 'static,
) -> Task<super::Message>
where
    F: std::future::Future<Output = T> + 'static,
    T: Send + 'static,
{
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => {
                let _ = tx.send(rt.block_on(work()));
            }
            Err(e) => log::error!("Refresh from anywhere: {e}"),
        }
    });
    Task::future(async move { rx.await.ok() }).and_then(move |out| Task::done(done(out)))
}

/// The helper's state for the log, never the sign-in link itself.
pub fn shown(status: &Result<TailnetStatus, String>) -> String {
    match status {
        Err(why) => format!("not working ({why})"),
        Ok(s) if s.auth_url.is_some() => format!("{:?}, with a sign-in link", s.state),
        Ok(s) => format!("{:?}", s.state),
    }
}

/// The Tailscale line of the section.
#[derive(Debug, Clone, PartialEq)]
pub enum TailscaleLine {
    /// Waiting for the helper's first answer, or Tailscale starting.
    Starting,
    /// A sign-in waits: the QR code of this link.
    Qr(String),
    /// "signed in (<this computer's name>)".
    SignedIn(String),
    /// Signed out with no link yet: a "Sign in" button.
    NotSignedIn,
    /// The helper isn't answering.
    Broken(String),
}

pub fn tailscale_line(status: Option<&Result<TailnetStatus, String>>) -> TailscaleLine {
    match status {
        None => TailscaleLine::Starting,
        Some(Err(why)) => TailscaleLine::Broken(why.clone()),
        Some(Ok(s)) => match (&s.auth_url, &s.state) {
            (Some(url), _) => TailscaleLine::Qr(url.clone()),
            (None, BackendState::Running) => TailscaleLine::SignedIn(s.self_name.clone()),
            (None, BackendState::NeedsLogin) => TailscaleLine::NotSignedIn,
            _ => TailscaleLine::Starting,
        },
    }
}

/// A key that runs out within this many days gets a line in Settings and a notice.
pub const KEY_WARNING_DAYS: i64 = 14;

/// How often Settings asks the helper: every 30 s while signed in and running, else every 2 s.
pub fn poll_every(status: Option<&Result<TailnetStatus, String>>) -> Duration {
    match status {
        Some(Ok(s)) if s.state == BackendState::Running && s.auth_url.is_none() => Duration::from_secs(30),
        _ => Duration::from_secs(2),
    }
}

/// The key's end, if it falls within `KEY_WARNING_DAYS` of now.
pub fn expiring(expiry: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    expiry.filter(|at| *at - now <= chrono::Duration::days(KEY_WARNING_DAYS))
}

/// A day in the language Sidelight shows: "Tuesday 8 December" (notices and reminders).
pub fn day(at: DateTime<Utc>) -> String {
    in_words(at, true, &rust_i18n::locale())
}

/// A date in Settings' narrow columns: "8 December" (always within two weeks).
pub fn date(at: DateTime<Utc>) -> String {
    in_words(at, false, &rust_i18n::locale())
}

/// A date in words in `lang`: the order its locale file gives (`date_long` with the weekday,
/// `date_short` without) and its own month and day names.
pub fn in_words(at: DateTime<Utc>, long: bool, lang: &str) -> String {
    let order = if long { t!("date_long", locale = lang) } else { t!("date_short", locale = lang) };
    at.with_timezone(&Local).format_localized(&order, names_for(lang)).to_string()
}

/// The date library's month and day names for one of Sidelight's languages (English otherwise).
fn names_for(lang: &str) -> chrono::Locale {
    use chrono::Locale::*;
    let lang = lang.to_ascii_lowercase().replace('-', "_");
    let starts = |p: &str| lang == p || lang.starts_with(&format!("{p}_"));
    if lang == "zh_tw" || lang.starts_with("zh_hant") || lang == "zh_hk" {
        return zh_TW;
    }
    [
        ("de", de_DE), ("es", es_ES), ("fr", fr_FR), ("it", it_IT), ("ja", ja_JP), ("zh", zh_CN),
        ("ru", ru_RU), ("ua", uk_UA), ("uk", uk_UA), ("pl", pl_PL), ("tr", tr_TR), ("fi", fi_FI),
        ("vi", vi_VN), ("ar", ar_SA),
    ]
    .into_iter()
    .find(|(p, _)| starts(p))
    .map_or(en_GB, |(_, l)| l)
}

/// What's typed in a phone's name box, as it's stored: trimmed, or nothing.
pub fn typed_value(text: &str) -> Option<String> {
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

/// The account's iPhones and iPads, by Tailscale name, offered under the name box.
pub fn ios_peers(status: &TailnetStatus) -> Vec<String> {
    let mut names: Vec<String> =
        status.peers.iter().filter(|p| p.os == "iOS").map(|p| p.name.clone()).collect();
    names.sort();
    names
}

/// The names offered under a phone's name box: the account's iPhones and iPads, less those already
/// found to be another phone in the list.
pub fn offered_names(status: &TailnetStatus, devices: &HashMap<String, RefreshDevice>, udid: &str) -> Vec<String> {
    let taken: Vec<&str> = devices
        .values()
        .filter(|d| d.udid != udid)
        .filter_map(|d| peer_for(d, status))
        .map(|p| p.name.as_str())
        .collect();
    ios_peers(status).into_iter().filter(|n| !taken.contains(&n.as_str())).collect()
}

/// The account's device that is this phone: where it was last reached, or the name it was found by.
pub fn peer_for<'a>(device: &RefreshDevice, status: &'a TailnetStatus) -> Option<&'a Peer> {
    let link = &device.remote;
    let named = |p: &&Peer| {
        [&link.name, &link.typed_name]
            .into_iter()
            .flatten()
            .any(|n| p.name.eq_ignore_ascii_case(n.trim()))
    };
    status
        .peers
        .iter()
        .find(|p| link.address.is_some_and(|ip| p.ips.contains(&ip)))
        .or_else(|| status.peers.iter().find(named))
}

/// One phone's line in Settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PhoneRow {
    pub udid: String,
    pub name: String,
    pub line: String,
    /// The name box: only for a phone Sidelight can't find among the account's devices.
    pub name_box: bool,
    /// "Open Tailscale on it by …" when the phone's Tailscale key runs out soon.
    pub key_line: Option<String>,
    pub tone: Tone,
}

/// Every iPhone and iPad in the Auto Refresh list, by name: the state the last check left, else
/// what's known without one (no pairing yet → plug it in once; reached before → when).
pub fn phone_rows(
    devices: &HashMap<String, RefreshDevice>,
    states: &HashMap<String, PhoneState>,
    has_pairing: impl Fn(&str) -> bool,
    status: Option<&TailnetStatus>,
    now: DateTime<Utc>,
) -> Vec<PhoneRow> {
    let mut phones: Vec<&RefreshDevice> = devices.values().filter(|d| !d.is_mac).collect();
    phones.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.udid.cmp(&b.udid)));
    phones
        .into_iter()
        .map(|d| {
            let state = states.get(&d.udid).cloned().or_else(|| {
                if !has_pairing(&d.udid) {
                    Some(PhoneState::NeedsCable)
                } else {
                    d.remote.last_reached.map(PhoneState::Ready)
                }
            });
            let key_line = status
                .and_then(|s| peer_for(d, s))
                .and_then(|p| expiring(p.key_expiry, now))
                .map(|at| t!("remote_key_phone_short", day = date(at)).to_string());
            PhoneRow {
                udid: d.udid.clone(),
                name: d.name.clone(),
                line: match &state {
                    Some(state) => state.line(now),
                    None => t!("remote_phone_not_checked").to_string(),
                },
                name_box: state == Some(PhoneState::NoTailscale),
                key_line,
                tone: tone(state.as_ref()),
            }
        })
        .collect()
}

/// What runs out soon, as (what it is, the words for Settings and the notice): this computer's
/// Tailscale sign-in ("this computer"), then each phone's (its UDID).
pub fn key_warnings(
    status: &TailnetStatus,
    devices: &HashMap<String, RefreshDevice>,
    now: DateTime<Utc>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(at) = expiring(status.key_expiry, now) {
        out.push(("this computer".to_string(), t!("remote_key_computer", day = day(at)).to_string()));
    }
    let mut phones: Vec<&RefreshDevice> = devices.values().filter(|d| !d.is_mac).collect();
    phones.sort_by(|a, b| a.name.cmp(&b.name));
    for d in phones {
        if let Some(at) = peer_for(d, status).and_then(|p| expiring(p.key_expiry, now)) {
            out.push((d.udid.clone(), t!("remote_key_phone", phone = d.name, day = day(at)).to_string()));
        }
    }
    out
}

/// The QR code's picture: RGBA pixels, `scale` pixels a module, 4 modules of margin, square.
pub fn qr_pixels(data: &str, scale: u32, dark: [u8; 4], light: [u8; 4]) -> Option<(u32, Vec<u8>)> {
    const MARGIN: u32 = 4;
    let code = qrcode::QrCode::new(data.as_bytes()).ok()?;
    let modules = code.width() as u32;
    let colors = code.to_colors();
    let side = (modules + 2 * MARGIN) * scale;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let (mx, my) = ((x / scale).wrapping_sub(MARGIN), (y / scale).wrapping_sub(MARGIN));
            let is_dark = mx < modules
                && my < modules
                && colors[(my * modules + mx) as usize] == qrcode::Color::Dark;
            pixels.extend_from_slice(if is_dark { &dark } else { &light });
        }
    }
    Some((side, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration as Days, TimeZone};
    use plume_store::RemoteLink;
    use std::net::IpAddr;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 5, 12, 0, 0).unwrap()
    }

    fn peer(name: &str, os: &str, ip: &str, expiry: Option<DateTime<Utc>>) -> Peer {
        Peer {
            name: name.into(),
            os: os.into(),
            ips: vec![ip.parse().unwrap()],
            online: true,
            key_expiry: expiry,
            direct: false,
        }
    }

    #[test]
    fn what_the_log_says_tailscale_shows() {
        let url = "https://login.tailscale.com/a/abc123";
        let waiting = Ok(status(BackendState::NeedsLogin, Some(url), vec![]));
        assert_eq!(shown(&waiting), "NeedsLogin, with a sign-in link");
        assert_eq!(shown(&Ok(status(BackendState::Running, None, vec![]))), "Running");
        assert_eq!(shown(&Err("no answer".into())), "not working (no answer)");
        assert!(!shown(&waiting).contains("login.tailscale.com"));
    }

    fn status(state: BackendState, auth_url: Option<&str>, peers: Vec<Peer>) -> TailnetStatus {
        TailnetStatus {
            state,
            auth_url: auth_url.map(str::to_string),
            self_name: "sidelight-macbook".into(),
            key_expiry: None,
            peers,
        }
    }

    fn device(udid: &str, name: &str, is_mac: bool, remote: RemoteLink) -> RefreshDevice {
        RefreshDevice {
            udid: udid.into(),
            name: name.into(),
            account: "a".into(),
            apps: vec![],
            is_mac,
            remote,
        }
    }

    #[test]
    fn asks_often_only_while_a_sign_in_waits() {
        let signed_in = Ok(status(BackendState::Running, None, vec![]));
        let waiting = Ok(status(BackendState::NeedsLogin, Some("https://login.example/a/1"), vec![]));
        let again = Ok(status(BackendState::Running, Some("https://login.example/a/2"), vec![]));
        let broken: Result<TailnetStatus, String> = Err("no helper".into());
        assert_eq!(poll_every(Some(&signed_in)), Duration::from_secs(30));
        assert_eq!(poll_every(Some(&waiting)), Duration::from_secs(2));
        assert_eq!(poll_every(Some(&again)), Duration::from_secs(2));
        assert_eq!(poll_every(Some(&broken)), Duration::from_secs(2));
        assert_eq!(poll_every(None), Duration::from_secs(2));
    }

    #[test]
    fn the_tailscale_line() {
        let url = "https://login.example/a/1";
        let line = |s: Result<TailnetStatus, String>| tailscale_line(Some(&s));
        assert_eq!(tailscale_line(None), TailscaleLine::Starting);
        assert_eq!(line(Ok(status(BackendState::NeedsLogin, Some(url), vec![]))), TailscaleLine::Qr(url.into()));
        // Signing in again while still signed in: the QR too.
        assert_eq!(line(Ok(status(BackendState::Running, Some(url), vec![]))), TailscaleLine::Qr(url.into()));
        assert_eq!(
            line(Ok(status(BackendState::Running, None, vec![]))),
            TailscaleLine::SignedIn("sidelight-macbook".into())
        );
        assert_eq!(line(Ok(status(BackendState::NeedsLogin, None, vec![]))), TailscaleLine::NotSignedIn);
        assert_eq!(line(Ok(status(BackendState::Starting, None, vec![]))), TailscaleLine::Starting);
        assert_eq!(line(Ok(status(BackendState::Stopped, None, vec![]))), TailscaleLine::Starting);
        assert_eq!(line(Err("no answer".into())), TailscaleLine::Broken("no answer".into()));
    }

    #[test]
    fn keys_running_out_within_14_days() {
        assert_eq!(expiring(None, now()), None);
        let soon = now() + Days::days(14);
        assert_eq!(expiring(Some(soon), now()), Some(soon));
        assert_eq!(expiring(Some(now() + Days::days(15)), now()), None);
        let gone = now() - Days::days(1);
        assert_eq!(expiring(Some(gone), now()), Some(gone));
    }

    #[test]
    fn typed_names() {
        assert_eq!(typed_value("  ipad148-1 "), Some("ipad148-1".into()));
        assert_eq!(typed_value("   "), None);
        assert_eq!(typed_value(""), None);
    }

    #[test]
    fn only_ios_devices_are_offered() {
        let s = status(
            BackendState::Running,
            None,
            vec![
                peer("iphone183", "iOS", "100.64.0.2", None),
                peer("desktop-pc", "windows", "100.64.0.3", None),
                peer("ipad148", "iOS", "100.64.0.4", None),
            ],
        );
        assert_eq!(ios_peers(&s), vec!["ipad148".to_string(), "iphone183".to_string()]);
    }

    #[test]
    fn names_offered_leave_out_other_phones() {
        let s = status(
            BackendState::Running,
            None,
            vec![
                peer("ipad148", "iOS", "100.64.0.4", None),
                peer("iphone171", "iOS", "100.64.0.5", None),
                peer("iphone183", "iOS", "100.64.0.2", None),
                peer("desktop-pc", "windows", "100.64.0.3", None),
            ],
        );
        let mut devices = HashMap::new();
        let at = |ip: &str| RemoteLink { address: Some(ip.parse().unwrap()), ..Default::default() };
        devices.insert("ipad".to_string(), device("ipad", "My iPad", false, at("100.64.0.4")));
        let typed = RemoteLink { typed_name: Some("iphone171".into()), ..Default::default() };
        devices.insert("iphone".to_string(), device("iphone", "My iPhone", false, typed));
        // The iPad's own device isn't offered for the iPhone; the iPhone's typed one still is.
        assert_eq!(offered_names(&s, &devices, "iphone"), ["iphone171", "iphone183"]);
        assert_eq!(offered_names(&s, &devices, "ipad"), ["ipad148", "iphone183"]);
    }

    #[test]
    fn the_phone_is_found_by_address_or_name() {
        let s = status(
            BackendState::Running,
            None,
            vec![peer("ipad148", "iOS", "100.64.0.4", None), peer("iphone183", "iOS", "100.64.0.2", None)],
        );
        let by_address = device(
            "1",
            "iPad",
            false,
            RemoteLink { address: Some("100.64.0.4".parse::<IpAddr>().unwrap()), ..Default::default() },
        );
        assert_eq!(peer_for(&by_address, &s).map(|p| p.name.as_str()), Some("ipad148"));
        let by_name = device("2", "iPhone", false, RemoteLink { name: Some("iphone183".into()), ..Default::default() });
        assert_eq!(peer_for(&by_name, &s).map(|p| p.name.as_str()), Some("iphone183"));
        let typed = device("3", "iPhone", false, RemoteLink { typed_name: Some("IPHONE183".into()), ..Default::default() });
        assert_eq!(peer_for(&typed, &s).map(|p| p.name.as_str()), Some("iphone183"));
        let unknown = device("4", "Other", false, RemoteLink::default());
        assert!(peer_for(&unknown, &s).is_none());
    }

    #[test]
    fn phone_lines_in_settings() {
        let mut devices = HashMap::new();
        devices.insert("mac".into(), device("mac", "My Mac", true, RemoteLink::default()));
        devices.insert("ipad".into(), device("ipad", "My iPad Air", false, RemoteLink::default()));
        devices.insert(
            "iphone".into(),
            device(
                "iphone",
                "My iPhone",
                false,
                RemoteLink {
                    address: Some("100.64.0.2".parse().unwrap()),
                    last_reached: Some(now() - Days::hours(2)),
                    ..Default::default()
                },
            ),
        );
        devices.insert("new".into(), device("new", "A new iPad", false, RemoteLink::default()));
        let mut states = HashMap::new();
        states.insert("ipad".to_string(), PhoneState::NoTailscale);
        let s = status(
            BackendState::Running,
            None,
            vec![peer("iphone183", "iOS", "100.64.0.2", Some(now() + Days::days(3)))],
        );
        let paired = |udid: &str| udid != "new";
        let rows = phone_rows(&devices, &states, paired, Some(&s), now());

        // The Mac isn't listed; phones are in name order.
        let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["A new iPad", "My iPad Air", "My iPhone"]);
        // Never paired: plug it in once.
        assert_eq!(rows[0].line, "Plug it in once to set it up");
        assert_eq!(rows[0].tone, Tone::Action);
        assert!(!rows[0].name_box);
        // The last check's state, with the name box for a phone not found.
        assert_eq!(rows[1].line, "Not found on your Tailscale");
        assert_eq!(rows[1].tone, Tone::Action);
        assert!(rows[1].name_box);
        // Reached before: when, and its key running out in 3 days (the phone is named above it).
        assert_eq!(rows[2].line, "Ready · reached 2 hours ago");
        assert_eq!(rows[2].tone, Tone::Good);
        assert!(!rows[2].name_box);
        assert_eq!(rows[2].key_line.as_deref(), Some("Open Tailscale on it by 8 December"));
    }

    #[test]
    fn a_paired_phone_not_yet_reached() {
        let mut devices = HashMap::new();
        devices.insert("ipad".into(), device("ipad", "My iPad Air", false, RemoteLink::default()));
        let rows = phone_rows(&devices, &HashMap::new(), |_| true, None, now());
        assert_eq!(rows[0].line, "Not reached yet");
        assert_eq!(rows[0].tone, Tone::Quiet);
        assert_eq!(rows[0].key_line, None);
    }

    #[test]
    fn tones() {
        assert_eq!(tone(Some(&PhoneState::Ready(now()))), Tone::Good);
        assert_eq!(tone(Some(&PhoneState::NeedsCable)), Tone::Action);
        assert_eq!(tone(Some(&PhoneState::NeedsTrust)), Tone::Action);
        assert_eq!(tone(Some(&PhoneState::NoTailscale)), Tone::Action);
        assert_eq!(tone(Some(&PhoneState::NotReachable)), Tone::Quiet);
        assert_eq!(tone(None), Tone::Quiet);
    }

    #[test]
    fn dates_in_each_language() {
        let at = Utc.with_ymd_and_hms(2026, 12, 15, 12, 0, 0).unwrap();
        assert_eq!(in_words(at, true, "en"), "Tuesday 15 December");
        assert_eq!(in_words(at, false, "en-GB"), "15 December");
        assert_eq!(in_words(at, true, "de"), "Dienstag, 15. Dezember");
        assert_eq!(in_words(at, false, "de"), "15. Dezember");
        assert_eq!(in_words(at, false, "fr"), "15 décembre");
        assert_eq!(in_words(at, false, "es"), "15 de diciembre");
        assert_eq!(in_words(at, false, "ja"), "12月15日");
        assert_eq!(in_words(at, false, "zh_tw"), "12月15日");
        assert_eq!(in_words(at, false, "ru"), "15 декабря");
        assert_eq!(in_words(at, false, "ua"), "15 грудня");
        assert_eq!(in_words(at, false, "fi"), "15.12.");
        // A language with no locale file of its own: English.
        assert_eq!(in_words(at, false, "xx"), "15 December");
    }

    #[test]
    fn the_computers_key_line() {
        assert_eq!(computer_key_line(now() + Days::days(10)), "Sign-in ends 15 December");
    }

    #[test]
    fn keys_running_out() {
        let mut devices = HashMap::new();
        devices.insert(
            "iphone".into(),
            device("iphone", "My iPhone", false, RemoteLink { name: Some("iphone183".into()), ..Default::default() }),
        );
        devices.insert(
            "ipad".into(),
            device("ipad", "My iPad", false, RemoteLink { name: Some("ipad148".into()), ..Default::default() }),
        );
        let mut s = status(
            BackendState::Running,
            None,
            vec![
                peer("iphone183", "iOS", "100.64.0.2", Some(now() + Days::days(3))),
                peer("ipad148", "iOS", "100.64.0.4", Some(now() + Days::days(90))),
            ],
        );
        s.key_expiry = Some(now() + Days::days(10));
        assert_eq!(
            key_warnings(&s, &devices, now()),
            vec![
                (
                    "this computer".to_string(),
                    "Sign in to Tailscale again: this computer's sign-in runs out on Tuesday 15 December".to_string()
                ),
                (
                    "iphone".to_string(),
                    "Open the Tailscale app on My iPhone to keep it signed in (it runs out on Tuesday 8 December)"
                        .to_string()
                ),
            ]
        );
        s.key_expiry = None;
        assert_eq!(key_warnings(&s, &devices, now()).len(), 1);
    }

    #[test]
    fn qr_picture() {
        let dark = [0, 0, 0, 255];
        let light = [255, 255, 255, 255];
        let (side, pixels) = qr_pixels("https://login.tailscale.com/a/0123456789abcdef", 4, dark, light).unwrap();
        // Version 4 (33 modules) for a 46-character link at level M, with 4 modules of margin each side.
        assert_eq!(side, (33 + 8) * 4);
        assert_eq!(pixels.len(), (side * side * 4) as usize);
        let at = |x: u32, y: u32| {
            let i = ((y * side + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };
        assert_eq!(at(0, 0), light); // margin
        assert_eq!(at(4 * 4, 4 * 4), dark); // the finder pattern's corner
        assert_eq!(at(4 * 4 + 4, 4 * 4 + 4), light); // its light ring
        assert_eq!(at(side - 1, side - 1), light);
    }
}

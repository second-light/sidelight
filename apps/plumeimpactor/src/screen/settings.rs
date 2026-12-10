//! Settings (boards 14 to 17): the Apple IDs, General, Refresh from anywhere, This device, Pairing files and
//! Troubleshooting, in one page that scrolls.
use std::collections::HashMap;

use iced::Alignment::Center;
use iced::Length::{Fill, Shrink};
use iced::widget::{Column, button, column, container, row, scrollable, text};
use iced::{Color, Element, Task, padding};
use plume_store::AccountStore;
use plume_utils::Device;
use rust_i18n::t;

use super::parts::{
    group, headed, in_group, line, menu, menu_item, menu_row, page_list, select, setting, small,
    words,
};
use super::remote::RemoteSection;
use super::utilties::{self, UtilitiesScreen};
use crate::appearance::{
    self, Align, HACK, Look, MENU_GAP_NEAR, Symbol, popover, radio, ringed, style, switch, symbol,
};
use crate::remote::{PhoneState, Snapshot};

/// The Settings page's scroll area (the preview scrolls it to the end).
pub const SCROLL: &str = "settings";
const ACCOUNT_MENU_W: f32 = 190.0;
const LANGUAGE_W: f32 = 150.0;
/// The language menu scrolls past this many rows.
const LANGUAGE_ROWS: f32 = 8.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Team {
    pub name: String,
    pub id: String,
}

impl std::fmt::Display for Team {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.name, self.id)
    }
}

/// The menu open on the page: an Apple ID's (by its place in the list), the team picker's or the language's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Account(usize),
    Team,
    Language,
}

#[derive(Debug, Clone)]
pub enum Message {
    ShowLogin,
    SelectAccount(usize),
    RemoveAccount(usize),
    ExportP12(usize),
    Menu(Option<Menu>),
    SelectTeam(String, String),
    FetchTeams(String),
    TeamsLoaded(String, Vec<Team>),
    TeamsFailed(String),
    ToggleAutoStart(bool),
    SelectLocale(Option<String>),
    ResetAnisetteData,
    Device(utilties::Message),
    CopyUdid,
    // Refresh from anywhere (screen/remote.rs)
    ToggleRemote(bool),
    PollRemote,
    RemoteStatus(Snapshot),
    OpenLoginLink,
    CopyLoginLink,
    SignInAgain,
    SignOutTailscale,
    SignedOut(Result<(), String>),
    CheckNow,
    PhonesChecked(Vec<(String, PhoneState)>),
    EditName(String, String),
    TypedName(String, String),
    ToggleRemindOnPhone(bool),
}

/// The Apple ID at `index` in Settings' list, which runs by email from A to Z.
pub fn email_at(store: &AccountStore, index: usize) -> Option<String> {
    let mut emails: Vec<_> = store.accounts().keys().collect();
    emails.sort();
    emails.get(index).map(|email| email.to_string())
}

#[derive(Debug)]
pub struct SettingsScreen {
    teams: HashMap<String, Vec<Team>>,
    loading_teams: Option<String>,
    menu: Option<Menu>,
    /// Read once, not at every frame; read again when switched.
    pub auto_start: bool,
    pub remote: RemoteSection,
    pub device: UtilitiesScreen,
}

impl SettingsScreen {
    pub fn new(device: Option<Device>) -> Self {
        Self {
            teams: HashMap::new(),
            loading_teams: None,
            menu: None,
            // A preview shows it on, as the boards do.
            auto_start: super::preview::board().is_some() || crate::startup::auto_start_enabled(),
            remote: RemoteSection::default(),
            device: UtilitiesScreen::new(device),
        }
    }

    /// Lists the device's apps, when there is a device whose apps can be read.
    pub fn refresh_apps(&self) -> Task<Message> {
        match &self.device.device {
            // A preview's device is made up: its apps come from preview.rs.
            _ if super::preview::board().is_some() => Task::none(),
            Some(device) if !device.is_mac => {
                Task::done(Message::Device(utilties::Message::RefreshApps))
            }
            _ => Task::none(),
        }
    }

    /// The chosen device changed: its name, UDID and apps instead (Use Remote Pairing stays as it was).
    pub fn device_changed(&mut self, device: Option<Device>) -> Task<Message> {
        let now = device.as_ref().map(|d| d.device_id);
        if self.device.device.as_ref().map(|d| d.device_id) == now {
            return Task::none();
        }
        let remote_pairing = self.device.rppairing_enabled;
        self.device = UtilitiesScreen::new(device);
        self.device.rppairing_enabled = remote_pairing;
        self.refresh_apps()
    }

    /// The Apple IDs changed (one added or removed): their teams are read again.
    pub fn accounts_changed(&mut self) {
        self.teams.clear();
        self.loading_teams = None;
        self.menu = None;
    }

    /// A choice made from a menu closes it.
    pub fn close_menu_after(&mut self, message: &Message) {
        if matches!(
            message,
            Message::ExportP12(_)
                | Message::RemoveAccount(_)
                | Message::SelectTeam(..)
                | Message::SelectLocale(_)
                | Message::SelectAccount(_)
        ) {
            self.menu = None;
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Menu(menu) => {
                self.menu = menu;
                Task::none()
            }
            Message::FetchTeams(ref email) => {
                self.loading_teams = Some(email.clone());
                Task::none()
            }
            Message::TeamsLoaded(email, teams) => {
                self.teams.insert(email, teams);
                self.loading_teams = None;
                Task::none()
            }
            Message::TeamsFailed(email) => {
                if self.loading_teams.as_ref() == Some(&email) {
                    self.loading_teams = None;
                }
                Task::none()
            }
            Message::ResetAnisetteData => {
                plume_core::routes::reset(&crate::defaults::get_data_path());
                Task::none()
            }
            Message::Device(message) => self.device.update(message).map(Message::Device),
            Message::CopyUdid => match &self.device.device {
                Some(device) => iced::clipboard::write(device.udid.clone()),
                None => Task::none(),
            },
            Message::RemoteStatus(snapshot) => {
                self.remote.set_snapshot(snapshot);
                Task::none()
            }
            Message::PhonesChecked(states) => {
                self.remote.checked(states);
                Task::none()
            }
            Message::EditName(udid, typed) => {
                self.remote.edit_name(udid, typed);
                Task::none()
            }
            Message::OpenLoginLink => {
                // The link is never written to the log, so neither is open's error (it holds it).
                if let Some(url) = self.remote.login_link()
                    && open::that(&url).is_err()
                {
                    log::warn!(
                        "Refresh from anywhere: couldn't open the browser for the Tailscale sign-in"
                    );
                }
                Task::none()
            }
            Message::CopyLoginLink => match self.remote.login_link() {
                Some(url) => iced::clipboard::write(url),
                None => Task::none(),
            },
            Message::SignedOut(result) => {
                self.remote.signing_out = false;
                if let Err(e) = result {
                    log::warn!("Refresh from anywhere: sign-out: {e}");
                    let text = t!("remote_sign_out_failed", error = e).to_string();
                    notify_rust::Notification::new()
                        .summary("Sidelight")
                        .body(&text)
                        .show()
                        .ok();
                }
                Task::done(Message::PollRemote)
            }
            _ => Task::none(),
        }
    }

    /// The team list of the chosen Apple ID, if it hasn't been read yet (the picker shows only with two or more).
    pub fn wants_teams(&self, store: &AccountStore) -> Option<String> {
        let email = store.selected_account()?.email().clone();
        (!self.teams.contains_key(&email) && self.loading_teams.is_none()).then_some(email)
    }

    /// Asks for the chosen Apple ID's teams, if they haven't been read yet.
    pub fn fetch_teams(&self, store: Option<&AccountStore>) -> Task<Message> {
        store
            .and_then(|s| self.wants_teams(s))
            .map_or(Task::none(), |email| Task::done(Message::FetchTeams(email)))
    }

    pub fn view<'a>(
        &'a self,
        look: Look,
        account_store: &'a Option<AccountStore>,
        selected_locale: &'a Option<String>,
    ) -> Element<'a, Message> {
        let Some(store) = account_store else {
            return words(t!("settings_loading_accounts"), appearance::TEXT, look.dim).into();
        };
        let any_auto_refresh = store.refreshes().values().any(|d| !d.apps.is_empty());
        let mut page = column![
            self.accounts(look, store),
            self.general(look, selected_locale, any_auto_refresh),
            self.remote.view(look, store),
            self.this_device(look),
        ]
        .spacing(14);
        if self.device.device.as_ref().is_some_and(|d| !d.is_mac) {
            page = page.push(self.pairing_files(look));
        }
        let reset = small(
            look,
            t!("settings_reset").into(),
            Some(Symbol::Refresh),
            Some(Message::ResetAnisetteData),
        );
        let version = words(
            t!("settings_version", version = env!("CARGO_PKG_VERSION")),
            appearance::TEXT_HELP,
            look.dim,
        );
        page = page
            .push(group(
                look,
                t!("settings_troubleshooting"),
                setting(
                    look,
                    t!("settings_reset_adi"),
                    Some(t!("settings_reset_adi_help").into()),
                    reset,
                ),
            ))
            .push(
                container(version)
                    .center_x(Fill)
                    .padding(padding::top(2).bottom(4)),
            );
        page_list(look, SCROLL, page, 1.0, 1.0)
    }

    /// Each Apple ID with its "…" menu, the team picker beside the chosen one, then Add Account.
    fn accounts<'a>(&'a self, look: Look, store: &'a AccountStore) -> Element<'a, Message> {
        let mut accounts: Vec<_> = store.accounts().iter().collect();
        accounts.sort_by_key(|(email, _)| *email);
        let chosen = store.selected_account().map(|a| a.email());
        let mut body = Column::new();
        if accounts.is_empty() {
            body = body.push(note_row(t!("settings_no_accounts_yet").into(), look.dim));
        }
        for (index, (email, account)) in accounts.into_iter().enumerate() {
            if index > 0 {
                body = body.push(line(look));
            }
            let on = chosen == Some(email);
            let pick = button(
                row![
                    radio(look, on),
                    words(email.as_str(), appearance::TEXT, look.text)
                ]
                .spacing(10)
                .align_y(Center),
            )
            .width(Fill)
            .padding(0)
            .style(move |_, status| style::bare(look, status))
            .on_press(Message::SelectAccount(index));
            let mut row = row![pick].spacing(10).align_y(Center);
            if on && let Some(teams) = self.teams.get(email.as_str()).filter(|t| t.len() > 1) {
                row = row.push(self.team_picker(look, email, account.team_id(), teams));
            }
            let open = self.menu == Some(Menu::Account(index));
            let toggle = Message::Menu((!open).then_some(Menu::Account(index)));
            let more = small(look, String::new(), Some(Symbol::More), Some(toggle));
            row = row.push(popover(
                ringed(open, look, appearance::RADIUS_SMALL, more),
                open.then(|| account_menu(look, index)),
                Align::Right,
                MENU_GAP_NEAR,
                Message::Menu(None),
            ));
            body = body.push(container(row).padding([0, 12]).center_y(42));
        }
        let add = small(
            look,
            t!("settings_add_account").into(),
            Some(Symbol::Plus),
            Some(Message::ShowLogin),
        );
        body = body
            .push(line(look))
            .push(container(add).padding(in_group(9.0, 12.0)));
        group(look, t!("apple_id"), body)
    }

    fn team_picker(
        &self,
        look: Look,
        email: &str,
        team_id: &str,
        teams: &[Team],
    ) -> Element<'static, Message> {
        let open = self.menu == Some(Menu::Team);
        let current = teams
            .iter()
            .find(|t| t.id == team_id)
            .map_or(team_id.to_string(), |t| t.name.clone());
        let rows = || {
            teams.iter().map(|team| {
                let choose = Message::SelectTeam(email.to_string(), team.id.clone());
                menu_row(
                    look,
                    team.name.clone(),
                    Some(team.id.clone()),
                    team.id == team_id,
                    choose,
                )
            })
        };
        let toggle = Message::Menu((!open).then_some(Menu::Team));
        select(
            look,
            open,
            current,
            Shrink,
            toggle,
            Message::Menu(None),
            || menu(look, 250.0, rows()),
        )
    }

    fn general<'a>(
        &'a self,
        look: Look,
        locale: &'a Option<String>,
        any_auto_refresh: bool,
    ) -> Element<'a, Message> {
        // Auto Refresh switched it on, and renews only while Sidelight runs.
        let note =
            (self.auto_start && any_auto_refresh).then(|| t!("settings_startup_note").to_string());
        let startup = switch(look, self.auto_start, Message::ToggleAutoStart);
        group(
            look,
            t!("settings_general"),
            column![
                setting(look, t!("settings_launch_on_startup"), note, startup),
                line(look),
                setting(
                    look,
                    t!("settings_language"),
                    None,
                    self.language(look, locale)
                ),
            ],
        )
    }

    fn language(&self, look: Look, locale: &Option<String>) -> Element<'static, Message> {
        let name = |code: &Option<String>| match code {
            None => t!("settings_system_language").to_string(),
            Some(code) => t!("_language_name", locale = code).to_string(),
        };
        let list = || {
            let mut codes: Vec<String> = rust_i18n::available_locales!()
                .into_iter()
                .map(|s| s.to_string())
                .collect();
            codes.sort();
            let rows = std::iter::once(None)
                .chain(codes.into_iter().map(Some))
                .map(|code| {
                    let chosen = &code == locale;
                    menu_row(look, name(&code), None, chosen, Message::SelectLocale(code))
                });
            let list = scrollable(column(rows).spacing(2))
                .direction(scrollable::Direction::Vertical(style::scrollbar()))
                .style(move |_, status| style::scroll(look, status, 1.0, 1.0))
                .height((appearance::SQUARE + 2.0) * LANGUAGE_ROWS - 2.0);
            menu(look, 200.0, [list.into()])
        };
        let open = self.menu == Some(Menu::Language);
        let toggle = Message::Menu((!open).then_some(Menu::Language));
        let field = select(
            look,
            open,
            name(locale),
            Fill,
            toggle,
            Message::Menu(None),
            list,
        );
        container(field).width(LANGUAGE_W).into()
    }

    /// The chosen device's name and UDID (pressed, it is copied), and Trust Device.
    fn this_device(&self, look: Look) -> Element<'_, Message> {
        let utilities = &self.device;
        let Some(device) = &utilities.device else {
            let none = note_row(t!("utilities_no_device_connected").into(), look.dim);
            return group(look, t!("settings_this_device"), none);
        };
        let name = words(device.name.clone(), appearance::TEXT, look.text);
        let udid = button(
            text(device.udid.clone())
                .size(11.5)
                .font(HACK)
                .color(look.text),
        )
        .padding(0)
        .style(move |_, status| style::bare(look, status))
        .on_press(Message::CopyUdid);
        let mut body = column![
            setting(look, t!("settings_device_name"), None, name),
            line(look),
            setting(look, t!("settings_udid"), None, udid),
        ];
        if !device.is_mac {
            let busy = utilities.trust_loading;
            let label = if busy {
                t!("utilities_pairing")
            } else {
                t!("utilities_trust_device")
            };
            let trust = Message::Device(utilties::Message::Trust);
            let trust = small(
                look,
                label.into(),
                Some(Symbol::Shield),
                (!busy).then_some(trust),
            );
            body = body.push(line(look)).push(setting(
                look,
                t!("settings_trust"),
                Some(t!("settings_trust_help").into()),
                trust,
            ));
        }
        if let Some(status) = &utilities.status_message {
            body = body
                .push(line(look))
                .push(note_row(status.text.clone(), status.color(look)));
        }
        group(look, t!("settings_this_device"), body)
    }

    /// Use Remote Pairing, then each app that takes a pairing file, with Install Pairing.
    fn pairing_files(&self, look: Look) -> Element<'_, Message> {
        let utilities = &self.device;
        let busy = utilities.loading;
        let label = if busy {
            t!("utilities_loading")
        } else {
            t!("utilities_refresh_installed_apps")
        };
        let again = Message::Device(utilties::Message::RefreshApps);
        let refresh = small(
            look,
            label.into(),
            Some(Symbol::Refresh),
            (!busy).then_some(again),
        );
        let remote = switch(look, utilities.rppairing_enabled, |on| {
            Message::Device(utilties::Message::ToggleRPPairing(on))
        });
        let help = Some(t!("settings_remote_pairing_help").into());
        let mut body = column![setting(
            look,
            t!("utilities_use_remote_pairing"),
            help,
            remote
        )];
        for (i, app) in utilities.installed_apps.iter().enumerate() {
            if i > 0 {
                body = body.push(line(look));
            }
            let id = app.bundle_id.clone().unwrap_or_default();
            let mut names = column![
                words(app.app.to_string(), appearance::TEXT, look.text),
                text(id).size(11.5).font(HACK).color(look.dim),
            ]
            .spacing(2);
            if let Some(status) = utilities.app_status(app) {
                names = names.push(words(
                    status.text.clone(),
                    appearance::TEXT_HELP,
                    status.color(look),
                ));
            }
            let install = Message::Device(utilties::Message::InstallPairingFile(app.clone()));
            let install = small(
                look,
                t!("utilities_install_pairing").into(),
                None,
                Some(install),
            );
            let row = row![names.width(Fill), install].spacing(12).align_y(Center);
            body = body.push(container(row).padding([9, 12]));
        }
        headed(
            look,
            t!("settings_pairing_files"),
            Some(refresh),
            false,
            body,
        )
    }
}

/// A line of words in a group: what a step answered, or that there is nothing to show.
fn note_row(words_: String, color: Color) -> Element<'static, Message> {
    container(words(words_, appearance::TEXT_HELP, color))
        .padding([11, 12])
        .width(Fill)
        .into()
}

/// An Apple ID's menu: Export P12…, then Remove Account in red.
fn account_menu(look: Look, index: usize) -> Element<'static, Message> {
    let item = |mark: Symbol, label: String, ink: Color, message: Message| {
        let inside = row![symbol(mark, 14.0, ink), words(label, appearance::TEXT, ink)]
            .spacing(8)
            .align_y(Center);
        menu_item(look, false, inside, message)
    };
    menu(
        look,
        ACCOUNT_MENU_W,
        [
            item(
                Symbol::Share,
                t!("settings_export_p12").into(),
                look.text,
                Message::ExportP12(index),
            ),
            container(line(look)).padding([2, 6]).into(),
            item(
                Symbol::Minus,
                t!("settings_remove_account").into(),
                look.red,
                Message::RemoveAccount(index),
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(name: &str, id: &str) -> Team {
        Team {
            name: name.into(),
            id: id.into(),
        }
    }

    #[test]
    fn teams_are_asked_once_and_again_after_a_failure() {
        let email = "name@example.com".to_string();
        let mut store = AccountStore::default();
        let account = plume_store::GsaAccount::new(
            email.clone(),
            "N".into(),
            "a".into(),
            "t".into(),
            String::new(),
        );
        store.accounts_add_sync(account).unwrap();
        let mut screen = SettingsScreen::new(None);
        assert_eq!(screen.wants_teams(&store), Some(email.clone()));
        let _ = screen.update(Message::FetchTeams(email.clone()));
        assert_eq!(screen.wants_teams(&store), None);
        let _ = screen.update(Message::TeamsFailed(email.clone()));
        assert_eq!(screen.wants_teams(&store), Some(email.clone()));
        let _ = screen.update(Message::TeamsLoaded(
            email,
            vec![team("Personal Team", "A1B2C3D4E5")],
        ));
        assert_eq!(screen.wants_teams(&store), None);
    }

    #[test]
    fn account_menu_closes_after_a_choice() {
        let mut screen = SettingsScreen::new(None);
        for choice in [
            Message::ExportP12(0),
            Message::RemoveAccount(0),
            Message::SelectLocale(None),
        ] {
            let _ = screen.update(Message::Menu(Some(Menu::Account(0))));
            assert_eq!(screen.menu, Some(Menu::Account(0)));
            screen.close_menu_after(&choice);
            assert_eq!(screen.menu, None);
        }
        let _ = screen.update(Message::Menu(Some(Menu::Account(1))));
        let _ = screen.update(Message::Menu(None));
        assert_eq!(screen.menu, None);
    }
}

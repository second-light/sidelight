use rust_i18n::t;
mod device_service;
pub(crate) mod general;
mod package;
mod parts;
mod plain_error;
mod preview;
mod progress;
pub(crate) mod remote;
pub(crate) mod settings;
mod top_bar;
mod trust;
mod utilties;
mod wifi;
mod windows;

use std::collections::VecDeque;

use iced::Length::Fill;
use iced::event::{self, Event, Status};
use iced::keyboard::{self, Key, key};
use iced::widget::operation::{focus_next, focus_previous};
use iced::widget::{column, container, row, stack, text};
use iced::window;
use iced::{Element, Subscription, Task};

use plume_store::AccountStore;
use plume_utils::{Device, SignerOptions, on_cable};

use crate::subscriptions;
use crate::tray::ImpactorTray;
use crate::{appearance, defaults};
use windows::login_window;

static REFRESH_DAEMON_DEVICES: std::sync::OnceLock<crate::refresh::ConnectedDevices> =
    std::sync::OnceLock::new();

pub fn set_refresh_daemon_devices(devices: crate::refresh::ConnectedDevices) {
    let _ = REFRESH_DAEMON_DEVICES.set(devices);
}

pub fn refresh_daemon_devices() -> Option<crate::refresh::ConnectedDevices> {
    REFRESH_DAEMON_DEVICES.get().cloned()
}

/// A "poll now" every `secs` seconds for Settings' refresh-from-anywhere section, until the
/// subscription ends (its thread stops at the next tick).
fn poll_ticks(secs: &u64) -> futures::channel::mpsc::UnboundedReceiver<Message> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    let every = std::time::Duration::from_secs(*secs);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(every);
            if tx
                .unbounded_send(Message::SettingsScreen(settings::Message::PollRemote))
                .is_err()
            {
                break;
            }
        }
    });
    rx
}

/// A test build's remote control (`SIDELIGHT_TEST_COMMANDS=<file>`): each new line of the file,
/// `settings`, `on`, `off`, `check` or `sign-out`, does what that button does in Settings; `end`
/// scrolls Settings to its end.
fn test_commands(path: &String) -> futures::channel::mpsc::UnboundedReceiver<Message> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    let path = path.clone();
    std::thread::spawn(move || {
        // Lines already there are from an earlier run: only new ones are done.
        let mut done = std::fs::read_to_string(&path)
            .map(|t| t.lines().count())
            .unwrap_or(0);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for line in text.lines().skip(done) {
                done += 1;
                let message = match line.trim() {
                    "settings" => Message::NavigateToScreen(ImpactorScreenType::Settings),
                    "on" => Message::SettingsScreen(settings::Message::ToggleRemote(true)),
                    "off" => Message::SettingsScreen(settings::Message::ToggleRemote(false)),
                    "check" => Message::SettingsScreen(settings::Message::CheckNow),
                    "sign-out" => Message::SettingsScreen(settings::Message::SignOutTailscale),
                    "end" => Message::TestScrollEnd,
                    _ => continue,
                };
                log::info!("Test command: {}", line.trim());
                if tx.unbounded_send(message).is_err() {
                    return;
                }
            }
        }
    });
    rx
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Message {
    /// The computer switched between light and dark (or said which it is at start-up).
    ModeChanged(iced::theme::Mode),
    /// A window opened: on Windows its title bar takes the window's colour.
    WindowOpened(window::Id),
    /// Test builds: put the app in a board's state (`preview.rs`).
    PreviewBoard(u8),
    /// The main page's "Set up" (or "Try again") for Apple's device service.
    SetUpDeviceService,
    /// Apple's device service stopped (false) or started (true) answering.
    DeviceServiceAnswering(bool),
    /// How setting it up is going, and how it ended (the reason in plain words).
    DeviceServiceStep(plume_utils::device_service_setup::Step),
    DeviceServiceSetUp(Result<(), String>),
    /// Set up has waited for the service to start.
    DeviceServiceWaited,
    /// How a phone on the cable (by its number) stands with trusting this computer.
    Trust(u32, plume_utils::trust::Seen),
    /// How a phone's "find me over Wi-Fi" setting stands, by the number it had on the cable when checked.
    Wifi(u32, wifi::Wifi),
    // Navigation
    NavigateToScreen(ImpactorScreenType),
    NextScreen,
    PreviousScreen,
    TabPressed {
        shift: bool,
    },

    // Device management
    /// The device menu opened (true) or closed.
    DeviceMenu(bool),
    /// A window's pixels per point, when it opens or moves to another screen (only the main window's is kept).
    Scaled(window::Id, f32),
    /// A device chosen in the device menu, by its number.
    DeviceChosen(u32),
    DeviceConnected(Device),
    DeviceDisconnected(u32),

    // Tray
    TrayMenuClicked(tray_icon::menu::MenuId),
    TrayIconClicked,
    #[cfg(target_os = "linux")]
    GtkTick,
    #[cfg(target_os = "macos")]
    MacOsActivationTick,

    // Refresh operations
    RefreshAppNow {
        udid: String,
        app_path: String,
    },
    ForgetApp {
        udid: String,
        app_path: String,
    },
    UpdateTrayMenu,

    // Window management
    RelaunchRequested,
    ShowWindow,
    HideWindow,
    Quit,

    // Login window
    LoginWindowMessage(window::Id, login_window::Message),

    // Screen-specific messages
    MainScreen(general::Message),
    SettingsScreen(settings::Message),
    InstallerScreen(package::Message),
    ProgressScreen(progress::Message),
    CertificateResetRequested(crate::certificate_reset::ConfirmationRequest),
    ConfirmCertificateReset,
    CancelCertificateReset,

    // Installation
    StartInstallation,

    // A test build's preview of Settings (remote::preview)
    PreviewShot(window::Screenshot),
    /// A test command: Settings scrolled to its end.
    TestScrollEnd,
}

pub struct Sidelight {
    current_screen: ImpactorScreen,
    previous_screen: Option<Box<ImpactorScreen>>,
    installer_screen: Option<package::PackageScreen>,
    devices: Vec<Device>,
    selected_device: Option<Device>,
    /// The device menu is open.
    device_menu: bool,
    /// The main window's pixels per point, for what is drawn as a picture (the drop area).
    scale: f32,
    /// The phone last chosen, by its UDID, chosen again when it comes back under a new number.
    chosen: Option<String>,
    /// Shown on the main page while Apple's device service is missing or being set up.
    device_service: Option<device_service::Setup>,
    /// Phones on the cable (by number) that don't trust this computer yet, each with a line on the main page.
    untrusted: std::collections::BTreeMap<u32, plume_utils::trust::Seen>,
    /// Phones (by UDID) whose Wi-Fi setting was checked once they trusted this computer, for Settings' Wi-Fi row.
    wifi: std::collections::BTreeMap<String, wifi::Wifi>,
    /// Since when Apple's device service hasn't answered; `None` while it answers (the listener says when that changes).
    service_silent_since: Option<std::time::Instant>,
    tray: Option<ImpactorTray>,
    main_window: Option<window::Id>,
    account_store: Option<AccountStore>,
    login_windows: std::collections::HashMap<window::Id, login_window::LoginWindow>,
    pending_installation: bool,
    certificate_reset_queue: VecDeque<crate::certificate_reset::ConfirmationRequest>,
    selected_locale: Option<String>,
    /// The computer's light or dark setting, which picks the look.
    mode: iced::theme::Mode,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImpactorScreenType {
    Main,
    Settings,
    Installer,
    Progress,
}

enum ImpactorScreen {
    Main(general::GeneralScreen),
    Settings(settings::SettingsScreen),
    Installer(package::PackageScreen),
    Progress(progress::ProgressScreen),
}

impl Sidelight {
    pub fn new() -> (Self, Task<Message>) {
        let mut tray = ImpactorTray::new();
        let store = Self::init_account_store_sync();
        tray.update_refresh_apps(&store);
        let selected_locale = store.locale().map(str::to_string);
        if let Some(code) = &selected_locale {
            rust_i18n::set_locale(code);
        }
        let start_in_tray = crate::startup::start_in_tray_from_args();
        let (main_window, open_task) = if start_in_tray {
            (None, Task::none())
        } else {
            let (id, open_task) = window::open(defaults::default_window_settings());
            (
                Some(id),
                open_task
                    .then(window::scale_factor)
                    .map(move |scale| Message::Scaled(id, scale)),
            )
        };
        let previewing = crate::remote::preview().is_some()
            || device_service::preview().is_some()
            || preview::board().is_some();
        let open_task = match main_window {
            Some(id) if previewing => Task::batch([open_task, Self::preview_task(id)]),
            _ => open_task,
        };
        crate::macos_app::set_main_window_visible(true);
        crate::macos_app::reset_activation_state();

        (
            Self {
                current_screen: ImpactorScreen::Main(general::GeneralScreen::new()),
                previous_screen: None,
                installer_screen: None,
                devices: Vec::new(),
                selected_device: None,
                device_menu: false,
                scale: 2.0,
                chosen: None,
                device_service: device_service::preview(),
                untrusted: Default::default(),
                wifi: Default::default(),
                service_silent_since: None,
                tray: Some(tray),
                main_window,
                account_store: Some(store),
                login_windows: std::collections::HashMap::new(),
                pending_installation: false,
                certificate_reset_queue: VecDeque::new(),
                selected_locale,
                mode: preview::mode().unwrap_or(iced::theme::Mode::None),
            },
            Task::batch([open_task, iced::system::theme().map(Message::ModeChanged)]),
        )
    }

    pub fn look(&self) -> appearance::Look {
        appearance::Look::for_mode(self.mode)
    }

    fn init_account_store_sync() -> AccountStore {
        let path = defaults::get_data_path().join("accounts.json");
        AccountStore::load_sync(&Some(path)).unwrap_or_default()
    }

    /// Changes the settings file as it is on disk (a refresh pass may have written it since this
    /// screen read it) and gives the changed settings.
    fn change_settings(
        change: impl FnOnce(&mut AccountStore) -> Result<(), plume_core::Error>,
    ) -> Result<AccountStore, String> {
        let mut store = AccountStore::load_sync(&Some(crate::remote::store_path()))
            .map_err(|e| e.to_string())?;
        change(&mut store).map_err(|e| e.to_string())?;
        Ok(store)
    }

    /// A test build's preview of Settings (`SIDELIGHT_PREVIEW_REMOTE`): opens Settings, scrolls to
    /// the new section (not with `SIDELIGHT_PREVIEW_TOP`), saves the window to
    /// `SIDELIGHT_PREVIEW_SHOT` (a PPM picture), and quits. With `SIDELIGHT_PREVIEW_IPA` (an app
    /// file) it opens the install page for that app instead, to compare the two; with
    /// `SIDELIGHT_PREVIEW_DEVICE_SERVICE` it stays on the main page.
    fn preview_task(window: window::Id) -> Task<Message> {
        let main_page = device_service::preview().is_some();
        let board = preview::board();
        let open = match std::env::var_os("SIDELIGHT_PREVIEW_IPA") {
            _ if board.is_some() => Task::done(Message::PreviewBoard(board.unwrap_or_default())),
            Some(ipa) => Task::done(Message::MainScreen(general::Message::FilesDropped(vec![
                ipa.into(),
            ]))),
            None if main_page => Task::none(),
            None => Task::done(Message::NavigateToScreen(ImpactorScreenType::Settings)),
        };
        // SIDELIGHT_PREVIEW_FRONT: in front, so macOS draws it (a window behind others gets no frames).
        let front = if std::env::var_os("SIDELIGHT_PREVIEW_FRONT").is_some() {
            window::gain_focus(window)
        } else {
            Task::none()
        };
        front
            .chain(open)
            .chain(preview::wait(2000))
            .chain(match std::env::var_os("SIDELIGHT_PREVIEW_TOP") {
                _ if board.is_some() => Task::none(),
                None if !main_page => iced::widget::operation::snap_to_end(settings::SCROLL),
                _ => Task::none(),
            })
            .chain(preview::wait_before_shot(1500))
            .chain(match board {
                Some(18 | 19) => Task::none(),
                _ => window::screenshot(window).map(Message::PreviewShot),
            })
    }

    /// The Apple ID sign-in window.
    fn open_login(&mut self) -> Task<Message> {
        let (login_window, task) = login_window::LoginWindow::new();
        let id = login_window.window_id().unwrap();
        self.login_windows.insert(id, login_window);
        task.map(move |msg| Message::LoginWindowMessage(id, msg))
    }

    fn respond_to_next_certificate_reset(&mut self, accepted: bool) {
        if let Some(request) = self.certificate_reset_queue.pop_front() {
            request.respond(accepted);
        }
    }

    fn cancel_pending_certificate_resets(&mut self) {
        while let Some(request) = self.certificate_reset_queue.pop_front() {
            request.respond(false);
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ModeChanged(mode) => {
                self.mode = preview::mode().unwrap_or(mode);
                let windows = self
                    .main_window
                    .into_iter()
                    .chain(self.login_windows.keys().copied());
                Task::batch(
                    windows
                        .map(|id| colour_title_bar(id, self.look()))
                        .collect::<Vec<_>>(),
                )
            }
            Message::WindowOpened(id) => colour_title_bar(id, self.look()),
            Message::PreviewBoard(board) => self.preview_board(board),
            Message::Scaled(id, scale) => {
                if self.main_window == Some(id) {
                    self.scale = scale;
                }
                Task::none()
            }
            Message::DeviceMenu(open) => {
                self.device_menu = open && !self.devices.is_empty();
                Task::none()
            }
            Message::DeviceChosen(id) => {
                self.device_menu = false;
                let Some(device) = self.devices.iter().find(|d| d.device_id == id) else {
                    return Task::none();
                };
                self.selected_device = Some(device.clone());
                self.chosen = self.selected_device.as_ref().map(|d| d.udid.clone());

                self.settings_device_changed()
            }
            Message::DeviceConnected(device) => {
                if device.device_id != u32::MAX {
                    self.device_service = device_service::after_phone(self.device_service.take());
                }
                let mut watch = Task::none();
                if !self.devices.iter().any(|d| d.device_id == device.device_id) {
                    self.devices.push(device.clone());
                    if on_cable(&device) && !device.is_mac {
                        watch = trust::watch(device.clone());
                    }

                    let first = self.selected_device.is_none() && device.device_id != u32::MAX;
                    if first
                        || plume_utils::choose_again(
                            self.chosen.as_deref(),
                            self.selected_device.as_ref(),
                            &device,
                        )
                    {
                        self.chosen.get_or_insert_with(|| device.udid.clone());
                        self.selected_device = Some(device.clone());
                    }
                }

                // A device on the cable and on Wi-Fi is listed twice; the refresh uses the cable.
                if let Some(daemon_devices) = REFRESH_DAEMON_DEVICES.get() {
                    if let Ok(mut devices) = daemon_devices.lock() {
                        if !devices
                            .get(&device.udid)
                            .is_some_and(|d| on_cable(d) && !on_cable(&device))
                        {
                            devices.insert(device.udid.clone(), device.clone());
                        }
                    }
                }

                Task::batch([watch, self.settings_device_changed()])
            }
            Message::Trust(id, seen) => {
                let Some(device) = self.devices.iter().find(|d| d.device_id == id).cloned() else {
                    return Task::none();
                };
                if seen != plume_utils::trust::Seen::Trusted {
                    self.untrusted.insert(id, seen);
                    return Task::none();
                }
                self.untrusted.remove(&id);
                self.wifi.insert(device.udid.clone(), wifi::Wifi::Checking);
                let check = wifi::check(device.clone());
                // Refresh from anywhere: an Auto Refresh phone plugged in by cable gets its pairing, which needs this one.
                crate::remote::setup::pair_in_background(device);
                let apps = match &self.current_screen {
                    ImpactorScreen::Settings(screen)
                        if screen.device.device.as_ref().map(|d| d.device_id) == Some(id) =>
                    {
                        Task::done(Message::SettingsScreen(settings::Message::Device(
                            utilties::Message::RefreshApps,
                        )))
                    }
                    _ => Task::none(),
                };
                Task::batch([check, apps])
            }
            // An answer from a plug-in that has gone (unplugged, or plugged in again since) is left out.
            Message::Wifi(id, state) => {
                if let Some(device) = self.devices.iter().find(|d| d.device_id == id) {
                    self.wifi.insert(device.udid.clone(), state);
                }
                Task::none()
            }
            Message::DeviceDisconnected(id) => {
                let udid = self
                    .devices
                    .iter()
                    .find(|d| d.device_id == id)
                    .map(|d| d.udid.clone());

                self.devices.retain(|d| d.device_id != id);
                self.untrusted.remove(&id);
                self.wifi
                    .retain(|udid, _| self.devices.iter().any(|d| &d.udid == udid));
                self.device_menu &= !self.devices.is_empty();

                if self.selected_device.as_ref().map(|d| d.device_id) == Some(id) {
                    self.selected_device =
                        plume_utils::choice_after_leaving(&self.devices, udid.as_deref()).cloned();
                }

                // Unplugged but still on Wi-Fi: the refresh carries on over Wi-Fi.
                if let (Some(udid), Some(daemon_devices)) = (udid, REFRESH_DAEMON_DEVICES.get()) {
                    if let Ok(mut devices) = daemon_devices.lock() {
                        let left = self.devices.iter().filter(|d| d.udid == udid);
                        match left.max_by_key(|d| on_cable(d)) {
                            Some(other) => devices.insert(udid, other.clone()),
                            None => devices.remove(&udid),
                        };
                    }
                }

                self.settings_device_changed()
            }
            Message::NavigateToScreen(screen_type) => {
                if screen_type == ImpactorScreenType::Settings {
                    if !matches!(self.current_screen, ImpactorScreen::Progress(_)) {
                        self.previous_screen = Some(Box::new(std::mem::replace(
                            &mut self.current_screen,
                            ImpactorScreen::Main(general::GeneralScreen::new()),
                        )));
                    }
                }

                self.navigate_to_screen(screen_type.clone());

                if let ImpactorScreen::Settings(screen) = &self.current_screen {
                    return Task::batch([
                        Task::done(Message::SettingsScreen(settings::Message::PollRemote)),
                        screen.refresh_apps().map(Message::SettingsScreen),
                        screen
                            .fetch_teams(self.account_store.as_ref())
                            .map(Message::SettingsScreen),
                    ]);
                }

                Task::none()
            }

            Message::TabPressed { shift } => {
                if shift {
                    focus_previous()
                } else {
                    focus_next()
                }
            }
            Message::NextScreen => {
                let next_screen = match self.current_screen {
                    ImpactorScreen::Main(_) => ImpactorScreenType::Installer,
                    ImpactorScreen::Installer(_) => ImpactorScreenType::Progress,
                    ImpactorScreen::Settings(_) => return Task::none(),
                    ImpactorScreen::Progress(_) => return Task::none(),
                };

                self.navigate_to_screen(next_screen);
                Task::none()
            }
            Message::SetUpDeviceService => {
                use device_service::Setup;
                if !cfg!(windows)
                    || !matches!(self.device_service, Some(Setup::Missing | Setup::Failed(_)))
                {
                    return Task::none();
                }
                // Installed meanwhile by other means, but not answering: nothing to download.
                if !device_service::can_set_up() {
                    self.device_service = Some(Setup::Restart);
                    return Task::none();
                }
                self.device_service = Some(Setup::Downloading { done: 0, total: 0 });
                #[cfg(windows)]
                return device_service::set_up();
                #[cfg(not(windows))]
                Task::none()
            }
            Message::DeviceServiceAnswering(answering) => {
                self.service_silent_since = if answering {
                    None
                } else {
                    self.service_silent_since
                        .or_else(|| Some(std::time::Instant::now()))
                };
                // A preview keeps the state it shows.
                if device_service::preview().is_some() {
                    return Task::none();
                }
                let line = self.device_service.take();
                self.device_service =
                    device_service::after_service(line, answering, device_service::can_set_up());
                match self.device_service {
                    Some(device_service::Setup::Ready) if !answering => {
                        device_service::wait_for_service()
                    }
                    _ => Task::none(),
                }
            }
            Message::DeviceServiceStep(step) => {
                self.device_service = Some(step.into());
                Task::none()
            }
            Message::DeviceServiceSetUp(result) => {
                let phone = self
                    .devices
                    .iter()
                    .any(|device| device.device_id != u32::MAX);
                let answering = self.service_silent_since.is_none();
                self.device_service = device_service::after_setup(result, answering, phone);
                match self.device_service {
                    Some(device_service::Setup::Ready) if !answering => {
                        device_service::wait_for_service()
                    }
                    _ => Task::none(),
                }
            }
            Message::DeviceServiceWaited => {
                let line = self.device_service.take();
                self.device_service = device_service::after_wait(
                    line,
                    self.service_silent_since.map(|since| since.elapsed()),
                );
                Task::none()
            }
            Message::PreviousScreen => match &self.current_screen {
                ImpactorScreen::Main(_) => Task::none(),
                ImpactorScreen::Installer(_) => {
                    self.navigate_to_screen(ImpactorScreenType::Main);
                    Task::none()
                }
                ImpactorScreen::Progress(_) => {
                    if let Some(installer) = self.installer_screen.take() {
                        self.current_screen = ImpactorScreen::Installer(installer);
                    } else {
                        self.navigate_to_screen(ImpactorScreenType::Main);
                    }
                    Task::none()
                }
                ImpactorScreen::Settings(_) => {
                    if let Some(prev_screen) = self.previous_screen.take() {
                        self.current_screen = *prev_screen;
                    } else {
                        self.navigate_to_screen(ImpactorScreenType::Main);
                    }
                    Task::none()
                }
            },
            Message::TrayIconClicked => Task::done(Message::ShowWindow),
            Message::TrayMenuClicked(id) => {
                if let Some(tray) = &self.tray {
                    if let Some(action) = tray.get_action(&id) {
                        match action {
                            crate::tray::TrayAction::Show => Task::done(Message::ShowWindow),
                            crate::tray::TrayAction::Quit => Task::done(Message::Quit),
                            crate::tray::TrayAction::RefreshApp { udid, app_path } => {
                                Task::done(Message::RefreshAppNow {
                                    udid: udid.clone(),
                                    app_path: app_path.clone(),
                                })
                            }
                            crate::tray::TrayAction::ForgetApp { udid, app_path } => {
                                Task::done(Message::ForgetApp {
                                    udid: udid.clone(),
                                    app_path: app_path.clone(),
                                })
                            }
                        }
                    } else {
                        Task::none()
                    }
                } else {
                    Task::none()
                }
            }
            #[cfg(target_os = "linux")]
            Message::GtkTick => {
                while gtk::glib::MainContext::default().iteration(false) {}
                Task::none()
            }
            #[cfg(target_os = "macos")]
            Message::MacOsActivationTick => {
                if self.main_window.is_none() && crate::macos_app::activation_reopen_requested() {
                    Task::done(Message::RelaunchRequested)
                } else {
                    Task::none()
                }
            }
            Message::RelaunchRequested => {
                if self.main_window.is_none() {
                    Task::done(Message::ShowWindow)
                } else {
                    Task::none()
                }
            }
            Message::CertificateResetRequested(request) => {
                self.certificate_reset_queue.push_back(request);
                if self.main_window.is_none() {
                    Task::done(Message::ShowWindow)
                } else {
                    Task::none()
                }
            }
            Message::ConfirmCertificateReset => {
                self.respond_to_next_certificate_reset(true);
                Task::none()
            }
            Message::CancelCertificateReset => {
                self.respond_to_next_certificate_reset(false);
                Task::none()
            }
            Message::ShowWindow => {
                crate::macos_app::set_main_window_visible(true);
                if let Some(id) = self.main_window {
                    window::gain_focus(id)
                } else {
                    let (id, open_task) = window::open(defaults::default_window_settings());
                    self.main_window = Some(id);
                    open_task
                        .then(window::scale_factor)
                        .map(move |scale| Message::Scaled(id, scale))
                }
            }
            Message::HideWindow => {
                if let Some(id) = self.main_window {
                    self.cancel_pending_certificate_resets();
                    self.main_window = None;
                    crate::macos_app::set_main_window_visible(false);
                    self.let_go_of_package();
                    window::close(id)
                } else {
                    Task::none()
                }
            }
            Message::Quit => {
                self.tray.take();
                // exit runs no drops: the chosen app's work folder is removed here first
                self.installer_screen = None;
                self.previous_screen = None;
                self.current_screen = ImpactorScreen::Main(general::GeneralScreen::new());
                std::process::exit(0);
            }
            Message::LoginWindowMessage(id, msg) => {
                if let Some(login_window) = self.login_windows.get_mut(&id) {
                    let task = login_window.update(msg.clone());

                    if matches!(
                        msg,
                        login_window::Message::LoginSuccess(_)
                            | login_window::Message::LoginCancel
                            | login_window::Message::TwoFactorCancel
                    ) {
                        self.login_windows.remove(&id);
                        self.account_store = Some(Self::init_account_store_sync());

                        if let ImpactorScreen::Settings(screen) = &mut self.current_screen {
                            screen.accounts_changed();
                        }

                        // A cancelled sign-in drops the install waiting for it too.
                        if std::mem::take(&mut self.pending_installation)
                            && matches!(msg, login_window::Message::LoginSuccess(_))
                        {
                            return Task::batch(vec![
                                window::close(id),
                                Task::done(Message::InstallerScreen(
                                    package::Message::RequestInstallation,
                                )),
                            ]);
                        }
                        if self.main_window.is_none() {
                            self.let_go_of_package(); // the main window was closed during the sign-in
                        }

                        return window::close(id);
                    }

                    task.map(move |msg| Message::LoginWindowMessage(id, msg))
                } else {
                    Task::none()
                }
            }
            Message::MainScreen(msg) => {
                if let ImpactorScreen::Main(ref mut screen) = self.current_screen {
                    let task = screen.update(msg.clone()).map(Message::MainScreen);

                    if let general::Message::NavigateToInstaller(package) = msg {
                        let mut options = SignerOptions::default();
                        package.load_into_signer_options(&mut options);
                        self.current_screen = ImpactorScreen::Installer(
                            package::PackageScreen::new(Some(package), options),
                        );
                        if self.main_window.is_none() {
                            self.let_go_of_package(); // the window was closed while it was read
                        }
                    }

                    task
                } else {
                    Task::none()
                }
            }
            Message::SettingsScreen(msg) => {
                if let ImpactorScreen::Settings(ref mut screen) = self.current_screen {
                    screen.close_menu_after(&msg);
                    match msg {
                        settings::Message::ShowLogin => self.open_login(),
                        settings::Message::SelectAccount(index) => {
                            if let Some(store) = &mut self.account_store
                                && let Some(email) = settings::email_at(store, index)
                            {
                                let _ = store.account_select_sync(&email);
                            }
                            screen
                                .fetch_teams(self.account_store.as_ref())
                                .map(Message::SettingsScreen)
                        }
                        settings::Message::RemoveAccount(index) => {
                            if let Some(store) = &mut self.account_store
                                && let Some(email) = settings::email_at(store, index)
                            {
                                let _ = store.accounts_remove_sync(&email);
                            }
                            Task::none()
                        }
                        settings::Message::ExportP12(index) => {
                            let account = self.account_store.as_ref().and_then(|s| {
                                settings::email_at(s, index)
                                    .and_then(|email| s.accounts().get(&email).cloned())
                            });
                            if let Some(account) = account {
                                std::thread::spawn(move || {
                                    let rt = tokio::runtime::Builder::new_current_thread()
                                        .enable_all()
                                        .build()
                                        .unwrap();

                                    let _ = rt.block_on(async move {
                                        crate::subscriptions::export_certificate(account).await
                                    });
                                });
                            }
                            Task::none()
                        }
                        settings::Message::ToggleAutoStart(enabled) => {
                            if let Err(err) = crate::startup::set_auto_start_enabled(enabled) {
                                log::error!("Failed to update auto-start: {err}");
                                notify_rust::Notification::new()
                                    .summary("Sidelight")
                                    .body(&err)
                                    .show()
                                    .ok();
                            }
                            screen.auto_start = crate::startup::auto_start_enabled();
                            Task::none()
                        }
                        // A preview's teams are made up (preview.rs), never asked of Apple.
                        settings::Message::FetchTeams(_) if preview::board().is_some() => {
                            Task::none()
                        }
                        settings::Message::FetchTeams(ref email) => {
                            let account = self
                                .account_store
                                .as_ref()
                                .and_then(|s| s.accounts().get(email))
                                .cloned();
                            let email = email.clone();
                            // Marked as being read first, so it isn't asked for twice at once.
                            let marked = screen.update(msg).map(Message::SettingsScreen);
                            let Some(account) = account else {
                                return marked;
                            };
                            remote::on_thread(
                                move || async move { crate::subscriptions::fetch_teams(&account).await },
                                // A failure isn't kept, so the teams are asked for again next time.
                                move |teams| {
                                    Message::SettingsScreen(match teams {
                                        Ok(teams) => {
                                            settings::Message::TeamsLoaded(email.clone(), teams)
                                        }
                                        Err(e) => {
                                            log::error!("Failed to fetch teams: {e}");
                                            settings::Message::TeamsFailed(email.clone())
                                        }
                                    })
                                },
                            )
                        }
                        settings::Message::SelectTeam(ref email, ref team_id) => {
                            if let Some(store) = &mut self.account_store {
                                if let Err(e) =
                                    store.update_account_team_sync(email, team_id.clone())
                                {
                                    log::error!("Failed to update team: {:?}", e);
                                } else {
                                    self.account_store = Some(Self::init_account_store_sync());
                                }
                            }
                            screen.update(msg).map(Message::SettingsScreen)
                        }
                        settings::Message::SelectLocale(choice) => {
                            self.selected_locale = choice.clone();
                            let effective = choice
                                .clone()
                                .or_else(|| current_locale::current_locale().ok())
                                .unwrap_or_else(|| "en".to_string());
                            rust_i18n::set_locale(&effective);
                            if let Some(store) = &mut self.account_store {
                                if let Err(err) = store.set_locale_sync(choice) {
                                    log::error!("Failed to persist locale: {err}");
                                }
                            }
                            Task::none()
                        }
                        settings::Message::ToggleRemote(on) => {
                            match Self::change_settings(|s| s.set_remote_refresh_sync(on)) {
                                Ok(store) => {
                                    // The reminder tick-box takes effect with the switch (macOS asks
                                    // once, here, where someone is at the computer).
                                    #[cfg(target_os = "macos")]
                                    if on && store.remind_on_phone() {
                                        Self::remind_every_app(&store, true);
                                    }
                                    self.account_store = Some(store)
                                }
                                Err(e) => {
                                    log::error!(
                                        "Couldn't save the refresh-from-anywhere switch: {e}"
                                    );
                                    return Task::none();
                                }
                            }
                            screen.remote = remote::RemoteSection::default();
                            remote::on_thread(
                                || async {
                                    crate::remote::apply_switch(crate::remote::Switched::ByOwner)
                                },
                                |_| Message::SettingsScreen(settings::Message::PollRemote),
                            )
                        }
                        settings::Message::PollRemote => {
                            let Some(store) =
                                self.account_store.as_ref().filter(|s| s.remote_refresh())
                            else {
                                return Task::none();
                            };
                            if screen.remote.polling {
                                return Task::none();
                            }
                            screen.remote.polling = true;
                            let udids: Vec<String> = store
                                .refreshes()
                                .values()
                                .filter(|d| !d.is_mac)
                                .map(|d| d.udid.clone())
                                .collect();
                            remote::on_thread(
                                move || crate::remote::snapshot(udids),
                                |s| Message::SettingsScreen(settings::Message::RemoteStatus(s)),
                            )
                        }
                        settings::Message::SignInAgain => remote::on_thread(
                            || async {
                                if let Err(e) = crate::remote::sign_in_again().await {
                                    log::warn!("Refresh from anywhere: {e}");
                                }
                            },
                            |_| Message::SettingsScreen(settings::Message::PollRemote),
                        ),
                        settings::Message::SignOutTailscale => {
                            screen.remote.signing_out = true;
                            remote::on_thread(crate::remote::sign_out, |r| {
                                Message::SettingsScreen(settings::Message::SignedOut(r))
                            })
                        }
                        settings::Message::CheckNow => {
                            if screen.remote.checking {
                                return Task::none();
                            }
                            screen.remote.checking = true;
                            remote::on_thread(crate::remote::check_now, |states| {
                                Message::SettingsScreen(settings::Message::PhonesChecked(states))
                            })
                        }
                        settings::Message::PhonesChecked(_) => {
                            // Where each phone was found, saved by the check.
                            if let Ok(store) =
                                AccountStore::load_sync(&Some(crate::remote::store_path()))
                            {
                                self.account_store = Some(store);
                            }
                            screen.update(msg).map(Message::SettingsScreen)
                        }
                        settings::Message::TypedName(udid, typed) => {
                            let typed = remote::typed_value(&typed);
                            let saved = Self::change_settings(|s| {
                                let mut link = s
                                    .get_refresh_device(&udid)
                                    .map(|d| d.remote.clone())
                                    .unwrap_or_default();
                                link.typed_name = typed;
                                s.set_remote_link_sync(&udid, link)
                            });
                            match saved {
                                Ok(store) => self.account_store = Some(store),
                                Err(e) => {
                                    log::error!("Couldn't save the phone's Tailscale name: {e}");
                                    return Task::none();
                                }
                            }
                            screen.remote.name_saved(&udid);
                            Task::done(Message::SettingsScreen(settings::Message::CheckNow))
                        }
                        settings::Message::Device(utilties::Message::ToggleRPPairing(on)) => {
                            match Self::change_settings(|s| s.set_newer_pairing_files_sync(on)) {
                                Ok(store) => self.account_store = Some(store),
                                Err(e) => {
                                    log::error!("Couldn't save the pairing-file switch: {e}");
                                    return Task::none();
                                }
                            }
                            screen.update(msg).map(Message::SettingsScreen)
                        }
                        settings::Message::ToggleRemindOnPhone(on) => {
                            match Self::change_settings(|s| s.set_remind_on_phone_sync(on)) {
                                Ok(store) => {
                                    #[cfg(target_os = "macos")]
                                    Self::remind_every_app(&store, on);
                                    self.account_store = Some(store);
                                }
                                Err(e) => log::error!("Couldn't save the reminder tick-box: {e}"),
                            }
                            Task::none()
                        }
                        _ => screen.update(msg).map(Message::SettingsScreen),
                    }
                } else {
                    Task::none()
                }
            }
            Message::InstallerScreen(msg) => {
                if let ImpactorScreen::Installer(ref mut screen) = self.current_screen {
                    match msg {
                        package::Message::Back => Task::done(Message::PreviousScreen),
                        package::Message::ChangeAccount => {
                            if self
                                .account_store
                                .as_ref()
                                .and_then(|s| s.selected_account())
                                .is_some()
                            {
                                Task::done(Message::NavigateToScreen(ImpactorScreenType::Settings))
                            } else {
                                self.open_login()
                            }
                        }
                        package::Message::RequestInstallation => {
                            if screen.selected_package.is_none() {
                                return Task::none();
                            }

                            use plume_utils::SignerMode;
                            if matches!(screen.options.mode, SignerMode::Pem) {
                                if self
                                    .account_store
                                    .as_ref()
                                    .and_then(|s| s.selected_account())
                                    .is_none()
                                {
                                    self.pending_installation = true;
                                    return self.open_login();
                                }
                            }

                            self.start_installation_task()
                        }
                        _ => screen.update(msg).map(Message::InstallerScreen),
                    }
                } else {
                    Task::none()
                }
            }
            Message::ProgressScreen(msg) => {
                let ImpactorScreen::Progress(ref mut screen) = self.current_screen else {
                    return Task::none();
                };
                let task = match msg {
                    progress::Message::Back => Task::done(Message::PreviousScreen),
                    progress::Message::InstallationFinished => Task::done(Message::UpdateTrayMenu),
                    _ => screen.update(msg).map(Message::ProgressScreen),
                };
                if self.main_window.is_none() && self.let_go_of_package() {
                    // An install ended with the window closed: its InstallationFinished won't
                    // reach the Progress screen now, so the tray menu is updated here.
                    return Task::batch([task, Task::done(Message::UpdateTrayMenu)]);
                }
                task
            }
            Message::RefreshAppNow { udid, app_path } => {
                if let Some(daemon_devices) = REFRESH_DAEMON_DEVICES.get() {
                    let daemon_devices = daemon_devices.clone();
                    let store_opt = self.account_store.clone();

                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .unwrap();

                        rt.block_on(async move {
                            if let Some(store) = store_opt {
                                if let Some(refresh_device) = store.get_refresh_device(&udid) {
                                    if let Some(app) = refresh_device
                                        .apps
                                        .iter()
                                        .find(|a| a.path.to_string_lossy() == app_path)
                                    {
                                        let start = std::time::Instant::now();
                                        let timeout = std::time::Duration::from_secs(60);

                                        log::info!(
                                            "Attempting to refresh app at {:?} on device {}, waiting...",
                                            app.path, udid
                                        );

                                        let device_opt = loop {
                                            if start.elapsed() > timeout {
                                                log::error!("Timeout waiting for device {}", udid);
                                                break None;
                                            }

                                            if let Ok(devices) = daemon_devices.lock() {
                                                if let Some(dev) = devices.get(&udid) {
                                                    break Some(dev.clone());
                                                }
                                            }
                                            tokio::time::sleep(std::time::Duration::from_secs(1))
                                                .await;
                                        };

                                        if let Some(device) = device_opt {
                                            let daemon = crate::refresh::RefreshDaemon::new();
                                            if let Err(e) = daemon
                                                .refresh_app(&store, refresh_device, app, &device, None)
                                                .await
                                            {
                                                log::error!(
                                                    "Failed to refresh app at {:?} on device {}: {}",
                                                    app.path,
                                                    udid,
                                                    e
                                                );
                                                notify_rust::Notification::new()
                                                    .summary("Sidelight")
                                                    .body(&t!(
                                                        "notice_refresh_failed",
                                                        app = crate::refresh::app_name(app),
                                                        phone = refresh_device.name,
                                                        error = e
                                                    ))
                                                    .show()
                                                    .ok();
                                            }
                                        }
                                    }
                                }
                            }
                        });
                    });
                }
                Task::done(Message::UpdateTrayMenu)
            }
            Message::ForgetApp { udid, app_path } => {
                if let Some(store) = &mut self.account_store {
                    if let Some(mut refresh_device) = store.get_refresh_device(&udid).cloned() {
                        if let Some(app) = refresh_device
                            .apps
                            .iter()
                            .find(|a| a.path.to_string_lossy() == app_path)
                        {
                            let app_path_buf = app.path.clone();
                            #[cfg(target_os = "macos")]
                            {
                                let (phone, app) = (refresh_device.name.clone(), app.clone());
                                std::thread::spawn(move || {
                                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                                        .enable_all()
                                        .build()
                                    {
                                        rt.block_on(crate::reminders::remove_reminders(
                                            &phone,
                                            &[app],
                                        ));
                                    }
                                });
                            }
                            std::thread::spawn(move || {
                                if app_path_buf.exists() {
                                    if let Err(e) = std::fs::remove_dir_all(&app_path_buf) {
                                        log::error!(
                                            "Failed to delete app at {:?}: {}",
                                            app_path_buf,
                                            e
                                        );
                                    } else {
                                        log::info!("Deleted app at {:?}", app_path_buf);
                                    }
                                }
                            });
                        }

                        refresh_device
                            .apps
                            .retain(|a| a.path.to_string_lossy() != app_path);

                        if refresh_device.apps.is_empty() {
                            let _ = store.remove_refresh_device_sync(&udid);
                        } else {
                            let _ = store.add_or_update_refresh_device_sync(refresh_device);
                        }

                        self.account_store = Some(Self::init_account_store_sync());
                    }
                }
                Task::done(Message::UpdateTrayMenu)
            }
            Message::UpdateTrayMenu => {
                self.account_store = Some(Self::init_account_store_sync());

                if let Some(store) = &self.account_store {
                    match &mut self.tray {
                        Some(existing_tray) => {
                            existing_tray.update_refresh_apps(&store);
                        }
                        None => {
                            let mut new_tray = ImpactorTray::new();
                            new_tray.update_refresh_apps(&store);
                            self.tray = Some(new_tray);
                        }
                    }
                }
                Task::none()
            }
            Message::StartInstallation => Task::none(),
            Message::TestScrollEnd => iced::widget::operation::snap_to_end(settings::SCROLL),
            Message::PreviewShot(shot) => {
                if let Some(path) = std::env::var_os("SIDELIGHT_PREVIEW_SHOT") {
                    let (w, h) = (shot.size.width, shot.size.height);
                    let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
                    for px in shot.rgba.chunks_exact(4) {
                        ppm.extend_from_slice(&px[..3]);
                    }
                    if let Err(e) = std::fs::write(&path, ppm) {
                        log::error!("Preview picture not saved: {e}");
                    }
                }
                iced::exit()
            }
        }
    }

    /// The tick-box "Also remind me on my iPhone or iPad": on, a reminder for every app now (macOS
    /// asks once); off, every reminder Sidelight made goes.
    #[cfg(target_os = "macos")]
    fn remind_every_app(store: &AccountStore, on: bool) {
        let phones: Vec<_> = store
            .refreshes()
            .values()
            .filter(|d| !d.is_mac)
            .cloned()
            .collect();
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                for phone in phones {
                    if !on {
                        crate::reminders::remove_reminders(&phone.name, &phone.apps).await;
                        continue;
                    }
                    for app in &phone.apps {
                        if let Err(e) =
                            crate::reminders::set_reminder(app, &phone.name, true, true).await
                        {
                            log::warn!("Reminder not set: {e}");
                        }
                    }
                }
            });
        });
    }

    pub fn subscription(&self) -> Subscription<Message> {
        // A board's preview shows its made-up devices only.
        let device_subscription = if preview::board().is_some() {
            Subscription::none()
        } else {
            subscriptions::device_listener()
        };

        let tray_subscription = subscriptions::tray_subscription();

        let hover_subscription = if let ImpactorScreen::Main(_) = self.current_screen {
            subscriptions::file_hover_subscription()
        } else {
            Subscription::none()
        };

        let progress_subscription =
            if let ImpactorScreen::Progress(ref progress) = self.current_screen {
                subscriptions::installation_progress_listener(progress.progress_rx.clone()).map(
                    |(status, progress_val)| {
                        Message::ProgressScreen(progress::Message::InstallationProgress(
                            status,
                            progress_val,
                        ))
                    },
                )
            } else {
                Subscription::none()
            };

        let tab_subscription = event::listen_with(|event, status, _window| match (event, status) {
            (
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(key::Named::Tab),
                    modifiers,
                    ..
                }),
                Status::Ignored,
            ) => Some(Message::TabPressed {
                shift: modifiers.shift(),
            }),
            _ => None,
        });

        // Settings asks the helper every 2 s while a sign-in waits, else every 30 s.
        let remote_subscription = match &self.current_screen {
            ImpactorScreen::Settings(screen)
                if self
                    .account_store
                    .as_ref()
                    .is_some_and(|s| s.remote_refresh()) =>
            {
                Subscription::run_with(
                    remote::poll_every(screen.remote.status()).as_secs(),
                    poll_ticks,
                )
            }
            _ => Subscription::none(),
        };

        // Each frame while the install screen's two views swap.
        let motion_subscription = match &self.current_screen {
            ImpactorScreen::Installer(screen) if screen.moving() => {
                window::frames().map(|now| Message::InstallerScreen(package::Message::Frame(now)))
            }
            _ => Subscription::none(),
        };

        let tray_menu_refresh_subscription = subscriptions::tray_menu_refresh_subscription();
        let certificate_reset_subscription = subscriptions::certificate_reset_subscription();
        let relaunch_subscription = subscriptions::relaunch_subscription();

        let close_subscription = iced::event::listen_with(|event, _status, id| match event {
            iced::Event::Window(window::Event::CloseRequested) => Some(Message::HideWindow),
            iced::Event::Window(window::Event::Rescaled(scale)) => Some(Message::Scaled(id, scale)),
            // A sign-in window closed with its own button is a cancel (other windows are ignored).
            iced::Event::Window(window::Event::Closed) => Some(Message::LoginWindowMessage(
                id,
                login_window::Message::LoginCancel,
            )),
            _ => None,
        });

        let test_commands_subscription = match std::env::var("SIDELIGHT_TEST_COMMANDS") {
            Ok(path) if option_env!("SIDELIGHT_TEST_SWITCHES").is_some() => {
                Subscription::run_with(path, test_commands)
            }
            _ => Subscription::none(),
        };

        Subscription::batch(vec![
            test_commands_subscription,
            device_subscription,
            tray_subscription,
            hover_subscription,
            progress_subscription,
            tray_menu_refresh_subscription,
            certificate_reset_subscription,
            relaunch_subscription,
            close_subscription,
            tab_subscription,
            remote_subscription,
            motion_subscription,
            iced::system::theme_changes().map(Message::ModeChanged),
            window::open_events().map(Message::WindowOpened),
        ])
    }

    pub fn view(&self, window_id: window::Id) -> Element<'_, Message> {
        if let Some(login_window) = self.login_windows.get(&window_id) {
            return login_window
                .view(self.look())
                .map(move |msg| Message::LoginWindowMessage(window_id, msg));
        }

        let has_device = self.selected_device.is_some();
        let screen_content = self.view_current_screen(has_device);
        let mut page = vec![parts::gutter(self.view_top_bar())];
        if let (ImpactorScreen::Main(_), Some(setup)) = (&self.current_screen, &self.device_service)
        {
            page.push(parts::gutter(device_service::view(self.look(), setup)));
        }
        if let ImpactorScreen::Main(_) = &self.current_screen {
            for (id, seen) in &self.untrusted {
                if let Some(phone) = self.devices.iter().find(|d| d.device_id == *id) {
                    page.push(parts::gutter(trust::view(self.look(), &phone.name, *seen)));
                }
            }
        }
        page.push(screen_content);
        let margins = iced::Padding::new(appearance::MARGIN)
            .top(appearance::PAGE_TOP)
            .right(appearance::MARGIN - appearance::GUTTER);
        let base: Element<'_, Message> = container(column(page).spacing(appearance::GAP))
            .padding(margins)
            .into();

        if self.certificate_reset_queue.front().is_some() {
            stack![base, self.view_certificate_reset_prompt()].into()
        } else {
            base
        }
    }

    fn view_current_screen(&self, has_device: bool) -> Element<'_, Message> {
        let screen = match &self.current_screen {
            // Runs its list into the scroll handle's gutter itself.
            ImpactorScreen::Installer(screen) => {
                let account = self
                    .account_store
                    .as_ref()
                    .and_then(|s| s.selected_account())
                    .map(|a| a.email().as_str());
                return screen
                    .view(self.look(), has_device, account)
                    .map(Message::InstallerScreen);
            }
            ImpactorScreen::Main(screen) => screen
                .view(self.look(), self.scale)
                .map(Message::MainScreen),
            ImpactorScreen::Settings(screen) => {
                return screen
                    .view(
                        self.look(),
                        &self.account_store,
                        &self.selected_locale,
                        &self.wifi,
                    )
                    .map(Message::SettingsScreen);
            }
            ImpactorScreen::Progress(screen) => {
                screen.view(self.look()).map(Message::ProgressScreen)
            }
        };
        parts::gutter(screen)
    }

    /// A question before going on (a certificate reset, an app from another Apple ID), over the page it came from.
    fn view_certificate_reset_prompt(&self) -> Element<'_, Message> {
        use appearance::{INTER_SEMIBOLD, Symbol, style, symbol};
        let Some(request) = self.certificate_reset_queue.front() else {
            return container(text("")).into();
        };
        let look = self.look();
        let dialog = container(
            column![
                row![
                    symbol(Symbol::Alert, 16.0, look.amber_dot),
                    text(&request.title).size(14).font(INTER_SEMIBOLD),
                ]
                .spacing(9)
                .align_y(iced::Center),
                container(
                    text(&request.message)
                        .size(appearance::TEXT)
                        .line_height(1.45)
                        .color(look.dim)
                )
                .padding(iced::padding::top(8).bottom(16).left(25)),
                parts::choices(
                    look,
                    (
                        rust_i18n::t!("cancel").into(),
                        Message::CancelCertificateReset
                    ),
                    (
                        rust_i18n::t!("continue").into(),
                        Some(Message::ConfirmCertificateReset)
                    ),
                ),
            ]
            .width(Fill),
        )
        .width(400)
        .padding(iced::Padding::new(18.0).bottom(16.0))
        .style(move |_| style::menu_box(look, 14.0));
        // Over the whole window, title bar too, as board 10; opaque, so nothing behind it can be pressed meanwhile.
        iced::widget::opaque(
            container(dialog)
                .center(Fill)
                .style(move |_| style::scrim(look)),
        )
    }

    /// Back to the start unless an install is running or waiting for a sign-in, so the chosen
    /// app's work folder (12 GB for a big game) isn't kept while Sidelight waits in the menu bar.
    fn let_go_of_package(&mut self) -> bool {
        let installing =
            matches!(&self.current_screen, ImpactorScreen::Progress(p) if p.is_installing);
        if installing || self.pending_installation {
            return false;
        }
        self.navigate_to_screen(ImpactorScreenType::Main);
        true
    }

    /// Settings shows the chosen device: when another is chosen, or it is unplugged, its name and apps instead.
    fn settings_device_changed(&mut self) -> Task<Message> {
        match &mut self.current_screen {
            ImpactorScreen::Settings(screen) => screen
                .device_changed(self.selected_device.clone())
                .map(Message::SettingsScreen),
            _ => Task::none(),
        }
    }

    fn navigate_to_screen(&mut self, screen_type: ImpactorScreenType) {
        match screen_type {
            ImpactorScreenType::Main => {
                // Lets go of the chosen app. Its work folder (12 GB for a big game) is removed on
                // another thread, so the window keeps responding, once any install using it ends.
                let start = ImpactorScreen::Main(general::GeneralScreen::new());
                let old = (
                    self.installer_screen.take(),
                    self.previous_screen.take(),
                    std::mem::replace(&mut self.current_screen, start),
                );
                std::thread::spawn(move || drop(old));
            }
            ImpactorScreenType::Settings => {
                let screen = settings::SettingsScreen::new(self.selected_device.clone());
                self.current_screen = ImpactorScreen::Settings(screen);
            }
            ImpactorScreenType::Progress => {
                self.current_screen = ImpactorScreen::Progress(progress::ProgressScreen::new());
            }
            _ => {}
        }
    }

    fn start_installation_task(&mut self) -> Task<Message> {
        if let ImpactorScreen::Installer(installer) = &self.current_screen {
            let Some(package) = installer.selected_package.clone() else {
                return Task::none();
            };

            let device = self.selected_device.clone();
            let options = installer.install_options();
            let account = self
                .account_store
                .as_ref()
                .and_then(|s| s.selected_account().cloned());
            let mut store = self.account_store.clone();

            let (tx, rx) = std::sync::mpsc::channel();
            let progress_rx = std::sync::Arc::new(std::sync::Mutex::new(rx));

            let (app, icon) = installer.face();
            let mut progress_screen = progress::ProgressScreen::new();
            progress_screen.start_installation(progress_rx.clone(), app, icon, device.clone());

            let previous = std::mem::replace(
                &mut self.current_screen,
                ImpactorScreen::Progress(progress_screen),
            );
            if let ImpactorScreen::Installer(installer) = previous {
                self.installer_screen = Some(installer);
            }

            std::thread::spawn(move || {
                let rt = tokio::runtime::Runtime::new().unwrap();
                let tx_error = tx.clone();
                rt.block_on(async move {
                    match subscriptions::run_installation(
                        &package,
                        device.as_ref(),
                        &options,
                        account.as_ref(),
                        store.as_mut(),
                        &tx,
                    )
                    .await
                    {
                        Ok(_) => {
                            let _ = tx.send((t!("progress_complete").to_string(), 100));
                        }
                        Err(e) => {
                            let _ = tx_error.send((format!("Error: {}", e), -1));
                        }
                    }
                });
            });

            Task::none()
        } else {
            Task::none()
        }
    }
}

/// Windows' title bar in the window's own colour, its words in the text's, dark or light with the computer (board 5).
fn colour_title_bar(id: window::Id, look: appearance::Look) -> Task<Message> {
    #[cfg(windows)]
    return window::run(id, move |w| {
        use window::raw_window_handle::RawWindowHandle;
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DwmSetWindowAttribute,
        };
        let Ok(handle) = w.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        // A COLORREF: 0x00BBGGRR.
        let colorref = |c: iced::Color| {
            let [r, g, b, _] = c.into_rgba8();
            u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
        };
        let set = |attribute, value: u32| unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as _,
                attribute as u32,
                (&raw const value).cast(),
                4,
            );
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(look.dark));
        set(DWMWA_CAPTION_COLOR, colorref(look.bg));
        set(DWMWA_TEXT_COLOR, colorref(look.text));
    })
    .discard();
    #[cfg(not(windows))]
    {
        let _ = (id, look);
        Task::none()
    }
}

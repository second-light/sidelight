#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

rust_i18n::i18n!("../../locales", fallback = "en");

use crate::refresh::spawn_refresh_daemon;

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
use single_instance::SingleInstance;

mod appearance;
mod awake;
mod certificate_reset;
mod defaults;
mod macos_app;
mod motion;
mod refresh;
mod relaunch;
#[cfg(target_os = "macos")]
mod reminders;
mod remote;
mod screen;
mod startup;
mod subscriptions;
mod takeover;
mod tray;

pub const APP_NAME: &str = "Sidelight";

fn main() -> iced::Result {
    plume_utils::log_mask::init_logging("error");

    rustls::crypto::ring::default_provider()
        .install_default()
        .ok();

    if let Ok(locale) = current_locale::current_locale() {
        log::info!("Setting locale to {locale}...");
        rust_i18n::set_locale(&locale);
    }

    // Notifications as Sidelight, found by its bundle ID. (2.7.3 also looked the app up by name first, through
    // AppleScript, and threw the answer away; macOS asks "Where is ...?" and start-up waits when the name isn't known.)
    #[cfg(target_os = "macos")]
    notify_rust::set_application(defaults::APP_ID).ok();

    // Before anything makes the data folder: bring over Impactor's, the first time.
    if let Err(e) = takeover::take_over_from_impactor() {
        log::error!("{e}");
        notify_rust::Notification::new()
            .summary(APP_NAME)
            .body(&e)
            .show()
            .ok();
        return Ok(());
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    let _single_instance = match SingleInstance::new(&crate::relaunch::single_instance_key()) {
        Ok(instance) => {
            if !instance.is_single() {
                if let Err(err) = crate::relaunch::notify_running_instance() {
                    log::warn!("Failed to signal existing instance: {err}");
                }
                log::info!("Another instance is already running; exiting.");
                return Ok(());
            }
            Some(instance)
        }
        Err(err) => {
            log::warn!("Failed to acquire single-instance lock: {err}");
            None
        }
    };

    // For tray on linux.
    #[cfg(target_os = "linux")]
    {
        gtk::init().expect("GTK init failed");
    }

    // For notifications on macOS.
    crate::startup::keep_auto_start_current();
    // Work folders left by a run that was quit or crashed, now and every hour.
    std::thread::spawn(|| {
        loop {
            plume_utils::remove_left_stages();
            std::thread::sleep(std::time::Duration::from_secs(60 * 60));
        }
    });

    // Refresh from anywhere: the Tailscale helper runs while the switch is on.
    let store = plume_store::AccountStore::load_sync(&Some(
        defaults::get_data_path().join("accounts.json"),
    ));
    for device in store.iter().flat_map(|s| s.refreshes().values()) {
        plume_utils::log_mask::hide(&device.name);
    }
    if store.is_ok_and(|s| s.remote_refresh()) {
        std::thread::spawn(|| remote::apply_switch(remote::Switched::AtLaunch));
    }

    let (_daemon_handle, connected_devices) = spawn_refresh_daemon();
    screen::set_refresh_daemon_devices(connected_devices);

    // We're going to try and try running the iced_daemon with different
    // environment variables so it can run properly
    // RE: https://github.com/claration/Impactor/issues/103, https://github.com/claration/Impactor/issues/90
    #[cfg(target_os = "linux")]
    check_gpu();

    run_daemon()
}

#[cfg(target_os = "linux")]
fn check_gpu() {
    let instance = wgpu::Instance::default();

    let adapter =
        iced::futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        }));

    match adapter {
        Ok(adapter) => {
            if !adapter.features().contains(wgpu::Features::SHADER_F16) {
                log::warn!("No FP16 support, falling back to tiny-skia");
                unsafe {
                    std::env::set_var("ICED_BACKEND", "tiny-skia");
                }
            }
        }
        Err(e) => {
            log::warn!("No adapter found: {e}, falling back to tiny-skia");
            unsafe {
                std::env::set_var("ICED_BACKEND", "tiny-skia");
            }
        }
    }
}

fn run_daemon() -> iced::Result {
    iced::daemon(
        screen::Sidelight::new,
        screen::Sidelight::update,
        screen::Sidelight::view,
    )
    .subscription(screen::Sidelight::subscription)
    .title(APP_NAME)
    .theme(|app: &screen::Sidelight, _| app.look().theme())
    .settings(defaults::default_settings())
    .run()
}

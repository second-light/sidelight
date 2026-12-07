use std::{
    env, fs,
    path::PathBuf,
};

use iced::window;

use crate::appearance;

pub(crate) fn default_settings() -> iced::Settings {
    iced::Settings {
        default_font: appearance::INTER,
        default_text_size: appearance::TEXT.into(),
        fonts: appearance::load_fonts(),
        ..Default::default()
    }
}

pub(crate) fn default_window_settings() -> window::Settings {
    #[cfg(target_os = "macos")]
    let platform_specific = window::settings::PlatformSpecific {
        titlebar_transparent: true,
        title_hidden: true,
        fullsize_content_view: true,
        ..Default::default()
    };

    #[cfg(target_os = "linux")]
    let platform_specific = window::settings::PlatformSpecific {
        application_id: String::from(APP_ID),
        ..Default::default()
    };

    #[cfg(target_os = "windows")]
    let platform_specific = window::settings::PlatformSpecific::default();

    window::Settings {
        // A 575 x 500 page, as the boards; on the Mac the page also runs under the 28-point title bar.
        size: iced::Size::new(575.0, if cfg!(target_os = "macos") { 528.0 } else { 500.0 }),
        position: window::Position::Centered,
        exit_on_close_request: false,
        resizable: false,
        icon: Some(load_window_icon()),
        platform_specific: platform_specific,
        ..Default::default()
    }
}

fn load_window_icon() -> window::Icon {
    let bytes = include_bytes!(
        "../../../package/linux/icons/hicolor/64x64/apps/io.github.second-light.Sidelight.png"
    );
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("Failed to load icon bytes")
        .to_rgba8();
    let (width, height) = image.dimensions();
    window::icon::from_rgba(image.into_raw(), width, height).unwrap()
}

/// The app's ID: the Mac bundle ID, and the app ID on Linux.
#[cfg(not(target_os = "windows"))]
pub const APP_ID: &str = "io.github.second-light.Sidelight";

/// The data folder's name, in `data_base()` (Impactor's was `PlumeImpactor`: takeover.rs).
pub const DATA_FOLDER: &str = "Sidelight";

/// Where the data folder lives: `%APPDATA%` on Windows, else `$XDG_CONFIG_HOME` or `~/.config`.
pub fn data_base() -> PathBuf {
    PathBuf::from(if cfg!(windows) {
        env::var("APPDATA").unwrap()
    } else {
        env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| env::var("HOME").unwrap() + "/.config")
    })
}

pub fn get_data_path() -> PathBuf {
    let dir = data_base().join(DATA_FOLDER);

    fs::create_dir_all(&dir).ok();

    dir
}

/// Where "This is an update" and refreshes keep their records of each app sent to a device.
pub fn get_update_records_path() -> PathBuf {
    get_data_path().join("updates")
}

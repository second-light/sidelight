//! Settings' This device and Pairing files: the chosen device, Trust Device, and pairing files for its apps.
use iced::{Color, Task};
use rust_i18n::t;

use crate::appearance::Look;
use crate::defaults::get_data_path;
use plume_utils::{Device, SignerAppReal};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct StatusMessage {
    pub text: String,
    is_error: bool,
}

impl StatusMessage {
    fn success(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }

    pub fn color(&self, look: Look) -> Color {
        if self.is_error { look.red } else { look.green }
    }
}

#[allow(unused)]
#[derive(Debug, Clone)]
pub enum Message {
    RefreshApps,
    /// Each answer names the device (its UDID) it came from: one for a device no longer chosen is dropped.
    AppsLoaded(String, Result<Vec<SignerAppReal>, String>),
    InstallPairingFile(SignerAppReal),
    Trust,
    PairResult(String, Result<(), String>),
    InstallPairingResult(String, String, Result<(), String>),
    ToggleRPPairing(bool),
}

#[derive(Debug, Clone)]
pub struct UtilitiesScreen {
    pub device: Option<Device>,
    pub installed_apps: Vec<SignerAppReal>,
    pub status_message: Option<StatusMessage>,
    app_statuses: HashMap<String, StatusMessage>,
    pub loading: bool,
    pub trust_loading: bool,
    pub rppairing_enabled: bool,
}

impl UtilitiesScreen {
    pub fn new(device: Option<Device>) -> Self {
        Self {
            device,
            installed_apps: Vec::new(),
            status_message: None,
            app_statuses: HashMap::new(),
            loading: false,
            trust_loading: false,
            rppairing_enabled: false,
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::RefreshApps => {
                self.status_message = None;
                self.app_statuses.clear();
                if let Some(device) = &self.device {
                    if device.is_mac {
                        return Task::none();
                    }

                    self.loading = true;
                    let device = device.clone();
                    let udid = device.udid.clone();
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);

                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Runtime::new().unwrap();
                        let result = rt.block_on(async move {
                            device
                                .installed_apps()
                                .await
                                .map_err(|e| format!("Failed to load apps: {}", e))
                        });
                        let _ = tx.send(result);
                    });

                    Task::perform(
                        async move {
                            std::thread::spawn(move || {
                                rx.recv()
                                    .unwrap_or_else(|_| Err("Failed to receive result".to_string()))
                            })
                            .join()
                            .unwrap()
                        },
                        move |result| Message::AppsLoaded(udid, result),
                    )
                } else {
                    self.loading = true;
                    Task::done(Message::AppsLoaded(
                        String::new(),
                        Err("No device connected".to_string()),
                    ))
                }
            }
            Message::AppsLoaded(udid, _)
            | Message::PairResult(udid, _)
            | Message::InstallPairingResult(udid, ..)
                if !self.is_chosen(&udid) =>
            {
                Task::none()
            }
            Message::AppsLoaded(_, result) => {
                self.loading = false;
                match result {
                    Ok(apps) => {
                        self.installed_apps = apps;
                        self.status_message = None;
                    }
                    Err(e) => {
                        self.status_message = Some(StatusMessage::error(e));
                        self.installed_apps.clear();
                    }
                }
                Task::none()
            }
            Message::InstallPairingFile(app) => {
                if let Some(device) = &self.device {
                    let device = device.clone();
                    let bundle_id = app.bundle_id.clone().unwrap_or_default();
                    let pairing_path = app.app.pairing_file_path().unwrap_or_default();
                    let app_key = Self::app_key(&app);
                    let udid = device.udid.clone();
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);

                    let rppairing_enabled = self.rppairing_enabled;

                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Runtime::new().unwrap();
                        let result = rt.block_on(async move {
                            if rppairing_enabled {
                                device
                                    .install_remote_pairing_record(
                                        &bundle_id,
                                        &pairing_path,
                                        get_data_path(),
                                    )
                                    .await
                                    .map_err(|e| {
                                        format!("Failed to install remote pairing record: {}", e)
                                    })
                            } else {
                                device
                                    .install_pairing_record(&bundle_id, &pairing_path)
                                    .await
                                    .map_err(|e| format!("Failed to install pairing record: {}", e))
                            }
                        });
                        let _ = tx.send(result);
                    });

                    Task::perform(
                        async move {
                            std::thread::spawn(move || {
                                rx.recv()
                                    .unwrap_or_else(|_| Err("Failed to receive result".to_string()))
                            })
                            .join()
                            .unwrap()
                        },
                        move |result| Message::InstallPairingResult(udid, app_key, result),
                    )
                } else {
                    Task::none()
                }
            }
            Message::Trust => {
                self.trust_loading = true;
                self.status_message = None;
                if let Some(device) = &self.device {
                    let device = device.clone();
                    let udid = device.udid.clone();
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);

                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Runtime::new().unwrap();
                        let result = rt.block_on(async move {
                            device
                                .pair()
                                .await
                                .map_err(|e| format!("Failed to pair: {}", e))
                        });
                        let _ = tx.send(result);
                    });

                    Task::perform(
                        async move {
                            std::thread::spawn(move || {
                                rx.recv()
                                    .unwrap_or_else(|_| Err("Failed to receive result".to_string()))
                            })
                            .join()
                            .unwrap()
                        },
                        move |result| Message::PairResult(udid, result),
                    )
                } else {
                    Task::none()
                }
            }
            Message::PairResult(_, result) => {
                self.trust_loading = false;
                match result {
                    Ok(_) => {
                        self.status_message =
                            Some(StatusMessage::success(t!("utilities_paired_success")));
                    }
                    Err(e) => {
                        self.status_message = Some(StatusMessage::error(e));
                    }
                }
                Task::none()
            }
            Message::InstallPairingResult(_, app_key, result) => {
                let status = match result {
                    Ok(_) => StatusMessage::success(t!("utilities_device_paired_success")),
                    Err(e) => StatusMessage::error(e),
                };
                self.app_statuses.insert(app_key, status);
                Task::none()
            }
            Message::ToggleRPPairing(enabled) => {
                self.rppairing_enabled = enabled;
                Task::done(Message::RefreshApps)
            }
        }
    }

    pub fn app_status(&self, app: &SignerAppReal) -> Option<&StatusMessage> {
        self.app_statuses.get(&Self::app_key(app))
    }

    /// Whether `udid` is the chosen device's (none for no device).
    fn is_chosen(&self, udid: &str) -> bool {
        self.device.as_ref().map_or("", |d| d.udid.as_str()) == udid
    }

    fn app_key(app: &SignerAppReal) -> String {
        app.bundle_id.clone().unwrap_or_else(|| app.app.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(udid: &str, is_mac: bool) -> Device {
        Device {
            name: "Test".into(),
            udid: udid.into(),
            device_id: 1,
            usbmuxd_device: None,
            tunnel: None,
            is_mac,
            tablet: false,
        }
    }

    #[test]
    fn this_mac_shows_no_error() {
        assert!(
            UtilitiesScreen::new(Some(device("mac", true)))
                .status_message
                .is_none()
        );
    }

    #[test]
    fn another_devices_answers_are_ignored() {
        let mut screen = UtilitiesScreen::new(Some(device("ipad", false)));
        screen.loading = true;
        screen.trust_loading = true;
        let app = SignerAppReal::from_bundle_identifier(Some("com.example.one"));
        let _ = screen.update(Message::AppsLoaded("iphone".into(), Ok(vec![app.clone()])));
        let _ = screen.update(Message::PairResult("iphone".into(), Ok(())));
        let _ = screen.update(Message::InstallPairingResult(
            "iphone".into(),
            "com.example.one".into(),
            Ok(()),
        ));
        assert!(screen.installed_apps.is_empty() && screen.loading && screen.trust_loading);
        assert!(screen.status_message.is_none() && screen.app_status(&app).is_none());
        let _ = screen.update(Message::AppsLoaded("ipad".into(), Ok(vec![app])));
        assert_eq!(screen.installed_apps.len(), 1);
        assert!(!screen.loading);
    }

    #[test]
    fn no_device_ends_the_loading() {
        let mut screen = UtilitiesScreen::new(None);
        screen.loading = true;
        let _ = screen.update(Message::AppsLoaded(
            String::new(),
            Err("No device connected".into()),
        ));
        assert!(!screen.loading);
    }
}

use rust_i18n::t;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use plume_core::{
    AnisetteConfiguration, CertificateIdentity, MobileProvision, developer::DeveloperSession,
};
use plume_store::{AccountStore, RefreshDevice};
use plume_utils::{Bundle, Device, Signer, SignerMode, SignerOptions};

use crate::defaults::get_data_path;

pub type ConnectedDevices = Arc<Mutex<HashMap<String, Device>>>;

struct RefreshGuard {
    udid: String,
    tasks: Arc<Mutex<HashSet<String>>>,
}

impl Drop for RefreshGuard {
    fn drop(&mut self) {
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.remove(&self.udid);
            log::debug!("Released lock for device {}", self.udid);
        }
    }
}

/// After a failed refresh, how long before trying that app again; the wait doubles with each
/// failure in a row, up to `RETRY_MAX`.
const RETRY_AFTER: Duration = Duration::from_secs(30 * 60);
const RETRY_MAX: Duration = Duration::from_secs(6 * 60 * 60);
/// The least time between two notices about the same app.
const NOTICE_GAP: Duration = Duration::from_secs(12 * 60 * 60);
/// Through Tailscale: the longest a renewal may take (new profiles only), and with a re-sign.
const REMOTE_PROFILE_LIMIT: Duration = Duration::from_secs(5 * 60);
const REMOTE_RESIGN_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The error a refresh through Tailscale gives when the whole app would have to be sent and is
/// too big for the connection: not a failure, it waits for the cable or the same Wi-Fi.
const FULL_INSTALL: &str = "needs a full install";
/// The longest the reminder on the phone may take to move.
#[cfg(target_os = "macos")]
const REMINDER_LIMIT: Duration = Duration::from_secs(30);

pub struct RefreshDaemon {
    store_path: std::path::PathBuf,
    connected_devices: ConnectedDevices,
    active_tasks: Arc<Mutex<HashSet<String>>>,
    check_interval: Duration,
    /// Apps whose last refresh failed: when to try again, and the wait that was set.
    retry_at: Mutex<HashMap<PathBuf, (Instant, Duration)>>,
    /// When each app's last notice (failed, or about to run out) was shown.
    noticed_at: Mutex<HashMap<PathBuf, Instant>>,
    /// Held while an app is due and not renewed, with refresh from anywhere on (awake.rs).
    awake: Mutex<Option<crate::awake::KeepAwake>>,
    /// Apps too big to send through Tailscale: tried again only on the cable or the same Wi-Fi.
    local_only: Mutex<HashSet<PathBuf>>,
}

impl RefreshDaemon {
    pub fn new() -> Self {
        Self {
            store_path: get_data_path().join("accounts.json"),
            connected_devices: Arc::new(Mutex::new(HashMap::new())),
            active_tasks: Arc::new(Mutex::new(HashSet::new())),
            check_interval: Duration::from_secs(60 * 3), // Check every 3 minutes
            retry_at: Mutex::new(HashMap::new()),
            noticed_at: Mutex::new(HashMap::new()),
            awake: Mutex::new(None),
            local_only: Mutex::new(HashSet::new()),
        }
    }

    pub fn connected_devices(&self) -> ConnectedDevices {
        self.connected_devices.clone()
    }

    pub fn spawn(self) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();

            loop {
                let result = rt.block_on(self.check_and_refresh());
                self.hold_awake_if_due();
                if let Ok(store) = AccountStore::load_sync(&Some(self.store_path.clone())) {
                    rt.block_on(crate::remote::notice_keys(&store));
                }
                if let Err(e) = result {
                    log::error!("Refresh daemon error: {}", e);
                    notify_rust::Notification::new()
                        .summary("Sidelight")
                        .body(&format!("Failed to refresh: {}", e))
                        .show()
                        .ok();
                }

                thread::sleep(self.check_interval);
            }
        })
    }

    async fn check_and_refresh(&self) -> Result<(), String> {
        let store = AccountStore::load(&Some(self.store_path.clone()))
            .await
            .map_err(|e| format!("Failed to load account store: {}", e))?;

        let now = Utc::now();
        let remote_on = store.remote_refresh();
        // Phones reached through Tailscale in this pass (None: tried, not reached), each held as
        // being reached until the pass ends, so "Check now" leaves it alone.
        let mut reached: HashMap<String, Option<(Device, bool)>> = HashMap::new();
        let mut holding = Vec::new();

        for (udid, refresh_device) in store.refreshes() {
            for app in &refresh_device.apps {
                if app.scheduled_refresh <= now {
                    if self
                        .retry_at
                        .lock()
                        .unwrap()
                        .get(&app.path)
                        .is_some_and(|(t, _)| *t > Instant::now())
                    {
                        continue;
                    }

                    // We check for active tasks here to prevent the background loop
                    // from even starting a wait if a manual refresh is already running.
                    if self.is_busy(udid) {
                        log::info!(
                            "Device {} is already being processed. Skipping this app for now.",
                            udid
                        );
                        continue;
                    }

                    log::info!("App at {:?} needs refresh for device {}", app.path, udid);

                    let device = self
                        .connected_devices
                        .lock()
                        .ok()
                        .and_then(|devices| devices.get(udid).cloned());

                    // A phone that can't be reached counts as not connected.
                    let paired = crate::remote::setup::pairing_path(udid).exists();
                    let waits = self.local_only.lock().unwrap().contains(&app.path);
                    let way = route(
                        device.is_some(),
                        remote_on,
                        refresh_device.is_mac,
                        paired,
                        waits,
                    );
                    let reached_now = match (way, device) {
                        (Route::Local, Some(device)) => {
                            crate::remote::hub_lock().away.remove(udid);
                            self.local_only.lock().unwrap().remove(&app.path);
                            Some((device, None))
                        }
                        (Route::Remote, _) => {
                            if !reached.contains_key(udid) {
                                let r = match crate::remote::begin_reach(udid) {
                                    Some(held) => {
                                        holding.push(held);
                                        self.reach_remote(refresh_device).await
                                    }
                                    None => None, // "Check now" has it; the next pass tries
                                };
                                reached.insert(udid.clone(), r);
                            }
                            reached[udid]
                                .clone()
                                .map(|(device, direct)| (device, Some(direct)))
                        }
                        _ => None,
                    };
                    let Some((device, remote)) = reached_now else {
                        log::debug!(
                            "App at {:?} is due for refresh on {}, but no matching connected device was found. Retrying in {} seconds.",
                            app.path,
                            udid,
                            self.check_interval.as_secs()
                        );
                        self.warn_if_running_out(refresh_device, app, now, remote_on);
                        continue;
                    };

                    let result = match remote {
                        None => {
                            self.refresh_app(&store, refresh_device, app, &device, None)
                                .await
                        }
                        Some(direct) => tokio::time::timeout(
                            REMOTE_RESIGN_LIMIT,
                            self.refresh_app(&store, refresh_device, app, &device, Some(direct)),
                        )
                        .await
                        .unwrap_or_else(|_| {
                            Err("it took more than 30 minutes through Tailscale".into())
                        }),
                    };
                    match result {
                        Ok(()) => {
                            self.retry_at.lock().unwrap().remove(&app.path);
                        }
                        Err(e) if e == FULL_INSTALL => {
                            self.local_only.lock().unwrap().insert(app.path.clone());
                            self.notice(
                                &app.path,
                                &rust_i18n::t!(
                                    "remote_needs_full_install",
                                    app = app_name(app),
                                    phone = refresh_device.name
                                ),
                            );
                        }
                        Err(e) => {
                            log::error!("Error refreshing app: {}", e);
                            let wait = self
                                .retry_at
                                .lock()
                                .unwrap()
                                .get(&app.path)
                                .map_or(RETRY_AFTER, |(_, last)| (*last * 2).min(RETRY_MAX));
                            self.retry_at
                                .lock()
                                .unwrap()
                                .insert(app.path.clone(), (Instant::now() + wait, wait));
                            let minutes = wait.as_secs() / 60;
                            let again = if minutes < 60 {
                                format!("{minutes} minutes")
                            } else {
                                time_left(chrono::Duration::minutes(minutes as i64))
                            };
                            self.notice(
                                &app.path,
                                &format!(
                                    "Couldn't refresh {} on {}: {e}. Trying again in {again}.",
                                    app_name(app),
                                    refresh_device.name
                                ),
                            );
                        }
                    }
                } else {
                    // Refreshed, here or from the menu: a later failure starts afresh.
                    self.retry_at.lock().unwrap().remove(&app.path);
                    self.noticed_at.lock().unwrap().remove(&app.path);
                }
            }
        }

        Ok(())
    }

    /// Warns, now and then, when an app that's due has two days or less left and its device
    /// hasn't been in reach.
    fn warn_if_running_out(
        &self,
        refresh_device: &RefreshDevice,
        app: &plume_store::RefreshApp,
        now: DateTime<Utc>,
        remote_on: bool,
    ) {
        let left = runs_out(app) - now;
        if left > chrono::Duration::days(2) {
            return;
        }
        let device = &refresh_device.name;
        let state = if left <= chrono::Duration::zero() {
            "has run out and won't open until it's refreshed".to_string()
        } else {
            format!("stops opening in {}", time_left(left))
        };
        let reach = crate::remote::reach::reach_advice(refresh_device.is_mac, remote_on, device);
        self.notice(
            &app.path,
            &format!("{} on {device} {state}.{reach}", app_name(app)),
        );
    }

    /// Keeps the computer awake between passes while an app on a phone is due and not renewed,
    /// with refresh from anywhere on and the computer on mains power; lets it sleep otherwise.
    fn hold_awake_if_due(&self) {
        let store = AccountStore::load_sync(&Some(self.store_path.clone())).ok();
        let now = Utc::now();
        let remote_on = store.as_ref().is_some_and(|s| s.remote_refresh());
        let local_only = self.local_only.lock().unwrap().clone();
        let due = store.as_ref().is_some_and(|s| {
            s.refreshes().values().filter(|d| !d.is_mac).any(|d| {
                let paired = crate::remote::setup::pairing_path(&d.udid).exists();
                d.apps
                    .iter()
                    .any(|a| keeps_awake(a, now, paired, local_only.contains(&a.path)))
            })
        });
        let hold =
            crate::awake::should_hold(remote_on, due, remote_on && due && crate::awake::on_mains());
        let mut awake = self.awake.lock().unwrap_or_else(|e| e.into_inner());
        if hold && awake.is_none() {
            *awake = crate::awake::KeepAwake::hold();
        } else if !hold {
            awake.take();
        }
    }

    /// Tries to reach a phone through Tailscale; saves where it was found. One notice when it
    /// newly needs the cable (its pairing was refused).
    async fn reach_remote(&self, refresh_device: &RefreshDevice) -> Option<(Device, bool)> {
        use crate::remote::PhoneState;
        let udid = &refresh_device.udid;
        let before = crate::remote::hub_lock().phones.get(udid).cloned();
        match crate::remote::reach::reach(refresh_device).await {
            Ok((device, link, direct)) => {
                crate::remote::hub_lock().away.insert(udid.clone());
                let saved = crate::remote::reach::save_link(&self.store_path, udid, link);
                if let Err(e) = saved {
                    log::warn!(
                        "Couldn't save where {} was reached: {e}",
                        refresh_device.name
                    );
                }
                Some((device, direct))
            }
            Err(state) => {
                log::info!(
                    "Refresh from anywhere: {} not reached ({state:?})",
                    refresh_device.name
                );
                if state == PhoneState::NeedsCable && before != Some(PhoneState::NeedsCable) {
                    let text =
                        rust_i18n::t!("remote_needs_cable_notice", phone = refresh_device.name);
                    log::info!("Notice: {text}");
                    notify_rust::Notification::new()
                        .summary("Sidelight")
                        .body(&text)
                        .show()
                        .ok();
                }
                None
            }
        }
    }

    /// Shows a notification about an app, unless one was shown for it in the last `NOTICE_GAP`.
    fn notice(&self, app_path: &PathBuf, text: &str) {
        let mut noticed = self.noticed_at.lock().unwrap();
        if noticed
            .get(app_path)
            .is_some_and(|t| t.elapsed() < NOTICE_GAP)
        {
            return;
        }
        noticed.insert(app_path.clone(), Instant::now());
        log::info!("Notice: {text}");
        notify_rust::Notification::new()
            .summary("Sidelight")
            .body(text)
            .show()
            .ok();
    }

    fn is_busy(&self, udid: &str) -> bool {
        self.active_tasks
            .lock()
            .map(|t| t.contains(udid))
            .unwrap_or(false)
    }

    pub async fn refresh_app(
        &self,
        store: &AccountStore,
        refresh_device: &RefreshDevice,
        app: &plume_store::RefreshApp,
        device: &Device,
        // Some(direct) when the phone was reached through Tailscale.
        remote: Option<bool>,
    ) -> Result<(), String> {
        // Try to acquire the lock for this UDID.
        {
            let mut tasks = self
                .active_tasks
                .lock()
                .map_err(|_| "Failed to lock task registry")?;
            if tasks.contains(&device.udid) {
                log::warn!(
                    "Refresh already in progress for {}. Aborting duplicate.",
                    device.udid
                );
                return Ok(());
            }
            tasks.insert(device.udid.clone());
        }

        // lock is released when this function returns
        let _guard = RefreshGuard {
            udid: device.udid.clone(),
            tasks: self.active_tasks.clone(),
        };

        log::info!("Starting refresh for app at {:?}", app.path);

        // A retry after a failure starts quietly; its outcome still shows.
        if !self.retry_at.lock().unwrap().contains_key(&app.path) {
            notify_rust::Notification::new()
                .summary("Sidelight")
                .body(&format!(
                    "Started refreshing {} for {}",
                    app_name(app),
                    &refresh_device.name
                ))
                .show()
                .ok();
        }

        let account = store
            .get_account(&refresh_device.account)
            .ok_or_else(|| format!("Account {} not found", refresh_device.account))?;

        let session = DeveloperSession::new(
            account.adsid().clone(),
            account.xcode_gs_token().clone(),
            AnisetteConfiguration::default().set_configuration_path(get_data_path()),
        )
        .await
        .map_err(|e| format!("Failed to create session: {}", e))?;

        let teams_response = session
            .qh_list_teams()
            .await
            .map_err(|e| format!("Failed to list teams: {}", e))?;

        if teams_response.teams.is_empty() {
            return Err("No teams available for this account".to_string());
        }

        let team_id = if account.team_id().is_empty() {
            &teams_response.teams[0].team_id
        } else {
            account.team_id()
        };

        let identity_is_new = {
            let mut on_certificate_reset = crate::certificate_reset::confirm;
            let identity = CertificateIdentity::new_with_session(
                &session,
                get_data_path(),
                None,
                team_id,
                false,
                Some(&mut on_certificate_reset),
            )
            .await
            .map_err(|e| format!("Failed to create identity: {}", e))?;
            identity.new
        };
        // A new certificate: every app of the account on every device is still signed with the
        // old one, so each must be signed again, even if this renewal stops part way.
        if identity_is_new {
            let marked = AccountStore::load(&Some(self.store_path.clone()))
                .await
                .and_then(|mut s| s.mark_resign_owed_sync(&refresh_device.account));
            if let Err(e) = marked {
                log::error!(
                    "Couldn't note that {}'s apps need signing again: {e}",
                    refresh_device.account
                );
            }
        }
        let owed = identity_is_new || self.resign_owed(&refresh_device.udid, &app.path).await;

        // The version on the device, None if the app isn't there. A Mac always installs again.
        let installed = match app.bundle_id.as_deref() {
            Some(bundle_id) if !device.is_mac => device
                .installed_version(bundle_id)
                .await
                .map_err(|e| format!("Failed to check if app is installed: {}", e))?,
            _ => None,
        };

        let how = renewal(device.is_mac, owed, installed.is_some());

        // Renewed already by another computer: only the schedule moves.
        if how == Renewal::Profiles {
            let theirs = crate::remote::reach::profile_end_on_phone(device, &app.path).await;
            if crate::remote::reach::already_renewed(theirs, runs_out(app)) {
                let theirs = theirs.unwrap_or_else(Utc::now);
                log::info!(
                    "{:?} was renewed on the device already (to {theirs}); schedule only",
                    app.path
                );
                return self
                    .set_refresh_schedule(
                        &refresh_device.udid,
                        app,
                        theirs - chrono::Duration::days(DAYS_EARLY),
                        false,
                    )
                    .await;
            }
        }

        // Same certificate and the app still there: new profiles are enough, unless the device
        // refuses them. Otherwise the kept copy is signed and installed again.
        let quick = how == Renewal::Profiles;
        let refused = if quick {
            log::info!(
                "Certificate exists and app is installed, updating provisioning profiles..."
            );
            let profiles = self.update_provisioning_profiles(app, device, &session, team_id);
            match remote {
                None => profiles.await?,
                Some(_) => tokio::time::timeout(REMOTE_PROFILE_LIMIT, profiles)
                    .await
                    .map_err(|_| {
                        "new profiles took more than 5 minutes through Tailscale".to_string()
                    })??,
            }
        } else {
            None
        };
        if let Some(reason) = &refused {
            log::warn!(
                "New profile not taken ({reason}); signing {:?} again instead",
                app.path
            );
        }
        if !quick || refused.is_some() {
            // Never put the kept copy over a different version installed since.
            if let Some(on_device) = &installed {
                let kept = plume_utils::app_version(&app.path)
                    .map_err(|e| format!("Failed to read the kept copy: {}", e))?;
                if *on_device != kept {
                    return Err(format!(
                        "the device has {}, but the copy kept for refreshing is {}. Install it again with Auto Refresh ticked",
                        shown_version(on_device),
                        shown_version(&kept)
                    ));
                }
            }
            let max_send = remote.map(crate::remote::reach::send_limit);
            self.resign_and_reinstall(app, device, &session, team_id, max_send)
                .await
                .map_err(|e| match &refused {
                    Some(_) if e == FULL_INSTALL => e,
                    Some(reason) => format!("{reason}; signing it again also failed: {e}"),
                    None => e,
                })?;
        }

        self.update_refresh_schedule(&refresh_device.udid, app, !quick || refused.is_some())
            .await?;

        log::info!("Successfully refreshed app at {:?}", app.path);

        notify_rust::Notification::new()
            .summary("Sidelight")
            .body(&format!(
                "Successfully refreshed {} for {}",
                app_name(app),
                &refresh_device.name
            ))
            .show()
            .ok();

        Ok(())
    }

    async fn resign_and_reinstall(
        &self,
        app: &plume_store::RefreshApp,
        device: &Device,
        session: &DeveloperSession,
        team_id: &str,
        max_send: Option<u64>,
    ) -> Result<(), String> {
        let team_id_string = team_id.to_string();
        session
            .qh_ensure_device(&team_id_string, &device.name, &device.udid)
            .await
            .map_err(|e| format!("Failed to ensure device: {}", e))?;

        let bundle =
            Bundle::new(app.path.clone()).map_err(|e| format!("Failed to create bundle: {}", e))?;

        let options = SignerOptions {
            mode: SignerMode::Pem,
            ..Default::default()
        };

        let team_id_string = team_id.to_string();
        let mut on_certificate_reset = crate::certificate_reset::confirm;
        let signing_identity = CertificateIdentity::new_with_session(
            session,
            get_data_path(),
            None,
            &team_id_string,
            false,
            Some(&mut on_certificate_reset),
        )
        .await
        .map_err(|e| format!("Failed to create signing identity: {}", e))?;

        let mut signer = Signer::new(Some(signing_identity), options);

        if let Some(other) = signer
            .keep_installed_keychain(&bundle, device, team_id)
            .await
        {
            log::warn!(
                "{:?} is on the device from another team ({other})",
                app.path
            );
        }

        signer
            .register_bundle(&bundle, session, &team_id.to_string(), true)
            .await
            .map_err(|e| format!("Failed to register bundle: {}", e))?;

        signer
            .sign_bundle(&bundle)
            .await
            .map_err(|e| format!("Failed to sign bundle: {}", e))?;

        if !device.is_mac {
            // Sends only what the new signature changed, when this computer installed it last.
            device
                .install_app_update(
                    &app.path,
                    &crate::defaults::get_update_records_path(),
                    true,
                    max_send,
                    |_| async {},
                )
                .await
                .map_err(|e| match e {
                    plume_utils::Error::NeedsFullInstall(_) => FULL_INSTALL.to_string(),
                    e => format!("Failed to install app: {}", e),
                })?;
        } else {
            plume_utils::install_app_mac(&app.path)
                .await
                .map_err(|e| format!("Failed to install app on Mac: {}", e))?;
        }

        Ok(())
    }

    /// Fetches the app's new profiles and hands them to the device. `Ok(Some(reason))` when the
    /// device doesn't take one, so the app can be signed again instead.
    async fn update_provisioning_profiles(
        &self,
        app: &plume_store::RefreshApp,
        device: &Device,
        session: &DeveloperSession,
        team_id: &str,
    ) -> Result<Option<String>, String> {
        // Test switch, only in builds made with SIDELIGHT_TEST_SWITCHES set (docs/auto-refresh.md).
        if option_env!("SIDELIGHT_TEST_SWITCHES").is_some()
            && std::env::var_os("SIDELIGHT_TEST_REFUSE_PROFILE").is_some()
        {
            return Ok(Some("refused for a test".to_string()));
        }
        // A new profile only lists the devices on the team.
        session
            .qh_ensure_device(&team_id.to_string(), &device.name, &device.udid)
            .await
            .map_err(|e| format!("Failed to ensure device: {}", e))?;

        let bundle =
            Bundle::new(app.path.clone()).map_err(|e| format!("Failed to create bundle: {}", e))?;

        let options = SignerOptions {
            mode: SignerMode::Pem,
            ..Default::default()
        };

        let mut signer = Signer::new(None, options);

        signer
            .register_bundle(&bundle, session, &team_id.to_string(), true)
            .await
            .map_err(|e| format!("Failed to register bundle: {}", e))?;

        for provision in &signer.provisioning_files {
            if let Err(e) = device.install_profile(provision).await {
                return Ok(Some(format!("Failed to install profile: {}", e)));
            }
        }

        Ok(None)
    }

    /// True when the app's copy on the device still has to be signed again (`mark_resign_owed_sync`).
    async fn resign_owed(&self, udid: &str, app_path: &Path) -> bool {
        AccountStore::load(&Some(self.store_path.clone()))
            .await
            .is_ok_and(|s| {
                s.get_refresh_device(udid)
                    .and_then(|d| d.apps.iter().find(|a| a.path == app_path))
                    .is_some_and(|a| a.resign_owed)
            })
    }

    async fn update_refresh_schedule(
        &self,
        udid: &str,
        app: &plume_store::RefreshApp,
        resigned: bool,
    ) -> Result<(), String> {
        self.set_refresh_schedule(udid, app, refresh_time(&app.path)?, resigned)
            .await
    }

    /// Saves the app's next renewal; `resigned` when it was signed and installed again, which
    /// settles a re-sign owed.
    async fn set_refresh_schedule(
        &self,
        udid: &str,
        app: &plume_store::RefreshApp,
        scheduled_refresh: DateTime<Utc>,
        resigned: bool,
    ) -> Result<(), String> {
        // Read afresh: an install or Forget may have changed the list while this refresh ran.
        let mut store = AccountStore::load(&Some(self.store_path.clone()))
            .await
            .map_err(|e| format!("Failed to load account store: {}", e))?;
        let Some(mut updated_device) = store.get_refresh_device(udid).cloned() else {
            return Ok(());
        };
        if let Some(existing_app) = updated_device.apps.iter_mut().find(|a| a.path == app.path) {
            existing_app.scheduled_refresh = scheduled_refresh;
            if resigned {
                existing_app.resign_owed = false;
            }
            #[cfg(target_os = "macos")]
            let moved = match reminder_step(
                store.remote_refresh(),
                store.remind_on_phone(),
                updated_device.is_mac,
            ) {
                ReminderStep::Nothing => None,
                step => Some((
                    existing_app.clone(),
                    updated_device.name.clone(),
                    step == ReminderStep::Set,
                )),
            };
            store
                .add_or_update_refresh_device_sync(updated_device)
                .map_err(|e| format!("Failed to update refresh schedule: {}", e))?;
            // The reminder on the phone moves with the schedule (reminders.rs); never asks for
            // access here, where nobody may be at the computer.
            #[cfg(target_os = "macos")]
            if let Some((moved, phone, create)) = moved {
                let set = crate::reminders::set_reminder(&moved, &phone, create, false);
                match tokio::time::timeout(REMINDER_LIMIT, set).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => log::warn!("Reminder not moved: {e}"),
                    Err(_) => log::warn!("Reminder not moved: Reminders didn't answer within 30 s"),
                }
            }
        }

        log::info!("Next refresh scheduled for: {}", scheduled_refresh);

        Ok(())
    }
}

pub(crate) fn app_name(app: &plume_store::RefreshApp) -> &str {
    app.name.as_deref().unwrap_or("???")
}

/// How long before its profile ends an app is refreshed.
const DAYS_EARLY: i64 = 3;

/// When to refresh the app in folder `app`: `DAYS_EARLY` before its profile ends.
pub(crate) fn refresh_time(app: &Path) -> Result<DateTime<Utc>, String> {
    let provision = MobileProvision::load_with_path(&app.join("embedded.mobileprovision"))
        .map_err(|e| format!("Failed to load mobile provision: {}", e))?;
    let ends = provision
        .expiration_date()
        .to_xml_format()
        .parse::<DateTime<Utc>>()
        .unwrap_or_else(|_| Utc::now() + chrono::Duration::days(DAYS_EARLY + 1));
    Ok(ends - chrono::Duration::days(DAYS_EARLY))
}

/// "1.0 (build 7)" from `app_version`'s "7 1.0".
fn shown_version(version: &str) -> String {
    match version.split_once(' ') {
        Some((build, short)) => format!("{short} (build {build})"),
        None => format!("version {version}"),
    }
}

/// When an app stops opening.
pub(crate) fn runs_out(app: &plume_store::RefreshApp) -> DateTime<Utc> {
    app.scheduled_refresh + chrono::Duration::days(DAYS_EARLY)
}

/// How an app that's due is renewed.
#[derive(Debug, PartialEq)]
pub(crate) enum Renewal {
    /// New profiles for the copy already on the device.
    Profiles,
    /// The kept copy signed and installed again.
    Resign,
}

/// New profiles are enough only when the copy on the device is there and was signed with this
/// computer's current certificate (nothing owed); a Mac always installs again.
pub(crate) fn renewal(is_mac: bool, resign_owed: bool, installed: bool) -> Renewal {
    if !is_mac && !resign_owed && installed {
        Renewal::Profiles
    } else {
        Renewal::Resign
    }
}

/// Which way a pass tries a device with an app that's due.
#[derive(Debug, PartialEq)]
pub(crate) enum Route {
    /// The cable or the same Wi-Fi.
    Local,
    /// Tailscale.
    Remote,
    /// Not this pass.
    Wait,
}

/// The cable and the same Wi-Fi first; Tailscale only with the switch on, for a paired phone, and
/// never for an app too big to send that way (it waits for the cable or the same Wi-Fi).
pub(crate) fn route(
    connected: bool,
    remote_on: bool,
    is_mac: bool,
    paired: bool,
    waits_for_local: bool,
) -> Route {
    if connected {
        Route::Local
    } else if remote_on && !is_mac && paired && !waits_for_local {
        Route::Remote
    } else {
        Route::Wait
    }
}

/// What a renewal does to the app's reminder on the phone (Mac only).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, PartialEq)]
pub(crate) enum ReminderStep {
    Nothing,
    /// Moved if there is one; none made.
    MoveOnly,
    /// Moved, or made if missing.
    Set,
}

/// Reminders are made only with refresh from anywhere on; with it off, ones made earlier are still
/// moved, so none goes off for an app that was renewed.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn reminder_step(remote_on: bool, remind_on: bool, is_mac: bool) -> ReminderStep {
    match (remind_on && !is_mac, remote_on) {
        (false, _) => ReminderStep::Nothing,
        (true, true) => ReminderStep::Set,
        (true, false) => ReminderStep::MoveOnly,
    }
}

/// An app keeps the computer awake while it's due and hasn't run out, its phone is paired, and
/// it isn't waiting for the cable or the same Wi-Fi.
pub(crate) fn keeps_awake(
    app: &plume_store::RefreshApp,
    now: DateTime<Utc>,
    paired: bool,
    waits_for_local: bool,
) -> bool {
    paired && !waits_for_local && app.scheduled_refresh <= now && runs_out(app) > now
}

/// "3 days", "20 hours" or "less than an hour", in `lang`.
pub(crate) fn time_left_in(left: chrono::Duration, lang: &str) -> String {
    match left.num_hours() {
        h if h >= 48 => t!("time_days", locale = lang, count = (h + 12) / 24),
        h if h >= 2 => t!("time_hours", locale = lang, count = h),
        1 => t!("time_an_hour", locale = lang),
        _ => t!("time_under_an_hour", locale = lang),
    }
    .to_string()
}

/// For the notices, still in English.
pub(crate) fn time_left(left: chrono::Duration) -> String {
    time_left_in(left, "en")
}

pub fn spawn_refresh_daemon() -> (thread::JoinHandle<()>, ConnectedDevices) {
    let daemon = RefreshDaemon::new();
    let devices = daemon.connected_devices();
    let handle = daemon.spawn();
    (handle, devices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn new_profiles_only_when_the_installed_copy_has_todays_certificate() {
        // (is_mac, re-sign owed, installed)
        assert_eq!(renewal(false, false, true), Renewal::Profiles);
        assert_eq!(renewal(false, true, true), Renewal::Resign);
        assert_eq!(renewal(false, false, false), Renewal::Resign);
        assert_eq!(renewal(true, false, true), Renewal::Resign);
    }

    #[test]
    fn an_app_waiting_for_home_is_not_tried_through_tailscale() {
        // (connected here, switch on, is_mac, paired, waiting for the cable or the same Wi-Fi)
        assert_eq!(route(true, true, false, true, true), Route::Local);
        assert_eq!(route(true, false, false, false, false), Route::Local);
        assert_eq!(route(false, true, false, true, true), Route::Wait);
        assert_eq!(route(false, true, false, true, false), Route::Remote);
        assert_eq!(route(false, false, false, true, false), Route::Wait);
        assert_eq!(route(false, true, false, false, false), Route::Wait);
        assert_eq!(route(false, true, true, true, false), Route::Wait);
    }

    #[test]
    fn reminders_are_made_only_with_the_switch_on() {
        // (switch on, tick-box on, is_mac)
        assert_eq!(reminder_step(true, true, false), ReminderStep::Set);
        assert_eq!(reminder_step(false, true, false), ReminderStep::MoveOnly);
        assert_eq!(reminder_step(true, false, false), ReminderStep::Nothing);
        assert_eq!(reminder_step(true, true, true), ReminderStep::Nothing);
    }

    #[test]
    fn kept_awake_only_for_an_app_that_can_still_be_renewed_from_here() {
        let now = Utc.with_ymd_and_hms(2026, 12, 5, 12, 0, 0).unwrap();
        let app = |due_days_ago: i64| plume_store::RefreshApp {
            path: "/tmp/App.app".into(),
            name: None,
            bundle_id: None,
            scheduled_refresh: now - chrono::Duration::days(due_days_ago),
            resign_owed: false,
        };
        // (app, now, paired, waiting for the cable or the same Wi-Fi)
        assert!(keeps_awake(&app(1), now, true, false));
        assert!(!keeps_awake(&app(-1), now, true, false)); // not due yet
        assert!(!keeps_awake(&app(4), now, true, false)); // ran out a day ago
        assert!(!keeps_awake(&app(1), now, false, false)); // no pairing for its phone
        assert!(!keeps_awake(&app(1), now, true, true)); // waits for home
    }
}

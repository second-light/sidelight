use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use plume_core::Error;

use crate::{GsaAccount, RefreshDevice, RemoteLink};

fn yes() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AccountStore {
    selected_account: Option<String>,      // Email
    accounts: HashMap<String, GsaAccount>, // Email -> GsaAccount
    #[serde(default)]
    refreshes: HashMap<String, RefreshDevice>, // UDID -> RefreshDevice (apps?)
    #[serde(default)]
    locale: Option<String>, // None = system locale
    #[serde(default)]
    remote_refresh: bool, // Settings' "Refresh from anywhere"
    #[serde(default = "yes")]
    remind_on_phone: bool, // the reminder on the phone (Mac only)
    #[serde(default)]
    newer_pairing_files: bool, // Settings' "Give apps the newer pairing file"
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Default for AccountStore {
    fn default() -> Self {
        Self {
            selected_account: None,
            accounts: HashMap::new(),
            refreshes: HashMap::new(),
            locale: None,
            remote_refresh: false,
            remind_on_phone: true,
            newer_pairing_files: false,
            path: None,
        }
    }
}

impl AccountStore {
    pub async fn load(path: &Option<PathBuf>) -> Result<Self, Error> {
        if let Some(path) = path {
            let mut settings = if !path.exists() {
                Self::default()
            } else {
                let contents = tokio::fs::read_to_string(path).await?;
                serde_json::from_str(&contents)?
            };
            settings.path = Some(path.clone());
            Ok(settings)
        } else {
            Ok(Self::default())
        }
    }

    pub fn load_sync(path: &Option<PathBuf>) -> Result<Self, Error> {
        if let Some(path) = path {
            let mut settings = if !path.exists() {
                Self::default()
            } else {
                let contents = std::fs::read_to_string(path)?;
                serde_json::from_str(&contents)?
            };
            settings.path = Some(path.clone());
            Ok(settings)
        } else {
            Ok(Self::default())
        }
    }

    pub async fn save(&self) -> Result<(), Error> {
        if let Some(path) = &self.path {
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }

            tokio::fs::write(path, serde_json::to_string_pretty(self)?).await?;
        }
        Ok(())
    }

    pub fn save_sync(&self) -> Result<(), Error> {
        if let Some(path) = &self.path {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }

            std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        }
        Ok(())
    }

    pub fn accounts(&self) -> &HashMap<String, GsaAccount> {
        &self.accounts
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.path.clone()
    }

    pub fn get_account(&self, email: &str) -> Option<&GsaAccount> {
        self.accounts.get(email)
    }

    pub async fn accounts_add(&mut self, account: GsaAccount) -> Result<(), Error> {
        let email = account.email().clone();
        self.accounts.insert(email.clone(), account);
        self.selected_account = Some(email);
        self.save().await
    }

    pub fn accounts_add_sync(&mut self, account: GsaAccount) -> Result<(), Error> {
        let email = account.email().clone();
        self.accounts.insert(email.clone(), account);
        self.selected_account = Some(email);
        self.save_sync()
    }

    pub async fn accounts_remove(&mut self, email: &str) -> Result<(), Error> {
        self.accounts.remove(email);
        if self.selected_account.as_ref() == Some(&email.to_string()) {
            self.selected_account = None;
        }
        self.save().await
    }

    pub fn accounts_remove_sync(&mut self, email: &str) -> Result<(), Error> {
        self.accounts.remove(email);
        if self.selected_account.as_ref() == Some(&email.to_string()) {
            self.selected_account = None;
        }
        self.save_sync()
    }

    pub async fn account_select(&mut self, email: &str) -> Result<(), Error> {
        if self.accounts.contains_key(email) {
            self.selected_account = Some(email.to_string());
            self.save().await
        } else {
            Err(Error::Parse) // we need better errors
        }
    }

    pub fn account_select_sync(&mut self, email: &str) -> Result<(), Error> {
        if self.accounts.contains_key(email) {
            self.selected_account = Some(email.to_string());
            self.save_sync()
        } else {
            Err(Error::Parse) // we need better errors
        }
    }

    pub fn selected_account(&self) -> Option<&GsaAccount> {
        if let Some(email) = &self.selected_account {
            self.accounts.get(email)
        } else {
            None
        }
    }

    pub fn locale(&self) -> Option<&str> {
        self.locale.as_deref()
    }

    pub fn set_locale_sync(&mut self, locale: Option<String>) -> Result<(), Error> {
        self.locale = locale;
        self.save_sync()
    }

    pub async fn accounts_add_from_session(
        &mut self,
        email: String,
        account: plume_core::auth::Account,
    ) -> Result<(), Error> {
        let first_name = account.get_name().0;
        let s = plume_core::developer::DeveloperSession::using_account(account).await?;
        let teams_response = s.qh_list_teams().await?;
        s.keep_route().await;
        let adsid = s.adsid().clone();
        let xcode_gs_token = s.xcode_gs_token().clone();

        let team_id = if teams_response.teams.is_empty() {
            "".to_string()
        } else {
            teams_response.teams[0].team_id.clone()
        };

        let account = GsaAccount::new(email, first_name, adsid, xcode_gs_token, team_id);

        self.accounts_add(account).await?;

        Ok(())
    }

    pub async fn update_account_team(&mut self, email: &str, team_id: String) -> Result<(), Error> {
        if let Some(account) = self.accounts.get_mut(email) {
            account.set_team_id(team_id);
            self.save().await
        } else {
            Err(Error::Parse)
        }
    }

    pub fn update_account_team_sync(&mut self, email: &str, team_id: String) -> Result<(), Error> {
        if let Some(account) = self.accounts.get_mut(email) {
            account.set_team_id(team_id);
            self.save_sync()
        } else {
            Err(Error::Parse)
        }
    }

    pub fn refreshes(&self) -> &HashMap<String, RefreshDevice> {
        &self.refreshes
    }

    pub fn get_refresh_device(&self, udid: &str) -> Option<&RefreshDevice> {
        self.refreshes.get(udid)
    }

    pub async fn add_or_update_refresh_device(
        &mut self,
        device: RefreshDevice,
    ) -> Result<(), Error> {
        self.refreshes.insert(device.udid.clone(), device);
        self.save().await
    }

    pub fn add_or_update_refresh_device_sync(
        &mut self,
        device: RefreshDevice,
    ) -> Result<(), Error> {
        self.refreshes.insert(device.udid.clone(), device);
        self.save_sync()
    }

    pub async fn remove_refresh_device(&mut self, udid: &str) -> Result<(), Error> {
        self.refreshes.remove(udid);
        self.save().await
    }

    pub fn remove_refresh_device_sync(&mut self, udid: &str) -> Result<(), Error> {
        self.refreshes.remove(udid);
        self.save_sync()
    }

    pub fn remote_refresh(&self) -> bool {
        self.remote_refresh
    }

    pub fn set_remote_refresh_sync(&mut self, on: bool) -> Result<(), Error> {
        self.remote_refresh = on;
        self.save_sync()
    }

    pub fn remind_on_phone(&self) -> bool {
        self.remind_on_phone
    }

    pub fn set_remind_on_phone_sync(&mut self, on: bool) -> Result<(), Error> {
        self.remind_on_phone = on;
        self.save_sync()
    }

    pub fn newer_pairing_files(&self) -> bool {
        self.newer_pairing_files
    }

    pub fn set_newer_pairing_files_sync(&mut self, on: bool) -> Result<(), Error> {
        self.newer_pairing_files = on;
        self.save_sync()
    }

    /// After a new certificate: every app of the account must be signed and installed again.
    pub fn mark_resign_owed_sync(&mut self, account: &str) -> Result<(), Error> {
        for device in self.refreshes.values_mut().filter(|d| d.account == account) {
            for app in &mut device.apps {
                app.resign_owed = true;
            }
        }
        self.save_sync()
    }

    /// Nothing happens for a phone not in the refresh list.
    pub fn set_remote_link_sync(&mut self, udid: &str, link: RemoteLink) -> Result<(), Error> {
        match self.refreshes.get_mut(udid) {
            Some(device) => {
                device.remote = link;
                self.save_sync()
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RemoteLink;
    use chrono::{TimeZone, Utc};

    // A device and its app as Impactor 2.7.3 wrote them: no `remote`, no `remote_refresh`.
    const OLD_FILE: &str = r#"{
      "selected_account": null,
      "accounts": {},
      "refreshes": {
        "U1": {
          "udid": "U1", "name": "My iPad", "account": "a@example.com", "is_mac": false,
          "apps": [{ "path": "/tmp/App.app", "name": "App", "bundle_id": "com.x",
                     "scheduled_refresh": "2026-12-09T09:00:00Z" }]
        }
      },
      "locale": null
    }"#;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("plume_store_test_{}_{name}.json", std::process::id()))
    }

    #[test]
    fn old_file_loads() {
        let store: AccountStore = serde_json::from_str(OLD_FILE).unwrap();
        assert!(!store.remote_refresh());
        assert!(store.remind_on_phone());
        assert!(!store.newer_pairing_files());
        let device = store.get_refresh_device("U1").unwrap();
        assert_eq!(device.remote, RemoteLink::default());
        assert_eq!(device.apps.len(), 1);
    }

    #[test]
    fn fresh_store_reminds_on_phone() {
        let store = AccountStore::load_sync(&Some(scratch("never_written"))).unwrap();
        assert!(store.remind_on_phone());
        assert!(!store.remote_refresh());
    }

    #[test]
    fn new_file_round_trips() {
        let path = scratch("round_trip");
        let mut store: AccountStore = serde_json::from_str(OLD_FILE).unwrap();
        store.path = Some(path.clone());
        let link = RemoteLink {
            address: Some("100.64.0.9".parse().unwrap()),
            name: Some("ipad148-1".into()),
            port: Some(49170),
            last_reached: Some(Utc.with_ymd_and_hms(2026, 12, 5, 6, 0, 0).unwrap()),
            typed_name: Some("Home-iPad".into()),
        };
        store.set_remote_refresh_sync(true).unwrap();
        store.set_remind_on_phone_sync(false).unwrap();
        store.set_newer_pairing_files_sync(true).unwrap();
        store.set_remote_link_sync("U1", link.clone()).unwrap();
        store.set_remote_link_sync("unknown", link.clone()).unwrap();

        let loaded = AccountStore::load_sync(&Some(path.clone())).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(loaded.remote_refresh());
        assert!(!loaded.remind_on_phone());
        assert!(loaded.newer_pairing_files());
        assert_eq!(loaded.get_refresh_device("U1").unwrap().remote, link);
        assert!(loaded.get_refresh_device("unknown").is_none());
    }

    #[test]
    fn a_new_certificate_marks_every_app_of_its_account() {
        let path = scratch("resign_owed");
        let mut store: AccountStore = serde_json::from_str(OLD_FILE).unwrap();
        store.path = Some(path.clone());
        assert!(!store.get_refresh_device("U1").unwrap().apps[0].resign_owed);
        let mut other = store.get_refresh_device("U1").unwrap().clone();
        other.udid = "U2".into();
        other.account = "b@example.com".into();
        store.refreshes.insert("U2".into(), other);

        store.mark_resign_owed_sync("a@example.com").unwrap();

        let loaded = AccountStore::load_sync(&Some(path.clone())).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(loaded.get_refresh_device("U1").unwrap().apps[0].resign_owed);
        assert!(!loaded.get_refresh_device("U2").unwrap().apps[0].resign_owed);
    }

    #[test]
    fn older_reader_reads_new_file() {
        // RefreshDevice and AccountStore's refresh list as 2.7.3 declares them.
        #[derive(Deserialize)]
        struct OldApp {
            #[allow(dead_code)]
            path: PathBuf,
            #[serde(default)]
            bundle_id: Option<String>,
            #[allow(dead_code)]
            scheduled_refresh: chrono::DateTime<Utc>,
        }
        #[derive(Deserialize)]
        struct OldDevice {
            udid: String,
            apps: Vec<OldApp>,
            #[allow(dead_code)]
            is_mac: bool,
        }
        #[derive(Deserialize)]
        struct OldStore {
            #[serde(default)]
            refreshes: HashMap<String, OldDevice>,
        }
        let mut store: AccountStore = serde_json::from_str(OLD_FILE).unwrap();
        store.remote_refresh = true;
        let mut device = store.get_refresh_device("U1").unwrap().clone();
        device.remote.address = Some("100.64.0.9".parse().unwrap());
        device.apps[0].resign_owed = true;
        store.refreshes.insert("U1".into(), device);
        let json = serde_json::to_string_pretty(&store).unwrap();

        let old: OldStore = serde_json::from_str(&json).unwrap();
        let old_device = &old.refreshes["U1"];
        assert_eq!(old_device.udid, "U1");
        assert_eq!(old_device.apps.len(), 1);
        assert_eq!(old_device.apps[0].bundle_id.as_deref(), Some("com.x"));
    }
}

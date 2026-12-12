//! Auto Refresh's list: each phone's apps, as Sidelight's own signed copies.

use std::net::IpAddr;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Fields are written in this order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshDevice {
    pub udid: String,
    pub name: String,
    pub account: String, // the account's email
    pub apps: Vec<RefreshApp>,
    pub is_mac: bool,
    /// How refresh from anywhere last reached it.
    #[serde(default)]
    pub remote: RemoteLink,
    /// An Apple TV, reached on this computer's network only (`sidelight_utils::apple_tv`); left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apple_tv: bool,
}

impl RefreshDevice {
    /// Whether refresh from anywhere reaches it through Tailscale: an iPhone or iPad, not a Mac or an Apple TV.
    pub fn through_tailscale(&self) -> bool {
        !self.is_mac && !self.apple_tv
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)] // also fills a short array, which a missing `Option` alone doesn't
pub struct RemoteLink {
    pub address: Option<IpAddr>,
    pub name: Option<String>,
    pub port: Option<u16>,
    pub last_reached: Option<DateTime<Utc>>,
    pub typed_name: Option<String>, // for a phone not found
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshApp {
    pub path: PathBuf,
    pub name: Option<String>,
    pub bundle_id: Option<String>,
    /// `DAYS_EARLY` before the profile ends.
    pub scheduled_refresh: DateTime<Utc>,
    /// After a new certificate: sign again, not only new profiles.
    #[serde(default)]
    pub resign_owed: bool,
}

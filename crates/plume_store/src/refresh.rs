use std::net::IpAddr;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RefreshDevice {
    pub udid: String,          // Device UDID
    pub name: String,          // Device name
    pub account: String,       // Email
    pub apps: Vec<RefreshApp>, // Device apps to refresh
    pub is_mac: bool,          // m1 sideloading
    #[serde(default)]
    pub remote: RemoteLink, // refresh from anywhere (Tailscale); empty until the phone is first reached
}

// How refresh from anywhere last reached a phone. Optional fields, so older files load.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct RemoteLink {
    #[serde(default)]
    pub address: Option<IpAddr>, // its Tailscale address
    #[serde(default)]
    pub name: Option<String>, // its Tailscale name when found
    #[serde(default)]
    pub port: Option<u16>, // the RemotePairing door that last answered
    #[serde(default)]
    pub last_reached: Option<DateTime<Utc>>,
    #[serde(default)]
    pub typed_name: Option<String>, // a name or address the user typed for a phone not found
}

// custom entitlements not supported
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RefreshApp {
    pub path: PathBuf,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub bundle_id: Option<String>,
    pub scheduled_refresh: DateTime<Utc>, // when to refresh: a few days (`DAYS_EARLY` in refresh.rs) before expiration
    #[serde(default)]
    pub resign_owed: bool, // a new certificate was made since this copy was installed: sign it again, never only new profiles
}

// to support autorefreshing of apps we need to store a modified copy of the app first
// MISAGENT:
//   for this, we can just reregister the bundle and collect the provisioning profiles,
//
// MANUAL (CERTIFICATE REVOKED):
//   we have a modified copy of the app already, we can just resign and register the bundle and attempt to install it

// TODO: replace substrate with ellekit
// TODO: maybe some 26.0 macho fixes.

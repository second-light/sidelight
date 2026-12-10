use std::path::{Path, PathBuf};

use plist::{Date, Dictionary, Value};

use super::MachO;
use crate::Error;

const TEAM_ID: &str = "com.apple.developer.team-identifier";
const KEYCHAIN_GROUPS: &str = "keychain-access-groups";

/// A provisioning profile: Apple's signed plist that lets apps of an App ID run on the listed devices.
#[derive(Clone)]
pub struct MobileProvision {
    pub data: Vec<u8>,
    entitlements: Dictionary,
    expiration_date: Date,
}

impl MobileProvision {
    pub fn load_with_path<P: AsRef<Path>>(path: P) -> Result<Self, Error> {
        Self::load_with_bytes(std::fs::read(path)?)
    }

    pub fn load_with_bytes(data: Vec<u8>) -> Result<Self, Error> {
        let plist = Value::from_reader_xml(signed_plist(&data)?)?;
        let field = |key| plist.as_dictionary()?.get(key);
        let entitlements = field("Entitlements").and_then(Value::as_dictionary);
        let expiration_date = field("ExpirationDate").and_then(Value::as_date);
        let (Some(entitlements), Some(expiration_date)) = (entitlements, expiration_date) else {
            return Err(Error::ProvisioningEntitlementsUnknown);
        };
        Ok(Self {
            entitlements: entitlements.clone(),
            expiration_date,
            data,
        })
    }

    pub fn entitlements(&self) -> &Dictionary {
        &self.entitlements
    }

    pub fn expiration_date(&self) -> &Date {
        &self.expiration_date
    }

    pub fn entitlements_as_bytes(&self) -> Result<Vec<u8>, Error> {
        let mut xml = Vec::new();
        Value::Dictionary(self.entitlements.clone()).to_writer_xml(&mut xml)?;
        Ok(xml)
    }

    /// The App ID the profile is for, without its team's prefix.
    pub fn bundle_id(&self) -> Option<String> {
        let app_id = self
            .entitlements
            .get("application-identifier")?
            .as_string()?;
        Some(without_team(app_id).unwrap_or(app_id).to_owned())
    }

    fn team_id(&self) -> Option<&str> {
        self.entitlements.get(TEAM_ID).and_then(Value::as_string)
    }

    /// Fits the profile's entitlements to the app at `binary_path`: its wildcards become `new_application_id`, and
    /// the program's own keychain groups replace the profile's, moved to the profile's team.
    pub fn merge_entitlements(
        &mut self,
        binary_path: PathBuf,
        new_application_id: &str,
    ) -> Result<(), Error> {
        let program = MachO::new(&binary_path)?;
        let wanted = program
            .entitlements()
            .as_ref()
            .ok_or(Error::ProvisioningEntitlementsUnknown)?;
        let team = self.team_id().map(str::to_owned);

        for value in self.entitlements.values_mut() {
            fill_wildcards(value, new_application_id);
        }
        if let Some(Value::Array(groups)) = wanted.get(KEYCHAIN_GROUPS) {
            self.entitlements
                .insert(KEYCHAIN_GROUPS.to_string(), Value::Array(groups.clone()));
        }
        if let Some(Value::Array(groups)) = self.entitlements.get_mut(KEYCHAIN_GROUPS) {
            // A group must start with a team's ID (others, such as com.apple.token, are refused).
            groups.retain(|g| g.as_string().and_then(without_team).is_some());
            if let Some(team) = &team {
                for group in groups.iter_mut() {
                    if let Value::String(name) = group
                        && let Some(rest) = without_team(name)
                    {
                        *name = format!("{team}.{rest}");
                    }
                }
            }
        }
        Ok(())
    }

    /// Puts `groups` (only this team's) first in keychain-access-groups, so the app still reads what an earlier
    /// install of it kept in the keychain; the first group is where it writes.
    pub fn keep_keychain_groups(&mut self, groups: &[String]) {
        let Some(prefix) = self.team_id().map(|team| format!("{team}.")) else {
            return;
        };
        let mut kept: Vec<Value> = groups
            .iter()
            .filter(|g| g.starts_with(&prefix))
            .map(|g| Value::String(g.clone()))
            .collect();
        if kept.is_empty() {
            return;
        }
        if let Some(Value::Array(current)) = self.entitlements.get(KEYCHAIN_GROUPS) {
            for group in current {
                if !kept.contains(group) {
                    kept.push(group.clone());
                }
            }
        }
        self.entitlements
            .insert(KEYCHAIN_GROUPS.to_string(), Value::Array(kept));
    }
}

/// The plist inside the profile's signature, from the first `<plist` to the last `</plist>`.
fn signed_plist(data: &[u8]) -> Result<&[u8], Error> {
    const OPEN: &[u8] = b"<plist";
    const CLOSE: &[u8] = b"</plist>";
    let start = data.windows(OPEN.len()).position(|w| w == OPEN);
    let end = data.windows(CLOSE.len()).rposition(|w| w == CLOSE);
    match (start, end) {
        (Some(start), Some(end)) => data
            .get(start..end + CLOSE.len())
            .ok_or(Error::ProvisioningEntitlementsUnknown),
        _ => Err(Error::ProvisioningEntitlementsUnknown),
    }
}

/// What follows a team's prefix (ten capital letters or digits, and a dot), if `id` has one.
fn without_team(id: &str) -> Option<&str> {
    let (team, rest) = id.split_at_checked(10)?;
    let rest = rest.strip_prefix('.')?;
    team.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        .then_some(rest)
}

fn fill_wildcards(value: &mut Value, app_id: &str) {
    match value {
        Value::String(s) => *s = s.replace('*', app_id),
        Value::Array(items) => items.iter_mut().for_each(|v| fill_wildcards(v, app_id)),
        Value::Dictionary(dict) => dict.values_mut().for_each(|v| fill_wildcards(v, app_id)),
        _ => {}
    }
}

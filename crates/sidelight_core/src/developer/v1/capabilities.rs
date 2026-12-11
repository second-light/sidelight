//! The capabilities an App ID can have, and turning on those an app's entitlements need.

use std::collections::HashSet;

use plist::Dictionary;
use serde::Deserialize;
use serde_json::json;

use crate::Error;
use crate::developer::DeveloperSession;
use crate::developer::session::Method;

/// Capabilities a free account can't have: asking for one would fail the whole request.
const NOT_FOR_FREE_ACCOUNTS: [&str; 9] = [
    "AUTOFILL_CREDENTIAL_PROVIDER",
    "APPLE_ID_AUTH",
    "NETWORK_SLICING",
    "MERCHANT_ACCESSIBILITY_CONTROL",
    "ICLOUD",
    "ICLOUD_EXTENDED_SHARE_ACCESS",
    "IN_APP_PURCHASE",
    "JOURNALING_SUGGESTIONS",
    "MDM_MANAGED_ASSOCIATED_DOMAINS",
];

impl DeveloperSession {
    /// Those for iOS apps.
    pub async fn v1_list_capabilities(&self, team: &str) -> Result<CapabilitiesResponse, Error> {
        let body = json!({"teamId": team, "urlEncodedQueryParams": "filter[platform]=IOS"});
        self.v1("capabilities", body, Method::Get).await
    }

    /// Sets the App ID's capabilities to those that give any of these entitlements, leaving out those a free account
    /// can't have.
    pub async fn v1_request_capabilities_for_entitlements(
        &self,
        team: &str,
        identifier: &str,
        entitlements: &Dictionary,
    ) -> Result<(), Error> {
        let wanted: HashSet<&str> = entitlements.keys().map(String::as_str).collect();
        let gives_one = |capability: &Capability| {
            let keys = capability.attributes.entitlements.iter().flatten();
            keys.into_iter()
                .any(|entitlement| wanted.contains(entitlement.profile_key.as_str()))
        };
        let capabilities = self.v1_list_capabilities(team).await?.data.into_iter();
        let capabilities = capabilities
            .filter(|c| !NOT_FOR_FREE_ACCOUNTS.contains(&c.id.as_str()) && gives_one(c));
        self.v1_update_app_id(team, identifier, capabilities.map(|c| c.id).collect())
            .await?;
        Ok(())
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitiesResponse {
    pub data: Vec<Capability>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub id: String,
    pub attributes: CapabilityAttributes,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityAttributes {
    pub entitlements: Option<Vec<CapabilityEntitlement>>,
    pub supports_wildcard: bool,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityEntitlement {
    pub profile_key: String,
}

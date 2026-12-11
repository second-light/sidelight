//! The team's App IDs ("bundle IDs" here), and the capabilities turned on for one.

use serde::Deserialize;
use serde_json::json;

use crate::Error;
use crate::developer::DeveloperSession;
use crate::developer::session::Method;

impl DeveloperSession {
    /// Up to 1,000 of them, or only those with this identifier.
    pub async fn v1_list_app_ids(
        &self,
        team: &str,
        identifier: Option<&str>,
    ) -> Result<AppIDsResponse, Error> {
        let mut query = String::from("limit=1000");
        if let Some(identifier) = identifier {
            query += &format!("&filter[identifier]={identifier}");
        }
        self.v1(
            "bundleIds",
            json!({"teamId": team, "urlEncodedQueryParams": query}),
            Method::Get,
        )
        .await
    }

    pub async fn v1_get_app_id(
        &self,
        team: &str,
        identifier: &str,
    ) -> Result<Option<AppID>, Error> {
        let app_ids = self.v1_list_app_ids(team, Some(identifier)).await?.data;
        Ok(app_ids
            .into_iter()
            .find(|app_id| app_id.attributes.identifier == identifier))
    }

    /// Turns on these capabilities (by their IDs, as "PUSH_NOTIFICATIONS") for the App ID, and no others.
    pub async fn v1_update_app_id(
        &self,
        team: &str,
        identifier: &str,
        capabilities: Vec<String>,
    ) -> Result<AppIDResponse, Error> {
        let app_id = self
            .v1_get_app_id(team, identifier)
            .await?
            .ok_or(Error::DeveloperSessionRequestFailed)?;
        let capabilities: Vec<_> = capabilities
            .into_iter()
            .map(|id| {
                json!({
                    "type": "bundleIdCapabilities",
                    "attributes": {"enabled": true, "settings": []},
                    "relationships": {"capability": {"data": {"type": "capabilities", "id": id}}}
                })
            })
            .collect();
        let attributes = &app_id.attributes;
        let body = json!({
            "data": {
                "type": "bundleIds",
                "id": app_id.id,
                "attributes": {
                    "identifier": attributes.identifier,
                    "seedId": attributes.seed_id,
                    "teamId": team,
                    "name": attributes.name,
                    "wildcard": attributes.wildcard,
                },
                "relationships": {"bundleIdCapabilities": {"data": capabilities}}
            }
        });
        self.v1(&format!("bundleIds/{}", app_id.id), body, Method::Patch)
            .await
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppIDsResponse {
    pub data: Vec<AppID>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppIDResponse {
    pub data: AppID,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppID {
    pub id: String,
    pub attributes: AppIDAttributes,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppIDAttributes {
    pub identifier: String,
    pub seed_id: String,
    pub has_exclusive_managed_capabilities: bool,
    pub name: String,
    pub bundle_type: String,
    pub wildcard: bool,
}

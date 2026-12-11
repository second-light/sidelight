//! The team's App IDs.

use plist::Integer;
use serde::Deserialize;

use super::QHResponseMeta;
use crate::Error;
use crate::developer::{DeveloperSession, letters_only};

impl DeveloperSession {
    pub async fn qh_list_app_ids(&self, team_id: &str) -> Result<AppIDsResponse, Error> {
        self.qh("ios/listAppIds", &[("teamId", team_id.into())])
            .await
    }

    pub async fn qh_add_app_id(
        &self,
        team_id: &str,
        name: &str,
        identifier: &str,
    ) -> Result<AppIDResponse, Error> {
        let fields = [
            ("teamId", team_id.into()),
            ("name", letters_only(name).into()),
            ("identifier", identifier.into()),
        ];
        self.qh("ios/addAppId", &fields).await
    }

    /// The App ID for this bundle identifier.
    pub async fn qh_get_app_id(
        &self,
        team_id: &str,
        identifier: &str,
    ) -> Result<Option<AppID>, Error> {
        Ok(self
            .qh_list_app_ids(team_id)
            .await?
            .app_ids
            .into_iter()
            .find(|app_id| app_id.identifier == identifier))
    }

    /// The App ID, registered first if the team hasn't one.
    pub async fn qh_ensure_app_id(
        &self,
        team_id: &str,
        name: &str,
        identifier: &str,
    ) -> Result<AppID, Error> {
        match self.qh_get_app_id(team_id, identifier).await? {
            Some(app_id) => Ok(app_id),
            None => Ok(self.qh_add_app_id(team_id, name, identifier).await?.app_id),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppIDsResponse {
    pub app_ids: Vec<AppID>,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppIDResponse {
    pub app_id: AppID,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppID {
    pub app_id_id: String,
    pub name: String,
    pub app_id_platform: String,
    pub prefix: String,
    pub identifier: String,
    pub is_wild_card: bool,
    pub is_duplicate: bool,
    pub features: Features,
    pub enabled_features: Option<Vec<String>>,
    pub is_dev_push_enabled: bool,
    pub is_prod_push_enabled: bool,
    pub associated_application_groups_count: Option<Integer>,
    pub associated_cloud_containers_count: Option<Integer>,
    pub associated_identifiers_count: Option<Integer>,
}

/// Some of the App ID's capabilities, as the QH services list them.
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    pub push: bool,
    pub i_cloud: bool,
    pub in_app_purchase: bool,
    pub game_center: bool,
    pub passbook: bool,
    pub data_protection: String,
    pub home_kit: bool,
    pub cloud_kit_version: Integer,
}

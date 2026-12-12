//! The team's provisioning profile for an App ID, made by Apple when asked for.

use plist::{Data, Date};
use serde::Deserialize;

use super::{Platform, QHResponseMeta};
use crate::Error;
use crate::developer::DeveloperSession;

impl DeveloperSession {
    pub async fn qh_get_profile(
        &self,
        team_id: &str,
        app_id_id: &str,
        platform: Platform,
    ) -> Result<ProfilesResponse, Error> {
        let mut fields = vec![("teamId", team_id.into()), ("appIdId", app_id_id.into())];
        fields.extend(platform.fields());
        self.qh("ios/downloadTeamProvisioningProfile", &fields)
            .await
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesResponse {
    pub provisioning_profile: Profile,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub provisioning_profile_id: String,
    pub name: String,
    pub status: String,
    #[serde(rename = "type")]
    pub _type: String,
    pub distribution_method: String,
    pub pro_pro_platorm: Option<String>,
    #[serde(rename = "UUID")]
    pub uuid: String,
    pub date_expire: Date,
    pub managing_app: Option<String>,
    pub app_id_id: String,
    pub encoded_profile: Data,
    pub filename: String,
    pub is_template_profile: bool,
    pub is_team_profile: bool,
    pub is_free_provisioning_profile: Option<bool>,
}

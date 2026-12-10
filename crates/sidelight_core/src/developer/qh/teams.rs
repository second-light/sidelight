//! The account's teams.

use plist::{Date, Integer};
use serde::Deserialize;

use super::QHResponseMeta;
use crate::Error;
use crate::developer::DeveloperSession;

impl DeveloperSession {
    pub async fn qh_list_teams(&self) -> Result<TeamsResponse, Error> {
        self.qh("listTeams", &[]).await
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TeamsResponse {
    pub teams: Vec<Team>,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub status: String,
    pub name: String,
    pub team_id: String,
    #[serde(rename = "type")]
    pub _type: String,
    pub team_agent: Option<TeamMember>,
    pub memberships: Vec<Membership>,
    pub current_team_member: TeamMember,
    pub date_created: Option<Date>,
    pub xcode_free_only: bool,
    pub team_provisioning_settings: Option<TeamProvisionSettings>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Membership {
    pub membership_id: String,
    pub membership_product_id: String,
    pub status: String,
    pub in_ios_reset_window: Option<bool>,
    pub in_renewal_window: bool,
    pub date_start: Option<Date>,
    pub platform: String,
    pub delete_devices_on_expiry: bool,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TeamMember {
    pub team_member_id: String,
    pub person_id: Integer,
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    pub developer_status: Option<String>,
    pub roles: Option<Vec<String>>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TeamProvisionSettings {
    pub can_developer_role_register_devices: bool,
    pub can_developer_role_add_app_ids: bool,
    pub can_developer_role_update_app_ids: bool,
}

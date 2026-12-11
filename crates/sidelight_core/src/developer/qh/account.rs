//! The developer behind a team.

use serde::Deserialize;

use super::QHResponseMeta;
use crate::Error;
use crate::developer::DeveloperSession;

impl DeveloperSession {
    pub async fn qh_get_account_info(&self, team_id: &str) -> Result<ViewDeveloperResponse, Error> {
        self.qh("viewDeveloper", &[("teamId", team_id.into())])
            .await
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ViewDeveloperResponse {
    pub developer: Developer,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Developer {
    pub first_name: String,
    pub last_name: String,
    pub ds_first_name: String,
    pub ds_last_name: String,
    pub email: String,
    pub developer_status: String,
}

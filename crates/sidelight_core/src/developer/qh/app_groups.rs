//! The team's app groups, and which App IDs may use them.

use plist::Value;
use serde::Deserialize;

use super::QHResponseMeta;
use crate::Error;
use crate::developer::{DeveloperSession, letters_only};

impl DeveloperSession {
    pub async fn qh_list_app_groups(&self, team_id: &str) -> Result<AppGroupsResponse, Error> {
        self.qh("ios/listApplicationGroups", &[("teamId", team_id.into())])
            .await
    }

    pub async fn qh_add_app_group(
        &self,
        team_id: &str,
        name: &str,
        identifier: &str,
    ) -> Result<AppGroupResponse, Error> {
        let fields = [
            ("teamId", team_id.into()),
            ("name", letters_only(name).into()),
            ("identifier", identifier.into()),
        ];
        self.qh("ios/addApplicationGroup", &fields).await
    }

    /// The group whose `identifier` (as "group.…") this is.
    pub async fn qh_get_app_group(
        &self,
        team_id: &str,
        identifier: &str,
    ) -> Result<Option<ApplicationGroup>, Error> {
        let groups = self
            .qh_list_app_groups(team_id)
            .await?
            .application_group_list;
        Ok(groups
            .into_iter()
            .find(|group| group.identifier == identifier))
    }

    /// The group, made first if the team hasn't one.
    pub async fn qh_ensure_app_group(
        &self,
        team_id: &str,
        name: &str,
        identifier: &str,
    ) -> Result<ApplicationGroup, Error> {
        match self.qh_get_app_group(team_id, identifier).await? {
            Some(group) => Ok(group),
            None => Ok(self
                .qh_add_app_group(team_id, name, identifier)
                .await?
                .application_group),
        }
    }

    /// Lets the App ID use these groups (by their `application_group`), and no others.
    pub async fn qh_assign_app_group(
        &self,
        team_id: &str,
        app_id_id: &str,
        groups: &[String],
    ) -> Result<QHResponseMeta, Error> {
        let groups = Value::Array(groups.iter().map(|group| group.as_str().into()).collect());
        let fields = [
            ("teamId", team_id.into()),
            ("appIdId", app_id_id.into()),
            ("applicationGroups", groups),
        ];
        self.qh("ios/assignApplicationGroupToAppId", &fields).await
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppGroupsResponse {
    pub application_group_list: Vec<ApplicationGroup>,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppGroupResponse {
    pub application_group: ApplicationGroup,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationGroup {
    /// Apple's ID for the group
    pub application_group: String,
    pub name: String,
    pub status: String,
    pub prefix: String,
    /// As "group.…"
    pub identifier: String,
}

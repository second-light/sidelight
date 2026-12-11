//! The team's development certificates.

use plist::{Data, Date, Integer, Value};
use serde::Deserialize;
use uuid::Uuid;

use super::QHResponseMeta;
use crate::Error;
use crate::developer::DeveloperSession;

impl DeveloperSession {
    pub async fn qh_list_certs(&self, team_id: &str) -> Result<CertsResponse, Error> {
        self.qh("ios/listAllDevelopmentCerts", &[("teamId", team_id.into())])
            .await
    }

    pub async fn qh_revoke_cert(
        &self,
        team_id: &str,
        serial_number: &str,
    ) -> Result<QHResponseMeta, Error> {
        let fields = [
            ("teamId", team_id.into()),
            ("serialNumber", serial_number.into()),
        ];
        self.qh("ios/revokeDevelopmentCert", &fields).await
    }

    /// A new certificate for the signing request `csr` (PEM), under a new machine ID.
    pub async fn qh_submit_cert_csr(
        &self,
        team_id: &str,
        csr: String,
        machine_name: &str,
    ) -> Result<CsrResponse, Error> {
        let machine_id = Uuid::new_v4().to_string().to_uppercase();
        let fields: [(&str, Value); 4] = [
            ("teamId", team_id.into()),
            ("csrContent", csr.into()),
            ("machineId", machine_id.into()),
            ("machineName", machine_name.into()),
        ];
        self.qh("ios/submitDevelopmentCSR", &fields).await
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CertsResponse {
    pub certificates: Vec<Cert>,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CsrResponse {
    pub cert_request: Csr,
    #[serde(flatten)]
    pub meta: QHResponseMeta,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Cert {
    pub name: String,
    pub certificate_id: String,
    pub serial_number: String,
    pub status: String,
    pub status_code: Integer,
    pub expiration_date: Date,
    pub certificate_platform: Option<String>,
    pub cert_type: Option<CertType>,
    pub cert_content: Option<Data>,
    pub machine_id: Option<String>,
    pub machine_name: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Csr {
    pub cert_request_id: String,
    pub name: String,
    pub status_code: Integer,
    pub status_string: String,
    pub csr_platform: String,
    pub date_requested_string: String,
    pub date_requested: Date,
    pub date_created: Date,
    pub owner_type: String,
    pub owner_name: String,
    pub owner_id: String,
    pub certificate_id: String,
    pub certificate_status_code: Integer,
    pub cert_request_status_code: Integer,
    pub certificate_type_display_id: String,
    pub serial_num: String,
    pub serial_num_decimal: String,
    pub type_string: String,
    pub certificate_type: Option<CertType>,
    pub machine_id: Option<String>,
    pub machine_name: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CertType {
    pub certificate_type_display_id: String,
    pub name: String,
    pub platform: String,
    pub permission_type: String,
    pub distribution_method: String,
    pub owner_type: String,
    pub days_overlap: Integer,
    pub max_active: Integer,
}

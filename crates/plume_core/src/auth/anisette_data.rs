use std::collections::HashMap;
use std::time::SystemTime;

use tokio::sync::Mutex;

use omnisette::{AnisetteConfiguration, AnisetteHeaders};

use crate::routes::{self, Route, Routes};
use crate::{Error, results};

const DEFAULT_USER_AGENT: &str = "akd/1.0 CFNetwork/978.0.7 Darwin/18.7.0";

#[derive(Debug, Clone)]
pub struct AnisetteData {
    pub base_headers: HashMap<String, String>,
    pub user_agent: String,
    pub generated_at: SystemTime,
    pub config: AnisetteConfiguration,
    pub route: Route,
}

impl AnisetteData {
    /// Through the active route (`routes.rs`).
    pub async fn new(config: AnisetteConfiguration) -> Result<Self, Error> {
        let route = Routes::load(config.configuration_path()).active();
        Self::with_route(config, route).await
    }

    pub async fn with_route(config: AnisetteConfiguration, route: Route) -> Result<Self, Error> {
        let routed = routes::apply(&config, &route);
        let mut b = AnisetteHeaders::get_anisette_headers_provider(routed)?;
        let mut base_headers = b.provider.get_authentication_headers().await?;
        let user_agent = base_headers
            .remove("User-Agent")
            .unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());

        Ok(AnisetteData {
            base_headers,
            user_agent,
            generated_at: SystemTime::now(),
            config,
            route,
        })
    }

    /// For a sign-in: the first route after `after` (from the start if none) whose anisette server answers.
    pub async fn first_answering(config: &AnisetteConfiguration, after: Option<&Route>) -> Result<Self, Error> {
        let candidates = Routes::load(config.configuration_path()).candidates();
        let start = after.and_then(|a| candidates.iter().position(|c| c == a)).map_or(0, |i| i + 1);
        let mut failed = Error::SignInRefused("no other route to try".into());
        for route in candidates.into_iter().skip(start) {
            match Self::with_route(config.clone(), route.clone()).await {
                Ok(data) => return Ok(data),
                Err(e) => {
                    let outcome = results::outcome(&e);
                    results::record(config.configuration_path(), "anisette", Some(&route), &outcome);
                    failed = e;
                }
            }
        }
        Err(failed)
    }

    /// Over a minute old (or the clock has gone back since).
    pub fn needs_refresh(&self) -> bool {
        self.generated_at.elapsed().map_or(true, |age| age.as_secs() > 60)
    }

    pub async fn refresh(&self) -> Result<Self, crate::Error> {
        Self::with_route(self.config.clone(), self.route.clone()).await
    }

    /// The data in `shared`, made afresh first if it needs it.
    pub async fn current(shared: &Mutex<AnisetteData>) -> Result<Self, crate::Error> {
        let mut data = shared.lock().await;
        if data.needs_refresh() {
            *data = data.refresh().await?;
        }
        Ok(data.clone())
    }

    pub fn generate_headers(
        &self,
        cpd: bool,
        client_info: bool,
        app_info: bool,
    ) -> HashMap<String, String> {
        let mut headers = self.base_headers.clone();
        let old_client_info = headers.remove("X-Mme-Client-Info");

        if client_info {
            let client_info = match old_client_info {
                Some(v) => match v.split('<').nth(3).and_then(|app| app.split('>').next()).filter(|app| !app.is_empty()) {
                    Some(app) => v.replace(app, "com.apple.AuthKit/1 (com.apple.akd/1.0)"),
                    None => v,
                },
                None => {
                    return headers;
                }
            };
            headers.insert("X-Mme-Client-Info".to_owned(), client_info.to_owned());
        }

        if app_info {
            headers.insert(
                "X-Apple-App-Info".to_owned(),
                "com.apple.gs.xcode.auth".to_owned(),
            );
            headers.insert("X-Xcode-Version".to_owned(), "11.2 (11B41)".to_owned());
        }

        if cpd {
            headers.insert("bootstrap".to_owned(), "true".to_owned());
            headers.insert("icscrec".to_owned(), "true".to_owned());
            headers.insert("loc".to_owned(), "en_GB".to_owned());
            headers.insert("pbe".to_owned(), "false".to_owned());
            headers.insert("prkgen".to_owned(), "true".to_owned());
            headers.insert("svct".to_owned(), "iCloud".to_owned());
        }

        headers
    }

    pub fn to_plist(&self, cpd: bool, client_info: bool, app_info: bool) -> plist::Dictionary {
        let mut plist = plist::Dictionary::new();
        for (key, value) in self.generate_headers(cpd, client_info, app_info).iter() {
            plist.insert(key.to_owned(), plist::Value::String(value.to_owned()));
        }

        plist
    }

    pub fn get_header(&self, header: &str) -> Result<String, Error> {
        self.generate_headers(true, true, true)
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(header))
            .map(|(_, value)| value)
            .ok_or(Error::DeveloperSessionRequestFailed)
    }
}

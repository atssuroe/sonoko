//! Reads the settings a one-time import copies from Sonarr (bible, "Importing settings from Sonarr"): quality
//! profiles and definitions, custom formats, release profiles, delay profiles, download clients and tags. Series are
//! not read: franchises come from Shoko. Answers Sonarr's JSON as it is; the import maps it.

mod backup;

use std::time::Duration;

pub use backup::{database_file, read_backup};

use reqwest::StatusCode;
use serde_json::Value;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum SonarrError {
    #[error("invalid Sonarr URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not reach Sonarr: {}", transport_detail(.0))]
    /// Without its URL: a URL can carry an API key (`apikey=` for SABnzbd, Prowlarr's download links).
    Transport(reqwest::Error),
    #[error("Sonarr refused the API key (HTTP {status})")]
    Unauthorized { status: u16 },
    #[error("Sonarr answered HTTP {status} for {route}")]
    Status { status: u16, route: String },
    #[error("unexpected answer from Sonarr for {route}: {detail}")]
    Decode { route: String, detail: String },
}

impl From<reqwest::Error> for SonarrError {
    fn from(error: reqwest::Error) -> Self {
        SonarrError::Transport(error.without_url())
    }
}

/// Everything the import copies, as Sonarr sent it.
#[derive(Debug, Clone, Default)]
pub struct SonarrSettings {
    pub version: String,
    pub tags: Vec<Value>,
    pub quality_definitions: Vec<Value>,
    pub custom_formats: Vec<Value>,
    pub quality_profiles: Vec<Value>,
    pub release_profiles: Vec<Value>,
    pub delay_profiles: Vec<Value>,
    pub download_clients: Vec<Value>,
}

pub struct SonarrClient {
    http: reqwest::Client,
    base: Url,
    api_key: String,
}

impl SonarrClient {
    pub fn new(base_url: Url, api_key: &str) -> Result<Self, SonarrError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let mut base = base_url;
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        Ok(Self { http, base, api_key: api_key.to_string() })
    }

    async fn get(&self, route: &str) -> Result<Value, SonarrError> {
        let response = self.http.get(self.base.join(&format!("api/v3/{route}"))?).header("X-Api-Key", &self.api_key).send().await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(SonarrError::Unauthorized { status: status.as_u16() });
        }
        if !status.is_success() {
            return Err(SonarrError::Status { status: status.as_u16(), route: route.to_string() });
        }
        response.json().await.map_err(|error| SonarrError::Decode { route: route.to_string(), detail: error.without_url().to_string() })
    }

    async fn list(&self, route: &str) -> Result<Vec<Value>, SonarrError> {
        match self.get(route).await? {
            Value::Array(items) => Ok(items),
            _ => Err(SonarrError::Decode { route: route.to_string(), detail: "expected a list".into() }),
        }
    }

    /// Reads everything the import copies.
    pub async fn settings(&self) -> Result<SonarrSettings, SonarrError> {
        let status = self.get("system/status").await?;
        if status["appName"].as_str() != Some("Sonarr") {
            return Err(SonarrError::Decode {
                route: "system/status".into(),
                detail: format!("this is {}, not Sonarr", status["appName"]),
            });
        }
        Ok(SonarrSettings {
            version: status["version"].as_str().unwrap_or_default().to_string(),
            tags: self.list("tag").await?,
            quality_definitions: self.list("qualitydefinition").await?,
            custom_formats: self.list("customformat").await?,
            quality_profiles: self.list("qualityprofile").await?,
            release_profiles: self.list("releaseprofile").await?,
            delay_profiles: self.list("delayprofile").await?,
            download_clients: self.list("downloadclient").await?,
        })
    }
}

/// A transport error with its causes (`error sending request: dns error: …`): reqwest's own message alone does not
/// say why. The URL is never part of it (it is dropped first: it can carry an API key).
fn transport_detail(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

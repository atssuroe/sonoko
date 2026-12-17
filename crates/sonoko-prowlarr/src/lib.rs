//! Sonoko talks to one Prowlarr and never to an indexer directly (bible, "Indexers via Prowlarr"). This adapter
//! holds every call to it. So far: the health check and the indexer list with its failure back-off; searching
//! arrives with M3.

use std::time::Duration;

use reqwest::StatusCode;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ProwlarrError {
    #[error("invalid Prowlarr URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not reach Prowlarr: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("Prowlarr refused the API key (HTTP {status})")]
    Unauthorized { status: u16 },
    #[error("Prowlarr answered HTTP {status} for {route}")]
    Status { status: u16, route: String },
    #[error("unexpected answer from Prowlarr for {route}: {source}")]
    Decode {
        route: String,
        #[source]
        source: serde_json::Error,
    },
}

/// `GET /api/v1/system/status`, the parts Sonoko shows.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatus {
    pub app_name: String,
    pub version: String,
}

/// An indexer as Prowlarr lists it, the parts Sonoko keeps.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Indexer {
    pub id: i64,
    pub name: String,
    /// usenet | torrent | unknown
    pub protocol: String,
    pub priority: i64,
    pub enable: bool,
    #[serde(default)]
    pub supports_rss: bool,
    #[serde(default)]
    pub supports_search: bool,
}

/// An indexer's failure back-off.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexerStatus {
    pub indexer_id: i64,
    pub disabled_till: Option<String>,
    pub most_recent_failure: Option<String>,
    pub initial_failure: Option<String>,
}

pub struct ProwlarrClient {
    http: reqwest::Client,
    base: Url,
    api_key: String,
}

impl ProwlarrClient {
    pub fn new(base_url: Url, api_key: &str) -> Result<Self, ProwlarrError> {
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

    async fn get<T: DeserializeOwned>(&self, route: &str) -> Result<T, ProwlarrError> {
        let response = self.http.get(self.base.join(route)?).header("X-Api-Key", &self.api_key).send().await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(ProwlarrError::Unauthorized { status: status.as_u16() });
        }
        if !status.is_success() {
            return Err(ProwlarrError::Status { status: status.as_u16(), route: route.to_string() });
        }
        let bytes = response.bytes().await?;
        serde_json::from_slice(&bytes).map_err(|source| ProwlarrError::Decode { route: route.to_string(), source })
    }

    /// The health check.
    pub async fn status(&self) -> Result<SystemStatus, ProwlarrError> {
        self.get("api/v1/system/status").await
    }

    pub async fn indexers(&self) -> Result<Vec<Indexer>, ProwlarrError> {
        self.get("api/v1/indexer").await
    }

    pub async fn indexer_statuses(&self) -> Result<Vec<IndexerStatus>, ProwlarrError> {
        self.get("api/v1/indexerstatus").await
    }
}

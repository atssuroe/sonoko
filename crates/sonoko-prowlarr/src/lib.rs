//! Sonoko talks to one Prowlarr and never to an indexer directly (bible, "Indexers via Prowlarr"). This adapter
//! holds every call to it: the health check, the indexer list with its failure back-off, and search.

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
    #[error("could not reach Prowlarr: {}", transport_detail(.0))]
    /// Without its URL: a URL can carry an API key (`apikey=` for SABnzbd, Prowlarr's download links).
    Transport(reqwest::Error),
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

impl From<reqwest::Error> for ProwlarrError {
    fn from(error: reqwest::Error) -> Self {
        ProwlarrError::Transport(error.without_url())
    }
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

/// One search result, normalised (bible `ReleaseCandidate`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseCandidate {
    pub guid: String,
    pub title: String,
    pub size: i64,
    /// usenet | torrent
    pub protocol: String,
    pub indexer_id: i64,
    pub indexer: String,
    pub download_url: Option<String>,
    pub magnet_url: Option<String>,
    pub info_hash: Option<String>,
    pub publish_date: Option<String>,
    /// Minutes since it was published, as Prowlarr computed it.
    pub age_minutes: f64,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub categories: Vec<i64>,
    pub info_url: Option<String>,
    pub indexer_flags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCategory {
    id: i64,
}

/// Prowlarr's `ReleaseResource`, the parts Sonoko reads.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRelease {
    guid: Option<String>,
    title: Option<String>,
    #[serde(default)]
    size: i64,
    protocol: Option<String>,
    #[serde(default)]
    indexer_id: i64,
    #[serde(default)]
    indexer: String,
    download_url: Option<String>,
    magnet_url: Option<String>,
    info_hash: Option<String>,
    publish_date: Option<String>,
    age_minutes: Option<f64>,
    age_hours: Option<f64>,
    age: Option<f64>,
    seeders: Option<i64>,
    leechers: Option<i64>,
    #[serde(default)]
    categories: Vec<RawCategory>,
    info_url: Option<String>,
    #[serde(default)]
    indexer_flags: Vec<serde_json::Value>,
}

impl RawRelease {
    fn normalise(self) -> Option<ReleaseCandidate> {
        let title = self.title.filter(|title| !title.trim().is_empty())?;
        let protocol = self.protocol.unwrap_or_default().to_lowercase();
        let guid = self.guid.or_else(|| self.download_url.clone()).or_else(|| self.magnet_url.clone())?;
        let age_minutes =
            self.age_minutes.or(self.age_hours.map(|hours| hours * 60.0)).or(self.age.map(|days| days * 1440.0)).unwrap_or(0.0);
        let mut categories: Vec<i64> = self.categories.into_iter().map(|category| category.id).collect();
        categories.dedup();
        Some(ReleaseCandidate {
            guid,
            title,
            size: self.size.max(0),
            protocol: if protocol == "torrent" { "torrent".into() } else { "usenet".into() },
            indexer_id: self.indexer_id,
            indexer: self.indexer,
            download_url: self.download_url,
            magnet_url: self.magnet_url,
            info_hash: self.info_hash.map(|hash| hash.to_uppercase()),
            publish_date: self.publish_date,
            age_minutes,
            seeders: self.seeders,
            leechers: self.leechers,
            categories,
            info_url: self.info_url,
            indexer_flags: self
                .indexer_flags
                .into_iter()
                .filter_map(|flag| match flag {
                    serde_json::Value::String(text) => Some(text),
                    serde_json::Value::Number(number) => Some(number.to_string()),
                    _ => None,
                })
                .collect(),
        })
    }
}

/// A release file fetched from Prowlarr's download link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Download {
    /// The file's bytes (an NZB or a `.torrent`).
    File(Vec<u8>),
    /// Prowlarr redirected to a magnet link.
    Magnet(String),
}

/// What to search: a text query over some indexers and categories.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SearchQuery {
    pub query: String,
    /// Empty for every enabled indexer.
    pub indexer_ids: Vec<i64>,
    pub categories: Vec<i64>,
}

pub struct ProwlarrClient {
    http: reqwest::Client,
    /// For downloads: redirects are followed by hand, since one may be a magnet link.
    no_redirects: reqwest::Client,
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
        let no_redirects = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let mut base = base_url;
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        Ok(Self { http, no_redirects, base, api_key: api_key.to_string() })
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

    /// Fetches a release from its `downloadUrl` (which points at Prowlarr): the file, or the magnet link Prowlarr
    /// redirects to. Other redirects are followed (up to five).
    pub async fn download(&self, url: &str) -> Result<Download, ProwlarrError> {
        if url.starts_with("magnet:") {
            return Ok(Download::Magnet(url.to_string()));
        }
        let mut current: Url = url.parse()?;
        for _ in 0..6 {
            let response = self.no_redirects.get(current.clone()).header("X-Api-Key", &self.api_key).send().await?;
            let status = response.status();
            if status.is_redirection() {
                let location =
                    response.headers().get(reqwest::header::LOCATION).and_then(|value| value.to_str().ok()).unwrap_or_default().to_string();
                if location.starts_with("magnet:") {
                    return Ok(Download::Magnet(location));
                }
                current = current.join(&location)?;
                continue;
            }
            if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
                return Err(ProwlarrError::Unauthorized { status: status.as_u16() });
            }
            if !status.is_success() {
                return Err(ProwlarrError::Status { status: status.as_u16(), route: "download".into() });
            }
            let bytes = response.bytes().await?.to_vec();
            if bytes.is_empty() {
                return Err(ProwlarrError::Status { status: status.as_u16(), route: "download (empty file)".into() });
            }
            return Ok(Download::File(bytes));
        }
        Err(ProwlarrError::Status { status: 310, route: "download (too many redirects)".into() })
    }

    /// `GET /api/v1/search`: a text search, results normalised. Results without a title or an identity are dropped.
    pub async fn search(&self, search: &SearchQuery) -> Result<Vec<ReleaseCandidate>, ProwlarrError> {
        let mut url = self.base.join("api/v1/search")?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("query", &search.query).append_pair("type", "search").append_pair("limit", "100").append_pair("offset", "0");
            for id in &search.indexer_ids {
                pairs.append_pair("indexerIds", &id.to_string());
            }
            for category in &search.categories {
                pairs.append_pair("categories", &category.to_string());
            }
        }
        let route = "api/v1/search";
        let response = self.http.get(url).header("X-Api-Key", &self.api_key).send().await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(ProwlarrError::Unauthorized { status: status.as_u16() });
        }
        if !status.is_success() {
            return Err(ProwlarrError::Status { status: status.as_u16(), route: route.to_string() });
        }
        let bytes = response.bytes().await?;
        let raw: Vec<RawRelease> =
            serde_json::from_slice(&bytes).map_err(|source| ProwlarrError::Decode { route: route.to_string(), source })?;
        Ok(raw.into_iter().filter_map(RawRelease::normalise).collect())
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

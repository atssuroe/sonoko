//! Anime Tosho (<https://animetosho.org>) mirrors Nyaa, TokyoTosho and nekoBT and tags most releases with the AniDB
//! anime, episode and file they hold. Its JSON feed filters on those IDs (`aids`, `eids`), so Sonoko can ask for an
//! episode by its AniDB ID instead of by title. This is the one indexer Sonoko talks to directly rather than through
//! Prowlarr, since Prowlarr passes text only. The tags are guessed by Anime Tosho's own script, so they are a strong
//! hint, not a certainty: the decision engine cross-checks them against the release title.
//!
//! No API key is needed. Downloads (`.torrent`, NZB) are fetched from Anime Tosho's own links without credentials.

use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;
use thiserror::Error;
use url::Url;

/// Anime Tosho's feed.
pub const DEFAULT_URL: &str = "https://feed.animetosho.net/";
/// Results per page of the JSON feed.
const PAGE_SIZE: usize = 75;
/// How many IDs go in one request.
const IDS_PER_REQUEST: usize = 50;

#[derive(Debug, Error)]
pub enum ToshoError {
    #[error("invalid Anime Tosho URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not reach Anime Tosho: {}", transport_detail(.0))]
    Transport(reqwest::Error),
    #[error("Anime Tosho answered HTTP {status} for {route}")]
    Status { status: u16, route: String },
    #[error("unexpected answer from Anime Tosho for {route}: {source}")]
    Decode {
        route: String,
        #[source]
        source: serde_json::Error,
    },
}

impl From<reqwest::Error> for ToshoError {
    fn from(error: reqwest::Error) -> Self {
        ToshoError::Transport(error.without_url())
    }
}

/// One Anime Tosho entry, the parts Sonoko reads.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToshoEntry {
    pub id: i64,
    pub title: String,
    /// The page on animetosho.org.
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub timestamp: Option<i64>,
    /// `complete` once mirrored; NZBs exist only then.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub info_hash: Option<String>,
    #[serde(default)]
    pub magnet_uri: Option<String>,
    #[serde(default)]
    pub torrent_url: Option<String>,
    #[serde(default)]
    pub nzb_url: Option<String>,
    #[serde(default)]
    pub total_size: Option<i64>,
    #[serde(default)]
    pub seeders: Option<i64>,
    #[serde(default)]
    pub leechers: Option<i64>,
    #[serde(default)]
    pub anidb_aid: Option<i64>,
    #[serde(default)]
    pub anidb_eid: Option<i64>,
    #[serde(default)]
    pub anidb_fid: Option<i64>,
}

impl ToshoEntry {
    /// Whether the mirror finished, so its NZB can be fetched.
    pub fn complete(&self) -> bool {
        self.status.as_deref() == Some("complete")
    }
}

/// What to look up: AniDB episodes, or every release of AniDB anime.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ToshoQuery {
    Episodes(Vec<i64>),
    Anime(Vec<i64>),
}

impl ToshoQuery {
    fn key(&self) -> &'static str {
        match self {
            ToshoQuery::Episodes(_) => "eids",
            ToshoQuery::Anime(_) => "aids",
        }
    }

    fn ids(&self) -> &[i64] {
        match self {
            ToshoQuery::Episodes(ids) | ToshoQuery::Anime(ids) => ids,
        }
    }
}

pub struct ToshoClient {
    http: reqwest::Client,
    base: Url,
}

impl ToshoClient {
    pub fn new(base_url: Url) -> Result<Self, ToshoError> {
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
        Ok(Self { http, base })
    }

    pub fn base_url(&self) -> &Url {
        &self.base
    }

    async fn page(&self, key: &str, ids: &[i64], page: usize) -> Result<Vec<ToshoEntry>, ToshoError> {
        let mut url = self.base.join("json")?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair(key, &ids.iter().map(i64::to_string).collect::<Vec<_>>().join(","));
            if page > 1 {
                pairs.append_pair("page", &page.to_string());
            }
        }
        let response = self.http.get(url).send().await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            // The feed answers 404 when nothing matches some filters.
            return Ok(Vec::new());
        }
        if !status.is_success() {
            return Err(ToshoError::Status { status: status.as_u16(), route: "json".into() });
        }
        let bytes = response.bytes().await?;
        serde_json::from_slice(&bytes).map_err(|source| ToshoError::Decode { route: "json".into(), source })
    }

    /// Releases for the IDs, newest first, at most `max_pages` pages of 75 per batch of IDs.
    pub async fn search(&self, query: &ToshoQuery, max_pages: usize) -> Result<Vec<ToshoEntry>, ToshoError> {
        let mut out: Vec<ToshoEntry> = Vec::new();
        for ids in query.ids().chunks(IDS_PER_REQUEST) {
            for page in 1..=max_pages.max(1) {
                let entries = self.page(query.key(), ids, page).await?;
                let full = entries.len() >= PAGE_SIZE;
                for entry in entries {
                    if !out.iter().any(|have| have.id == entry.id) {
                        out.push(entry);
                    }
                }
                if !full {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Fetches a `.torrent` or NZB from one of Anime Tosho's links. No credentials are sent.
    pub async fn download(&self, url: &str) -> Result<Vec<u8>, ToshoError> {
        let response = self.http.get(Url::parse(url)?).send().await?;
        let status = response.status();
        if !status.is_success() {
            return Err(ToshoError::Status { status: status.as_u16(), route: "download".into() });
        }
        let bytes = response.bytes().await?.to_vec();
        if bytes.is_empty() {
            return Err(ToshoError::Status { status: status.as_u16(), route: "download (empty file)".into() });
        }
        Ok(bytes)
    }
}

/// How to find one torrent's details: by Anime Tosho's own ID, or by its BitTorrent info hash (any torrent Anime Tosho
/// mirrors, whichever indexer found it).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TorrentLookup {
    Id(i64),
    Hash(String),
}

/// One file of a torrent, with Anime Tosho's MediaInfo report once it has processed it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToshoFile {
    pub filename: String,
    #[serde(default)]
    pub info: Option<ToshoFileInfo>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToshoFileInfo {
    #[serde(default)]
    pub mediainfo: Option<String>,
}

/// A torrent's details: its files.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToshoTorrent {
    pub id: i64,
    #[serde(default)]
    pub files: Vec<ToshoFile>,
}

const VIDEO: [&str; 6] = [".mkv", ".mp4", ".avi", ".m4v", ".ts", ".webm"];

impl ToshoTorrent {
    /// The languages of the audio tracks of its video files, lower case and without region (`english`,
    /// `japanese`), each once. `None` when no video file has a MediaInfo report yet, so nothing is known; a track
    /// with no language counts as `unknown`.
    pub fn audio_languages(&self) -> Option<Vec<String>> {
        let mut known = false;
        let mut out: Vec<String> = Vec::new();
        for file in &self.files {
            let name = file.filename.to_lowercase();
            if !VIDEO.iter().any(|extension| name.ends_with(extension)) {
                continue;
            }
            let Some(report) = file.info.as_ref().and_then(|info| info.mediainfo.as_deref()) else { continue };
            known = true;
            for language in audio_languages(report) {
                if !out.contains(&language) {
                    out.push(language);
                }
            }
        }
        known.then_some(out)
    }
}

/// The audio tracks' languages in a MediaInfo text report: each `Audio` section's `Language` line, lower case and
/// without its region (`English (US)` is `english`), or `unknown` for a track with none.
pub fn audio_languages(report: &str) -> Vec<String> {
    let mut out = Vec::new();
    for section in report.replace("\r\n", "\n").split("\n\n") {
        let mut lines = section.lines();
        let Some(head) = lines.next() else { continue };
        if !(head.trim() == "Audio" || head.trim().starts_with("Audio #")) {
            continue;
        }
        let language = lines
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.trim() == "Language")
            .map(|(_, value)| value.split('(').next().unwrap_or(value).trim().to_lowercase())
            .filter(|language| !language.is_empty())
            .unwrap_or_else(|| "unknown".to_string());
        out.push(language);
    }
    out
}

impl ToshoClient {
    /// One torrent's details, or `None` when Anime Tosho does not have it.
    pub async fn torrent(&self, lookup: &TorrentLookup) -> Result<Option<ToshoTorrent>, ToshoError> {
        let mut url = self.base.join("json")?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("show", "torrent");
            match lookup {
                TorrentLookup::Id(id) => pairs.append_pair("id", &id.to_string()),
                TorrentLookup::Hash(hash) => pairs.append_pair("btih", &hash.to_lowercase()),
            };
        }
        let response = self.http.get(url).send().await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(ToshoError::Status { status: status.as_u16(), route: "json (torrent)".into() });
        }
        let bytes = response.bytes().await?;
        serde_json::from_slice(&bytes).map(Some).map_err(|source| ToshoError::Decode { route: "json (torrent)".into(), source })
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

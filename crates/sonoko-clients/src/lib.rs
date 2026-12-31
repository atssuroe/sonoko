//! The download clients behind one interface (bible, "Download clients: SABnzbd and qBittorrent"): the connection
//! test, adding a release, listing Sonoko's items, removing them. Sonoko only touches items in its own category.

pub mod torrent;

use std::time::Duration;

use reqwest::StatusCode;
use serde::Serialize;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("invalid URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not reach the client: {}", transport_detail(.0))]
    /// Without its URL: a URL can carry an API key (`apikey=` for SABnzbd, Prowlarr's download links).
    Transport(reqwest::Error),
    #[error("the client refused the credentials: {0}")]
    Unauthorized(String),
    #[error("the client answered HTTP {status} for {route}")]
    Status { status: u16, route: String },
    #[error("unexpected answer from the client for {route}: {detail}")]
    Decode { route: String, detail: String },
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    Rejected(String),
}

impl From<reqwest::Error> for ClientError {
    fn from(error: reqwest::Error) -> Self {
        ClientError::Transport(error.without_url())
    }
}

/// What a connection test found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientHealth {
    pub version: String,
    pub category: String,
    pub category_exists: bool,
}

/// Where a client is and how to sign in to it.
#[derive(Debug, Clone)]
pub enum ClientSettings {
    Sabnzbd { base: Url, api_key: String, category: String },
    Qbittorrent { base: Url, username: String, password: String, category: String },
}

impl ClientSettings {
    /// Checks the connection: the version, the credentials, and that Sonoko's category exists.
    pub async fn test(&self) -> Result<ClientHealth, ClientError> {
        match self {
            ClientSettings::Sabnzbd { base, api_key, category } => sabnzbd::test(base, api_key, category).await,
            ClientSettings::Qbittorrent { base, username, password, category } => {
                qbittorrent::test(base, username, password, category).await
            }
        }
    }
}

/// What to hand a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    /// An NZB file (SABnzbd).
    Nzb(Vec<u8>),
    /// A `.torrent` file (qBittorrent).
    Torrent(Vec<u8>),
    /// A magnet link (qBittorrent).
    Magnet(String),
}

/// How to add it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AddOptions {
    /// The release title: SABnzbd's job name.
    pub title: String,
    /// SABnzbd priority: 1 high (recently aired), 0 normal (backlog), -1 low (upgrade).
    pub priority: i64,
    /// Sonoko's grab ID, tagged on torrents (`grab-<id>`).
    pub grab_id: i64,
    pub ratio_limit: Option<f64>,
    /// Minutes.
    pub seeding_time_limit: Option<i64>,
}

/// An item's state, in the bible's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemStatus {
    Queued,
    Paused,
    Downloading,
    PostProcessing,
    Completed,
    Failed,
    Warning,
}

/// One item in Sonoko's category.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientItem {
    /// SABnzbd's `nzo_id`, or the torrent's info hash (lower case).
    pub id: String,
    pub name: String,
    pub status: ItemStatus,
    /// 0 to 1.
    pub progress: f64,
    pub size: i64,
    pub left: i64,
    pub eta_seconds: Option<i64>,
    /// Where the finished download is, as the client sees it.
    pub output_path: Option<String>,
    pub error: Option<String>,
    /// A completed torrent still seeding.
    pub seeding: bool,
    pub ratio: Option<f64>,
    /// Seconds.
    pub seeding_time: Option<i64>,
    pub seeds: Option<i64>,
}

/// One file of a torrent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFile {
    /// qBittorrent's file index.
    pub index: i64,
    /// The path inside the torrent.
    pub name: String,
    pub size: i64,
    /// 0 to 1.
    pub progress: f64,
    /// Whether it is downloaded at all (priority above 0).
    pub wanted: bool,
}

/// A connected download client.
pub struct DownloadClient {
    settings: ClientSettings,
    http: reqwest::Client,
    /// qBittorrent's session cookie, kept between calls and renewed on 403.
    cookie: tokio::sync::Mutex<Option<String>>,
}

impl DownloadClient {
    pub fn new(settings: ClientSettings) -> Result<Self, ClientError> {
        Ok(Self { settings, http: http()?, cookie: tokio::sync::Mutex::new(None) })
    }

    /// usenet | torrent
    pub fn protocol(&self) -> &'static str {
        match self.settings {
            ClientSettings::Sabnzbd { .. } => "usenet",
            ClientSettings::Qbittorrent { .. } => "torrent",
        }
    }

    pub async fn test(&self) -> Result<ClientHealth, ClientError> {
        self.settings.test().await
    }

    /// Adds a release and answers its client ID, known before this returns for every payload kind.
    pub async fn add(&self, payload: Payload, options: &AddOptions) -> Result<String, ClientError> {
        match (&self.settings, payload) {
            (ClientSettings::Sabnzbd { base, api_key, category }, Payload::Nzb(bytes)) => {
                sabnzbd::add(&self.http, base, api_key, category, bytes, options).await
            }
            (ClientSettings::Qbittorrent { .. }, payload @ (Payload::Torrent(_) | Payload::Magnet(_))) => {
                self.qbit_add(payload, options).await
            }
            (ClientSettings::Sabnzbd { .. }, _) => Err(ClientError::Unsupported("SABnzbd takes NZB files only".into())),
            (ClientSettings::Qbittorrent { .. }, _) => {
                Err(ClientError::Unsupported("qBittorrent takes torrents and magnet links only".into()))
            }
        }
    }

    /// Every item in Sonoko's category.
    pub async fn list(&self) -> Result<Vec<ClientItem>, ClientError> {
        match &self.settings {
            ClientSettings::Sabnzbd { base, api_key, category } => sabnzbd::list(&self.http, base, api_key, category).await,
            ClientSettings::Qbittorrent { category, .. } => {
                let route = format!("api/v2/torrents/info?category={}", url_encode(category));
                let text = self.qbit(|http, base| Ok(http.get(base.join(&route)?)), &route).await?;
                qbittorrent::items(&text)
            }
        }
    }

    /// Removes an item, with or without its data.
    pub async fn remove(&self, id: &str, delete_data: bool) -> Result<(), ClientError> {
        match &self.settings {
            ClientSettings::Sabnzbd { base, api_key, .. } => sabnzbd::remove(&self.http, base, api_key, id, delete_data).await,
            ClientSettings::Qbittorrent { .. } => {
                let form = [("hashes", id.to_string()), ("deleteFiles", delete_data.to_string())];
                self.qbit(|http, base| Ok(http.post(base.join("api/v2/torrents/delete")?).form(&form)), "torrents/delete").await?;
                Ok(())
            }
        }
    }

    /// The files of a torrent (qBittorrent only). Empty until the torrent's metadata has arrived.
    pub async fn files(&self, id: &str) -> Result<Vec<TorrentFile>, ClientError> {
        if !matches!(self.settings, ClientSettings::Qbittorrent { .. }) {
            return Err(ClientError::Unsupported("only torrents have files to choose".into()));
        }
        let route = format!("api/v2/torrents/files?hash={}", url_encode(id));
        let text = self.qbit(|http, base| Ok(http.get(base.join(&route)?)), "torrents/files").await?;
        let files: Vec<serde_json::Value> = serde_json::from_str(&text)
            .map_err(|error| ClientError::Decode { route: "torrents/files".into(), detail: error.to_string() })?;
        Ok(files
            .iter()
            .enumerate()
            .map(|(position, file)| TorrentFile {
                index: file["index"].as_i64().unwrap_or_else(|| i64::try_from(position).unwrap_or(0)),
                name: file["name"].as_str().unwrap_or_default().to_string(),
                size: file["size"].as_i64().unwrap_or(0),
                progress: file["progress"].as_f64().unwrap_or(0.0),
                wanted: file["priority"].as_i64().unwrap_or(1) > 0,
            })
            .collect())
    }

    /// Downloads only these files of a torrent (qBittorrent's `torrents/filePrio`: 1 for wanted, 0 for the rest).
    pub async fn choose_files(&self, id: &str, wanted: &[i64], unwanted: &[i64]) -> Result<(), ClientError> {
        for (indices, priority) in [(wanted, "1"), (unwanted, "0")] {
            if indices.is_empty() {
                continue;
            }
            let list = indices.iter().map(i64::to_string).collect::<Vec<_>>().join("|");
            let form = [("hash", id.to_string()), ("id", list), ("priority", priority.to_string())];
            self.qbit(|http, base| Ok(http.post(base.join("api/v2/torrents/filePrio")?).form(&form)), "torrents/filePrio").await?;
        }
        Ok(())
    }

    /// Moves a torrent's files to another folder (as the client sees it, made if needed), where it goes on seeding.
    /// qBittorrent answers before the files have moved: the item is post-processing until they have.
    pub async fn move_to(&self, id: &str, folder: &str) -> Result<(), ClientError> {
        let form = [("hashes", id.to_string()), ("location", folder.to_string())];
        match self.qbit(|http, base| Ok(http.post(base.join("api/v2/torrents/setLocation")?).form(&form)), "torrents/setLocation").await {
            Err(ClientError::Rejected(_)) => Err(ClientError::Rejected(format!("qBittorrent cannot make the folder {folder}"))),
            answer => answer.map(|_| ()),
        }
    }

    /// The names in a folder as the client sees it (qBittorrent 5.0 and later).
    pub async fn folder(&self, path: &str) -> Result<Vec<String>, ClientError> {
        let version = self.qbit(|http, base| Ok(http.get(base.join("api/v2/app/webapiVersion")?)), "app/webapiVersion").await?;
        let mut parts = version.trim().split('.').map(|part| part.parse::<u32>().unwrap_or(0));
        if (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) < (2, 11) {
            return Err(ClientError::Unsupported("this needs qBittorrent 5.0 or later".into()));
        }
        let route = format!("api/v2/app/getDirectoryContent?dirPath={}", url_encode(path));
        match self.qbit(|http, base| Ok(http.get(base.join(&route)?)), "app/getDirectoryContent").await {
            Ok(text) => {
                let paths: Vec<String> = serde_json::from_str(&text)
                    .map_err(|error| ClientError::Decode { route: "app/getDirectoryContent".into(), detail: error.to_string() })?;
                Ok(paths.iter().map(|path| path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()).collect())
            }
            Err(ClientError::Status { status: 404, .. }) => Err(ClientError::Rejected(format!("qBittorrent has no folder {path}"))),
            Err(error) => Err(error),
        }
    }

    /// Gives up on an item: removed with its data (Sonoko blocklists the release itself).
    pub async fn mark_failed(&self, id: &str) -> Result<(), ClientError> {
        self.remove(id, true).await
    }

    async fn qbit_add(&self, payload: Payload, options: &AddOptions) -> Result<String, ClientError> {
        let ClientSettings::Qbittorrent { category, .. } = &self.settings else { unreachable!("checked by add") };
        let hash = match &payload {
            Payload::Torrent(bytes) => torrent::info_hash(bytes),
            Payload::Magnet(uri) => torrent::magnet_hash(uri),
            Payload::Nzb(_) => None,
        }
        .ok_or_else(|| ClientError::Unsupported("not a valid torrent or magnet link: no info hash".into()))?;
        let build = |http: &reqwest::Client, base: &Url| -> Result<reqwest::RequestBuilder, url::ParseError> {
            let mut form = reqwest::multipart::Form::new()
                .text("category", category.clone())
                .text("tags", format!("sonoko,grab-{}", options.grab_id))
                .text("stopped", "false")
                .text("paused", "false")
                .text("contentLayout", "Original");
            if let Some(ratio) = options.ratio_limit {
                form = form.text("ratioLimit", ratio.to_string());
            }
            if let Some(minutes) = options.seeding_time_limit {
                form = form.text("seedingTimeLimit", minutes.to_string());
            }
            form = match &payload {
                Payload::Torrent(bytes) => form.part(
                    "torrents",
                    reqwest::multipart::Part::bytes(bytes.clone())
                        .file_name(format!("{hash}.torrent"))
                        .mime_str("application/x-bittorrent")
                        .expect("a valid MIME type"),
                ),
                Payload::Magnet(uri) => form.text("urls", uri.clone()),
                Payload::Nzb(_) => form,
            };
            Ok(http.post(base.join("api/v2/torrents/add")?).multipart(form))
        };
        let body = self.qbit(build, "torrents/add").await?;
        if body.trim() == "Fails." {
            return Err(ClientError::Rejected("qBittorrent refused the torrent (already added, or not a valid torrent)".into()));
        }
        Ok(hash)
    }

    /// A qBittorrent call, signing in first and again when the session has expired (403).
    async fn qbit(
        &self,
        build: impl Fn(&reqwest::Client, &Url) -> Result<reqwest::RequestBuilder, url::ParseError>,
        route: &str,
    ) -> Result<String, ClientError> {
        let ClientSettings::Qbittorrent { base, username, password, .. } = &self.settings else {
            return Err(ClientError::Unsupported("not qBittorrent".into()));
        };
        let base = with_slash(base);
        let mut cookie = self.cookie.lock().await;
        for attempt in 0..2 {
            if cookie.is_none() || attempt == 1 {
                *cookie = qbittorrent::login(&self.http, &base, username, password).await?.or(Some(String::new()));
            }
            let mut request = build(&self.http, &base)?;
            if let Some(value) = cookie.as_deref().filter(|value| !value.is_empty()) {
                request = request.header(reqwest::header::COOKIE, value);
            }
            let response = request.send().await?;
            let status = response.status();
            if status == StatusCode::FORBIDDEN && attempt == 0 {
                continue;
            }
            if status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED {
                return Err(ClientError::Unauthorized("qBittorrent wants a sign-in: check the user and password".into()));
            }
            if status == StatusCode::CONFLICT || status == StatusCode::UNSUPPORTED_MEDIA_TYPE {
                return Err(ClientError::Rejected(format!("qBittorrent refused it (HTTP {})", status.as_u16())));
            }
            if !status.is_success() {
                return Err(ClientError::Status { status: status.as_u16(), route: route.into() });
            }
            return Ok(response.text().await?);
        }
        unreachable!("the loop returns")
    }
}

fn url_encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn http() -> Result<reqwest::Client, ClientError> {
    Ok(reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

/// A base URL ending in `/`, so routes join under it.
fn with_slash(base: &Url) -> Url {
    let mut base = base.clone();
    if !base.path().ends_with('/') {
        let path = format!("{}/", base.path());
        base.set_path(&path);
    }
    base
}

mod sabnzbd {
    use serde_json::Value;

    use super::*;

    /// Reads an answer. SABnzbd 4.2 answers a wrong key with HTTP 403 and the text "API Key Incorrect"; older
    /// versions with HTTP 200 and `{"status": false, "error": "API Key Incorrect"}`. Both are `Unauthorized`.
    async fn answer(response: reqwest::Response, mode: &str) -> Result<Value, ClientError> {
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            if text.to_lowercase().contains("key") {
                return Err(ClientError::Unauthorized(text.trim().to_string()));
            }
            return Err(ClientError::Status { status: status.as_u16(), route: format!("mode={mode}") });
        }
        let value: Value = response
            .json()
            .await
            .map_err(|error| ClientError::Decode { route: format!("mode={mode}"), detail: error.without_url().to_string() })?;
        if value["status"] == Value::Bool(false)
            && let Some(error) = value["error"].as_str().filter(|error| error.to_lowercase().contains("key"))
        {
            return Err(ClientError::Unauthorized(error.to_string()));
        }
        Ok(value)
    }

    /// `{base}/api?mode=…&output=json`.
    async fn call(http: &reqwest::Client, base: &Url, mode: &str, api_key: Option<&str>) -> Result<Value, ClientError> {
        let mut url = with_slash(base).join("api")?;
        url.query_pairs_mut().append_pair("mode", mode).append_pair("output", "json");
        if let Some(key) = api_key {
            url.query_pairs_mut().append_pair("apikey", key);
        }
        let value = answer(http.get(url).send().await?, mode).await?;
        if value["status"] == Value::Bool(false) {
            let error = value["error"].as_str().unwrap_or("refused").to_string();
            return Err(ClientError::Decode { route: format!("mode={mode}"), detail: error });
        }
        Ok(value)
    }

    /// `mode=addfile`: the NZB as the multipart field `name`. SABnzbd answers the new job's `nzo_id`.
    pub async fn add(
        http: &reqwest::Client,
        base: &Url,
        api_key: &str,
        category: &str,
        nzb: Vec<u8>,
        options: &AddOptions,
    ) -> Result<String, ClientError> {
        let mut url = with_slash(base).join("api")?;
        url.query_pairs_mut()
            .append_pair("mode", "addfile")
            .append_pair("output", "json")
            .append_pair("apikey", api_key)
            .append_pair("cat", category)
            .append_pair("nzbname", &options.title)
            .append_pair("priority", &options.priority.to_string())
            .append_pair("pp", "-1");
        let file = reqwest::multipart::Part::bytes(nzb)
            .file_name(format!("{}.nzb", options.title))
            .mime_str("application/x-nzb")
            .expect("a valid MIME type");
        let response = http.post(url).multipart(reqwest::multipart::Form::new().part("name", file)).send().await?;
        let value = answer(response, "addfile").await?;
        if value["status"] == Value::Bool(false) {
            return Err(ClientError::Rejected(format!(
                "SABnzbd refused the NZB: {}",
                value["error"].as_str().unwrap_or("no reason given")
            )));
        }
        value["nzo_ids"][0]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| ClientError::Decode { route: "mode=addfile".into(), detail: "no nzo_id in the answer".into() })
    }

    fn number(value: &Value) -> f64 {
        value.as_f64().or_else(|| value.as_str().and_then(|text| text.trim().parse().ok())).unwrap_or(0.0)
    }

    /// `H:MM:SS` → seconds.
    fn seconds(text: &str) -> Option<i64> {
        let parts: Vec<i64> = text.split(':').map(|part| part.parse().ok()).collect::<Option<_>>()?;
        Some(parts.iter().fold(0, |total, part| total * 60 + part))
    }

    /// The queue and the history in Sonoko's category.
    pub async fn list(http: &reqwest::Client, base: &Url, api_key: &str, category: &str) -> Result<Vec<ClientItem>, ClientError> {
        let mut items = Vec::new();
        let queue = call_with(http, base, "queue", api_key, &[("cat", category), ("limit", "500")]).await?;
        for slot in queue["queue"]["slots"].as_array().into_iter().flatten() {
            let status = match slot["status"].as_str().unwrap_or("") {
                "Paused" => ItemStatus::Paused,
                "Queued" => ItemStatus::Queued,
                _ => ItemStatus::Downloading,
            };
            #[allow(clippy::cast_possible_truncation)]
            let (size, left) = ((number(&slot["mb"]) * 1_048_576.0) as i64, (number(&slot["mbleft"]) * 1_048_576.0) as i64);
            items.push(ClientItem {
                id: slot["nzo_id"].as_str().unwrap_or_default().to_string(),
                name: slot["filename"].as_str().unwrap_or_default().to_string(),
                status,
                progress: number(&slot["percentage"]) / 100.0,
                size,
                left,
                eta_seconds: slot["timeleft"].as_str().and_then(seconds),
                output_path: None,
                error: None,
                seeding: false,
                ratio: None,
                seeding_time: None,
                seeds: None,
            });
        }
        let history = call_with(http, base, "history", api_key, &[("cat", category), ("limit", "500")]).await?;
        for slot in history["history"]["slots"].as_array().into_iter().flatten() {
            let (status, error) = match slot["status"].as_str().unwrap_or("") {
                "Completed" => (ItemStatus::Completed, None),
                "Failed" => (ItemStatus::Failed, Some(slot["fail_message"].as_str().unwrap_or("SABnzbd reports a failure").to_string())),
                _ => (ItemStatus::PostProcessing, None),
            };
            #[allow(clippy::cast_possible_truncation)]
            let size = number(&slot["bytes"]) as i64;
            items.push(ClientItem {
                id: slot["nzo_id"].as_str().unwrap_or_default().to_string(),
                name: slot["name"].as_str().unwrap_or_default().to_string(),
                status,
                progress: if status == ItemStatus::Completed { 1.0 } else { 0.99 },
                size,
                left: 0,
                eta_seconds: None,
                output_path: slot["storage"].as_str().filter(|path| !path.is_empty()).map(str::to_string),
                error: error.filter(|text| !text.is_empty()),
                seeding: false,
                ratio: None,
                seeding_time: None,
                seeds: None,
            });
        }
        Ok(items)
    }

    /// Deletes a job from the queue, or from the history once it has finished.
    pub async fn remove(http: &reqwest::Client, base: &Url, api_key: &str, id: &str, delete_data: bool) -> Result<(), ClientError> {
        let delete = if delete_data { "1" } else { "0" };
        call_with(http, base, "queue", api_key, &[("name", "delete"), ("value", id), ("del_files", delete)]).await?;
        call_with(http, base, "history", api_key, &[("name", "delete"), ("value", id), ("del_files", delete), ("archive", "0")]).await?;
        Ok(())
    }

    async fn call_with(
        http: &reqwest::Client,
        base: &Url,
        mode: &str,
        api_key: &str,
        extra: &[(&str, &str)],
    ) -> Result<Value, ClientError> {
        let mut url = with_slash(base).join("api")?;
        url.query_pairs_mut().append_pair("mode", mode).append_pair("output", "json").append_pair("apikey", api_key);
        for (name, value) in extra {
            url.query_pairs_mut().append_pair(name, value);
        }
        let value = answer(http.get(url).send().await?, mode).await?;
        if value["status"] == Value::Bool(false) {
            return Err(ClientError::Rejected(value["error"].as_str().unwrap_or("refused").to_string()));
        }
        Ok(value)
    }

    pub async fn test(base: &Url, api_key: &str, category: &str) -> Result<ClientHealth, ClientError> {
        let http = http()?;
        let version = call(&http, base, "version", None).await?;
        let version = version["version"]
            .as_str()
            .ok_or_else(|| ClientError::Decode { route: "mode=version".into(), detail: "no version".into() })?
            .to_string();
        let categories = call(&http, base, "get_cats", Some(api_key)).await?;
        let category_exists = categories["categories"].as_array().is_some_and(|all| all.iter().any(|name| name.as_str() == Some(category)));
        Ok(ClientHealth { version, category: category.to_string(), category_exists })
    }
}

mod qbittorrent {
    use reqwest::header::{COOKIE, REFERER, SET_COOKIE};
    use serde_json::Value;

    use super::*;

    /// `torrents/info` → items, with qBittorrent's states mapped as the bible says.
    pub fn items(text: &str) -> Result<Vec<ClientItem>, ClientError> {
        let torrents: Vec<Value> =
            serde_json::from_str(text).map_err(|error| ClientError::Decode { route: "torrents/info".into(), detail: error.to_string() })?;
        Ok(torrents
            .iter()
            .map(|torrent| {
                let state = torrent["state"].as_str().unwrap_or("");
                let (status, seeding, error) = match state {
                    "metaDL" | "queuedDL" | "checkingResumeData" => (ItemStatus::Queued, false, None),
                    "stoppedDL" | "pausedDL" => (ItemStatus::Paused, false, None),
                    "downloading" | "forcedDL" | "stalledDL" | "forcedMetaDL" => (ItemStatus::Downloading, false, None),
                    "checkingDL" | "checkingUP" | "moving" => (ItemStatus::PostProcessing, false, None),
                    "uploading" | "stalledUP" | "queuedUP" | "forcedUP" => (ItemStatus::Completed, true, None),
                    "stoppedUP" | "pausedUP" => (ItemStatus::Completed, false, None),
                    "error" | "missingFiles" => (ItemStatus::Failed, false, Some(format!("qBittorrent reports {state}"))),
                    _ => (ItemStatus::Warning, false, None),
                };
                let eta = torrent["eta"].as_i64().filter(|eta| *eta < 8_640_000);
                ClientItem {
                    id: torrent["hash"].as_str().unwrap_or_default().to_lowercase(),
                    name: torrent["name"].as_str().unwrap_or_default().to_string(),
                    status,
                    progress: torrent["progress"].as_f64().unwrap_or(0.0),
                    size: torrent["size"].as_i64().unwrap_or(0),
                    left: torrent["amount_left"].as_i64().unwrap_or(0),
                    eta_seconds: eta,
                    output_path: torrent["content_path"].as_str().or(torrent["save_path"].as_str()).map(str::to_string),
                    error,
                    seeding,
                    ratio: torrent["ratio"].as_f64(),
                    seeding_time: torrent["seeding_time"].as_i64(),
                    seeds: torrent["num_seeds"].as_i64(),
                }
            })
            .collect())
    }

    /// Signs in and answers the session cookie (`SID` or `QBT_SID_<port>`).
    pub(super) async fn login(http: &reqwest::Client, base: &Url, username: &str, password: &str) -> Result<Option<String>, ClientError> {
        let url = base.join("api/v2/auth/login")?;
        let origin = base.origin().ascii_serialization();
        let response = http
            .post(url)
            .header(REFERER, &origin)
            .header("Origin", &origin)
            .form(&[("username", username), ("password", password)])
            .send()
            .await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(ClientError::Unauthorized(if status == StatusCode::FORBIDDEN {
                "too many failed sign-ins: qBittorrent banned this address for a while".into()
            } else {
                "wrong user or password".into()
            }));
        }
        if !status.is_success() {
            return Err(ClientError::Status { status: status.as_u16(), route: "auth/login".into() });
        }
        let cookie = response
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with("SID=") || value.starts_with("QBT_SID_"))
            .and_then(|value| value.split(';').next())
            .map(str::to_string);
        let body = response.text().await?;
        if body.trim() == "Fails." {
            return Err(ClientError::Unauthorized("wrong user or password".into()));
        }
        // With authentication off for the network Sonoko is on, there is no cookie and none is needed.
        Ok(cookie)
    }

    async fn get(http: &reqwest::Client, base: &Url, route: &str, cookie: &Option<String>) -> Result<String, ClientError> {
        let mut request = http.get(base.join(route)?);
        if let Some(cookie) = cookie {
            request = request.header(COOKIE, cookie);
        }
        let response = request.send().await?;
        let status = response.status();
        if status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED {
            return Err(ClientError::Unauthorized("qBittorrent wants a sign-in: check the user and password".into()));
        }
        if !status.is_success() {
            return Err(ClientError::Status { status: status.as_u16(), route: route.into() });
        }
        Ok(response.text().await?)
    }

    pub async fn test(base: &Url, username: &str, password: &str, category: &str) -> Result<ClientHealth, ClientError> {
        let http = http()?;
        let base = with_slash(base);
        let cookie = login(&http, &base, username, password).await?;
        let version = get(&http, &base, "api/v2/app/version", &cookie).await?.trim().to_string();
        let api = get(&http, &base, "api/v2/app/webapiVersion", &cookie).await?.trim().to_string();
        let categories: Value = serde_json::from_str(&get(&http, &base, "api/v2/torrents/categories", &cookie).await?)
            .map_err(|error| ClientError::Decode { route: "torrents/categories".into(), detail: error.to_string() })?;
        let category_exists = categories.get(category).is_some();
        Ok(ClientHealth { version: format!("{version} (WebUI API {api})"), category: category.to_string(), category_exists })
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

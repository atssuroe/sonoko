//! Jellyfin's API, and the Shokofin plugin's inside it. Reads, and sets items' images.
//!
//! Requests carry the key in Jellyfin's `Authorization` header, never in the URL, and errors never carry the URL. Field
//! names are matched whatever their case. Shapes: Jellyfin 12.4's and Shokofin 6.1.1's source, checked against both by
//! `scripts/live_artwork_check.py`.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use base64::Engine;
use reqwest::StatusCode;
use serde_json::Value;

/// Shokofin's plugin ID (`Shokofin/Plugin.cs`).
pub const SHOKOFIN_ID: &str = "5216ccbf-d24a-4eb3-8a7e-7da4230b7052";

#[derive(Debug, thiserror::Error)]
pub enum JellyfinError {
    #[error("Jellyfin refused the API key (HTTP {0})")]
    Unauthorized(u16),
    #[error("{route} answered HTTP {status}")]
    Status { status: u16, route: String },
    #[error("Jellyfin did not answer: {0}")]
    Transport(String),
    #[error("{route} answered something unexpected")]
    Decode { route: String },
    #[error("Jellyfin gave an item ID that isn't one: {0}")]
    BadId(String),
}

impl JellyfinError {
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Unauthorized(status) | Self::Status { status, .. } => Some(*status),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct JellyfinClient {
    http: reqwest::Client,
    base: url::Url,
    key: String,
}

impl JellyfinClient {
    pub fn new(base: &str, key: &str) -> Result<Self, String> {
        let mut base: url::Url = base.trim().parse().map_err(|_| format!("{base} is not a URL"))?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err("Jellyfin's URL must start with http:// or https://".into());
        }
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::limited(3))
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self { http, base, key: key.to_string() })
    }

    async fn get(&self, route: &str) -> Result<Value, JellyfinError> {
        self.get_within(route, Duration::from_secs(10)).await
    }

    async fn get_within(&self, route: &str, timeout: Duration) -> Result<Value, JellyfinError> {
        let url = self.base.join(route).map_err(|_| JellyfinError::Decode { route: route.into() })?;
        let response = self
            .http
            .get(url)
            .header("Authorization", format!("MediaBrowser Token=\"{}\"", self.key))
            .header("Accept", "application/json")
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| JellyfinError::Transport(error.without_url().to_string()))?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(JellyfinError::Unauthorized(status.as_u16()));
        }
        if !status.is_success() {
            return Err(JellyfinError::Status { status: status.as_u16(), route: route.split('?').next().unwrap_or(route).into() });
        }
        let text = response.text().await.map_err(|error| JellyfinError::Transport(error.without_url().to_string()))?;
        serde_json::from_str(&text).map_err(|_| JellyfinError::Decode { route: route.into() })
    }

    /// `GET /System/Info`: the server's name and version.
    pub async fn system_info(&self) -> Result<(String, String), JellyfinError> {
        let info = self.get("System/Info").await?;
        let text = |name: &str| field(&info, name).and_then(Value::as_str).unwrap_or_default().to_string();
        Ok((text("ServerName"), text("Version")))
    }

    /// `GET /Plugins`: Shokofin's entry (`Name`, `Version`, `Status`), if installed.
    pub async fn shokofin_plugin(&self) -> Result<Option<Value>, JellyfinError> {
        let plugins = self.get("Plugins").await?;
        let wanted = SHOKOFIN_ID.replace('-', "");
        Ok(plugins
            .as_array()
            .into_iter()
            .flatten()
            .find(|plugin| field(plugin, "Id").and_then(Value::as_str).is_some_and(|id| id.replace('-', "").eq_ignore_ascii_case(&wanted)))
            .cloned())
    }

    /// `GET /Plugins/{id}/Configuration`: Shokofin's settings.
    pub async fn shokofin_configuration(&self) -> Result<Value, JellyfinError> {
        self.get(&format!("Plugins/{SHOKOFIN_ID}/Configuration")).await
    }

    /// `GET /Shokofin/SignalR/Status`: Shokofin's live link to Shoko (`IsUsable`, `IsActive`, `State`).
    pub async fn shokofin_signalr(&self) -> Result<Value, JellyfinError> {
        self.get("Shokofin/SignalR/Status").await
    }

    /// `GET /Shokofin/Host/Version`: the Shoko version Shokofin reaches (HTTP 502 when it can't reach Shoko).
    pub async fn shokofin_shoko_version(&self) -> Result<Option<String>, JellyfinError> {
        let version = self.get("Shokofin/Host/Version").await?;
        Ok(field(&version, "Version").and_then(Value::as_str).map(str::to_string))
    }

    /// `GET /ScheduledTasks`: whether a library scan is running, and when the last one ended (Jellyfin's own text).
    pub async fn last_scan(&self) -> Result<(bool, Option<String>), JellyfinError> {
        let tasks = self.get("ScheduledTasks?isHidden=false").await?;
        let scan = tasks.as_array().into_iter().flatten().find(|task| field(task, "Key").and_then(Value::as_str) == Some("RefreshLibrary"));
        let running = scan.and_then(|task| field(task, "State")).and_then(Value::as_str).is_some_and(|state| state != "Idle");
        let ended = scan.and_then(|task| field(task, "LastExecutionResult")).and_then(|result| field(result, "EndTimeUtc"));
        Ok((running, ended.and_then(Value::as_str).map(str::to_string)))
    }

    /// `GET /ScheduledTasks`: the library scan's progress (0 to 100) when one is running.
    pub async fn library_scan(&self) -> Result<Option<f64>, JellyfinError> {
        let tasks = self.get("ScheduledTasks?isHidden=false").await?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .find(|task| field(task, "Key").and_then(Value::as_str) == Some("RefreshLibrary"))
            .filter(|task| field(task, "State").and_then(Value::as_str) == Some("Running"))
            .map(|task| field(task, "CurrentProgressPercentage").and_then(Value::as_f64).unwrap_or(0.0)))
    }
}

impl JellyfinClient {
    /// Jellyfin's address, for links to its web client.
    pub fn web_url(&self, item_id: &str) -> String {
        format!("{}web/#/details?id={item_id}", self.base)
    }

    /// `GET /Items` (shows only, every library): each show's `Id`, `Name` and `ProviderIds`.
    pub async fn shows(&self) -> Result<Vec<Value>, JellyfinError> {
        let page =
            self.get("Items?Recursive=true&IncludeItemTypes=Series&CollapseBoxSetItems=false&Fields=ProviderIds&EnableImages=false&EnableUserData=false").await?;
        Ok(items(&page))
    }

    /// `GET /Users`: an administrator's ID (else any user's), for calls that answer per user. `None` without users.
    pub async fn some_user(&self) -> Result<Option<String>, JellyfinError> {
        let users = self.get("Users").await?;
        let list = users.as_array().cloned().unwrap_or_default();
        let admin = |user: &&Value| {
            field(user, "Policy").and_then(|policy| field(policy, "IsAdministrator")).and_then(Value::as_bool) == Some(true)
        };
        Ok(list.iter().find(admin).or(list.first()).and_then(|user| field(user, "Id")).and_then(Value::as_str).map(str::to_string))
    }

    /// `GET /Shows/{id}/Seasons`: a show's seasons, as clients ask for them (with a user, each has its `ChildCount`).
    pub async fn seasons(&self, show_id: &str, user: Option<&str>) -> Result<Vec<Value>, JellyfinError> {
        let mut route = format!("Shows/{}/Seasons?Fields=ChildCount&EnableImages=false", safe_id(show_id)?);
        if let Some(user) = user {
            route.push_str(&format!("&userId={}", safe_id(user)?));
        }
        let page = self.get(&route).await?;
        Ok(items(&page))
    }

    /// `GET /Shows/{id}/Episodes?seasonId=`: one season's episodes, as Jellyfin's web client asks for them. Jellyfin
    /// finds these by the season's folder, and a show's whole list by the show's key on each episode, so the two can
    /// disagree.
    pub async fn season_episodes(&self, show_id: &str, season_id: &str) -> Result<Vec<Value>, JellyfinError> {
        let route = format!("Shows/{}/Episodes?seasonId={}&{EPISODE_FIELDS}", safe_id(show_id)?, safe_id(season_id)?);
        let page = self.get(&route).await?;
        Ok(items(&page))
    }

    /// `GET /Shows/{id}/Episodes`: every episode of a show in one list, as clients ask for them.
    pub async fn episodes(&self, show_id: &str) -> Result<Vec<Value>, JellyfinError> {
        let page = self.get(&format!("Shows/{}/Episodes?{EPISODE_FIELDS}", safe_id(show_id)?)).await?;
        Ok(items(&page))
    }
}

/// A library, as far as artwork needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JellyfinLibrary {
    pub id: String,
    pub name: String,
    /// Shokofin supplies its metadata (for any type of item), which is how Shokofin itself tells its libraries.
    pub shokofin: bool,
    /// The folders it reads. Shokofin's virtual ones are inside a folder called `Shokofin`.
    pub locations: Vec<String>,
    /// "Save artwork into media folders".
    pub saves_beside_media: bool,
    /// What the library says of the images it fetches: (type of item, kind of image, whether it fetches any).
    images: Vec<(String, String, bool)>,
}

impl JellyfinLibrary {
    /// Whether Shokofin builds its folders, rather than the library reading the real ones.
    pub fn is_virtual(&self) -> bool {
        self.locations.iter().any(|folder| folder.replace('\\', "/").contains("/Shokofin/"))
    }

    /// Whether a file is in the library's folders, beside the videos.
    pub fn holds_file(&self, path: &str) -> bool {
        let slashes = |path: &str| path.replace('\\', "/");
        let path = slashes(path);
        self.locations.iter().any(|folder| path.starts_with(&format!("{}/", slashes(folder).trim_end_matches('/'))))
    }

    /// Whether the library fetches a kind of image for a type of item (`Series`, `Season`, ...). One it doesn't fetch
    /// can be set, but goes when its images are replaced. Unless told otherwise Jellyfin fetches the posters, logos
    /// and backdrops of all but seasons, which have no backdrop (`TypeOptions.DefaultImageOptions`).
    pub fn fetches(&self, item_type: &str, kind: &str) -> bool {
        let told = self.images.iter().find(|(item, image, _)| item == item_type && image == kind);
        told.map_or(!(item_type == "Season" && kind == "Backdrop"), |(_, _, any)| *any)
    }
}

/// An image Jellyfin keeps for an item.
#[derive(Debug, Clone)]
pub struct JellyfinImage {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

/// The kinds of image an item can have, by their name in Jellyfin's routes.
pub const IMAGE_KINDS: [&str; 7] = ["Primary", "Backdrop", "Logo", "Banner", "Thumb", "Art", "Disc"];

/// How many items one page of a library asks for.
const PAGE: usize = 1000;
/// How many item IDs go in one address.
const IDS: usize = 50;

impl JellyfinClient {
    /// `GET /Library/VirtualFolders`: the libraries.
    pub async fn libraries(&self) -> Result<Vec<JellyfinLibrary>, JellyfinError> {
        let folders = self.get("Library/VirtualFolders").await?;
        let text = |folder: &Value, name: &str| field(folder, name).and_then(Value::as_str).unwrap_or_default().to_string();
        Ok(folders
            .as_array()
            .into_iter()
            .flatten()
            .map(|folder| {
                let types = field(folder, "LibraryOptions").and_then(|options| field(options, "TypeOptions")).and_then(Value::as_array);
                let shokofin = types.into_iter().flatten().any(|options| {
                    let fetchers = field(options, "MetadataFetchers").and_then(Value::as_array);
                    fetchers.into_iter().flatten().any(|fetcher| fetcher.as_str() == Some("Shoko"))
                });
                let images = types.into_iter().flatten().flat_map(|options| {
                    let of = text(options, "Type");
                    field(options, "ImageOptions").and_then(Value::as_array).into_iter().flatten().map(move |image| {
                        let any = field(image, "Limit").and_then(Value::as_i64).is_none_or(|limit| limit > 0);
                        (of.clone(), field(image, "Type").and_then(Value::as_str).unwrap_or_default().to_string(), any)
                    })
                });
                let options = field(folder, "LibraryOptions");
                let locations = field(folder, "Locations").and_then(Value::as_array);
                JellyfinLibrary {
                    id: text(folder, "ItemId"),
                    name: text(folder, "Name"),
                    shokofin,
                    locations: locations.into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
                    saves_beside_media: options.and_then(|options| field(options, "SaveLocalMetadata")).and_then(Value::as_bool)
                        == Some(true),
                    images: images.collect(),
                }
            })
            .collect())
    }

    /// `GET /Items`: every show, season and film of a library, with their provider IDs and image tags.
    pub async fn library_items(&self, library_id: &str) -> Result<Vec<Value>, JellyfinError> {
        // Films in a collection would otherwise be answered as the collection.
        self.all(&format!(
            "IncludeItemTypes=Series,Season,Movie&CollapseBoxSetItems=false&ParentId={}&Fields=ProviderIds",
            safe_id(library_id)?
        ))
        .await
    }

    /// `GET /Items`: every collection.
    pub async fn collections(&self) -> Result<Vec<Value>, JellyfinError> {
        self.all("IncludeItemTypes=BoxSet&Fields=ProviderIds,Path").await
    }

    /// `GET /Items?ParentId=`: the IDs of what is in a collection. Without a user Jellyfin says nothing is.
    pub async fn collection_items(&self, collection_id: &str, user: &str) -> Result<Vec<String>, JellyfinError> {
        let (collection, user) = (safe_id(collection_id)?, safe_id(user)?);
        let route = format!("Items?userId={user}&ParentId={collection}&CollapseBoxSetItems=false&EnableImages=false&EnableUserData=false");
        let page = self.get_within(&route, Duration::from_secs(60)).await?;
        Ok(items(&page).iter().filter_map(|item| field(item, "Id")?.as_str().map(str::to_string)).collect())
    }

    /// `POST /Collections`: a new, empty collection. It is locked, so no metadata site takes it for a collection of its own
    /// and renames it.
    pub async fn create_collection(&self, name: &str) -> Result<String, JellyfinError> {
        let name: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
        let made = self.post(&format!("Collections?name={name}&isLocked=true")).await?;
        let id = field(&made, "Id").and_then(Value::as_str).ok_or_else(|| JellyfinError::Decode { route: "Collections".into() })?;
        Ok(id.to_string())
    }

    /// `POST /Collections/{id}/Items`.
    pub async fn add_to_collection(&self, collection_id: &str, ids: &[String]) -> Result<(), JellyfinError> {
        for ids in ids.chunks(IDS) {
            let route = format!("Collections/{}/Items?ids={}", safe_id(collection_id)?, id_list(ids)?);
            self.change(reqwest::Method::POST, &route, None).await?;
        }
        Ok(())
    }

    /// `DELETE /Collections/{id}/Items`: takes items out of a collection. The items stay in their library.
    pub async fn remove_from_collection(&self, collection_id: &str, ids: &[String]) -> Result<(), JellyfinError> {
        for ids in ids.chunks(IDS) {
            let route = format!("Collections/{}/Items?ids={}", safe_id(collection_id)?, id_list(ids)?);
            self.change(reqwest::Method::DELETE, &route, None).await?;
        }
        Ok(())
    }

    /// `POST /Items/{id}`: names a collection and gives it a provider ID. All else is sent back as it was: Jellyfin takes
    /// what is left out for emptied, and a changed lock would go to everything in the collection.
    pub async fn label_collection(&self, collection_id: &str, name: &str, provider: &str, value: &str) -> Result<(), JellyfinError> {
        let mut item = self.collection(collection_id).await?;
        item["Name"] = Value::from(name);
        if !item["ProviderIds"].is_object() {
            item["ProviderIds"] = Value::Object(Default::default());
        }
        item["ProviderIds"][provider] = Value::from(value);
        let route = format!("Items/{}", safe_id(collection_id)?);
        self.change(reqwest::Method::POST, &route, Some((item.to_string(), "application/json"))).await
    }

    /// `DELETE /Items/{id}`, for a collection only: on anything else Jellyfin would delete the files.
    pub async fn delete_collection(&self, collection_id: &str) -> Result<(), JellyfinError> {
        self.collection(collection_id).await?;
        self.change(reqwest::Method::DELETE, &format!("Items/{}", safe_id(collection_id)?), None).await
    }

    /// `GET /Items/{id}`, if it is a collection. Jellyfin only answers this for a user.
    async fn collection(&self, id: &str) -> Result<Value, JellyfinError> {
        let user = self.some_user().await?.ok_or(JellyfinError::Decode { route: "Users".into() })?;
        let item = self.get(&format!("Items/{}?userId={}", safe_id(id)?, safe_id(&user)?)).await?;
        match field(&item, "Type").and_then(Value::as_str) {
            Some("BoxSet") => Ok(item),
            _ => Err(JellyfinError::BadId(id.chars().take(40).collect())),
        }
    }

    /// `GET /System/Configuration`: whether libraries show a collection in place of the films, and of the shows, in it.
    pub async fn groups_into_collections(&self) -> Result<(bool, bool), JellyfinError> {
        let config = self.get("System/Configuration").await?;
        let on = |name: &str| field(&config, name).and_then(Value::as_bool) == Some(true);
        Ok((on("EnableGroupingMoviesIntoCollections"), on("EnableGroupingShowsIntoCollections")))
    }

    /// `GET /System/Configuration`: how many seconds Jellyfin waits after a change in a library before it looks.
    pub async fn library_monitor_delay(&self) -> Result<Option<i64>, JellyfinError> {
        let config = self.get("System/Configuration").await?;
        Ok(field(&config, "LibraryMonitorDelay").and_then(Value::as_i64))
    }

    async fn post(&self, route: &str) -> Result<Value, JellyfinError> {
        let response = self.send(reqwest::Method::POST, route, None).await?;
        let text = response.text().await.map_err(|error| JellyfinError::Transport(error.without_url().to_string()))?;
        serde_json::from_str(&text).map_err(|_| JellyfinError::Decode { route: route.split('?').next().unwrap_or(route).into() })
    }

    /// `GET /Items`: every episode of a library, with its provider IDs and picture.
    pub async fn library_episodes(&self, library_id: &str) -> Result<Vec<Value>, JellyfinError> {
        self.all(&format!("IncludeItemTypes=Episode&ParentId={}&{PICTURE_FIELDS}", safe_id(library_id)?)).await
    }

    /// `GET /Shows/{id}/Episodes`: a show's episodes with their provider IDs (`Shoko Series`: the anime each is from) and
    /// pictures.
    pub async fn episode_labels(&self, show_id: &str) -> Result<Vec<Value>, JellyfinError> {
        let page = self.get(&format!("Shows/{}/Episodes?{PICTURE_FIELDS}&EnableUserData=false", safe_id(show_id)?)).await?;
        Ok(items(&page))
    }

    async fn all(&self, query: &str) -> Result<Vec<Value>, JellyfinError> {
        let mut found: Vec<Value> = Vec::new();
        loop {
            let route =
                format!("Items?Recursive=true&{query}&EnableUserData=false&SortBy=SortName&StartIndex={}&Limit={PAGE}", found.len());
            let page = self.get_within(&route, Duration::from_secs(60)).await?;
            let listed = items(&page);
            let count = listed.len();
            found.extend(listed);
            let total = field(&page, "TotalRecordCount").and_then(Value::as_u64).unwrap_or(0) as usize;
            if count == 0 || count < PAGE && found.len() >= total {
                return Ok(found);
            }
        }
    }

    /// `GET /Items?Ids=`: these items with their image tags.
    pub async fn items_by_id(&self, ids: &[String]) -> Result<Vec<Value>, JellyfinError> {
        let mut found = Vec::new();
        for ids in ids.chunks(50) {
            let ids = ids.iter().map(|id| safe_id(id)).collect::<Result<Vec<_>, _>>()?.join(",");
            found.extend(items(&self.get(&format!("Items?Ids={ids}&EnableUserData=false")).await?));
        }
        Ok(found)
    }

    /// `GET /Items/{id}/Images`: the files of an item's images on Jellyfin's machine, the first of each kind.
    pub async fn image_files(&self, item_id: &str) -> Result<Vec<(String, String)>, JellyfinError> {
        let images = self.get(&format!("Items/{}/Images", safe_id(item_id)?)).await?;
        let text = |image: &Value, name: &str| field(image, name).and_then(Value::as_str).map(str::to_string);
        let first = |image: &&Value| field(image, "ImageIndex").and_then(Value::as_i64).unwrap_or(0) == 0;
        let images = images.as_array().into_iter().flatten().filter(first);
        Ok(images.filter_map(|image| Some((text(image, "ImageType")?, text(image, "Path")?))).collect())
    }

    /// `POST /Items/{id}/Images/{kind}`: sets an item's image. It takes the place of the one it had, but a backdrop is
    /// added after the others.
    pub async fn set_image(&self, item_id: &str, kind: &str, bytes: &[u8], content_type: &str) -> Result<(), JellyfinError> {
        // Jellyfin takes the image as base64 text, under the image's own content type.
        let body = base64::engine::general_purpose::STANDARD.encode(bytes);
        let route = format!("Items/{}/Images/{kind}", safe_id(item_id)?);
        self.change(reqwest::Method::POST, &route, Some((body, content_type))).await
    }

    /// `DELETE /Items/{id}/Images/{kind}/{index}`.
    pub async fn delete_image(&self, item_id: &str, kind: &str, index: usize) -> Result<(), JellyfinError> {
        self.change(reqwest::Method::DELETE, &format!("Items/{}/Images/{kind}/{index}", safe_id(item_id)?), None).await
    }

    /// `POST /Items/{id}/Images/{kind}/{index}/Index`: swaps two of an item's backdrops.
    pub async fn swap_images(&self, item_id: &str, kind: &str, index: usize, other: usize) -> Result<(), JellyfinError> {
        let route = format!("Items/{}/Images/{kind}/{index}/Index?newIndex={other}", safe_id(item_id)?);
        self.change(reqwest::Method::POST, &route, None).await
    }

    async fn change(&self, method: reqwest::Method, route: &str, body: Option<(String, &str)>) -> Result<(), JellyfinError> {
        self.send(method, route, body).await.map(|_| ())
    }

    async fn send(&self, method: reqwest::Method, route: &str, body: Option<(String, &str)>) -> Result<reqwest::Response, JellyfinError> {
        let url = self.base.join(route).map_err(|_| JellyfinError::Decode { route: route.into() })?;
        let mut request = self
            .http
            .request(method, url)
            .header("Authorization", format!("MediaBrowser Token=\"{}\"", self.key))
            .timeout(Duration::from_secs(60));
        request = match body {
            Some((body, content_type)) => request.header("Content-Type", content_type).body(body),
            None => request.header("Content-Length", "0"),
        };
        let response = request.send().await.map_err(|error| JellyfinError::Transport(error.without_url().to_string()))?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(JellyfinError::Unauthorized(status.as_u16()));
        }
        if !status.is_success() {
            return Err(JellyfinError::Status { status: status.as_u16(), route: route.split('?').next().unwrap_or(route).into() });
        }
        Ok(response)
    }

    /// `GET /Items/{id}/Images/{kind}`: an image, scaled down to a width. `None` when the item has none.
    pub async fn image(
        &self,
        item_id: &str,
        kind: &str,
        index: u32,
        max_width: Option<u32>,
    ) -> Result<Option<JellyfinImage>, JellyfinError> {
        let kind = IMAGE_KINDS
            .into_iter()
            .find(|known| known.eq_ignore_ascii_case(kind))
            .ok_or_else(|| JellyfinError::BadId(kind.chars().take(40).collect()))?;
        let route = format!("Items/{}/Images/{kind}", safe_id(item_id)?);
        let mut url = self.base.join(&route).map_err(|_| JellyfinError::Decode { route: route.clone() })?;
        // Only backdrops have more than one.
        if kind == "Backdrop" {
            url.query_pairs_mut().append_pair("imageIndex", &index.to_string());
        }
        if let Some(width) = max_width {
            url.query_pairs_mut().append_pair("maxWidth", &width.to_string());
        }
        let transport = |error: reqwest::Error| JellyfinError::Transport(error.without_url().to_string());
        let response = self
            .http
            .get(url)
            .header("Authorization", format!("MediaBrowser Token=\"{}\"", self.key))
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(transport)?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(JellyfinError::Unauthorized(status.as_u16()));
        }
        if !status.is_success() {
            return Err(JellyfinError::Status { status: status.as_u16(), route });
        }
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok());
        let content_type = content_type.unwrap_or("image/jpeg").to_string();
        Ok(Some(JellyfinImage { bytes: response.bytes().await.map_err(transport)?.to_vec(), content_type }))
    }
}

/// Episodes come with their primary image's tag and shape, and the show's poster tag, so their pictures can be told
/// from the show's poster.
const EPISODE_FIELDS: &str =
    "Fields=PrimaryImageAspectRatio&EnableImages=true&EnableImageTypes=Primary&ImageTypeLimit=1&EnableUserData=false";

/// The same, with the provider IDs.
const PICTURE_FIELDS: &str = "Fields=ProviderIds,PrimaryImageAspectRatio&EnableImages=true&EnableImageTypes=Primary&ImageTypeLimit=1";

/// What an episode's own picture is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpisodeImage {
    None,
    /// The very file the show's poster is (the same image tag).
    ShowPoster,
    /// Taller than wide: a poster, not a still.
    PosterShaped,
    /// Wide, but other episodes of the show have the very same: a backdrop Shokofin gives an episode that has no still.
    Repeated,
    Still,
}

/// What the pictures of a show's episodes are, in their order.
pub fn episode_images(episodes: &[&Value]) -> Vec<EpisodeImage> {
    // Jellyfin's short summary of a picture, the same for the same picture. The label tells one episode in two files.
    let summary = |episode: &Value| {
        let primary = field(episode, "ImageBlurHashes").and_then(|hashes| field(hashes, "Primary"))?;
        let tag = field(episode, "ImageTags").and_then(|tags| field(tags, "Primary")).and_then(Value::as_str)?;
        Some(field(primary, tag)?.as_str()?.to_string())
    };
    let label = |episode: &Value| {
        let label = field(episode, "ProviderIds").and_then(|ids| field(ids, "Shoko Episode")).and_then(Value::as_str);
        label.or_else(|| field(episode, "Id")?.as_str()).unwrap_or_default().to_string()
    };
    let mut having: HashMap<String, HashSet<String>> = HashMap::new();
    for episode in episodes {
        if let Some(summary) = summary(episode) {
            having.entry(summary).or_default().insert(label(episode));
        }
    }
    let mut in_season: HashMap<Option<&str>, usize> = HashMap::new();
    let season = |episode: &Value| field(episode, "SeasonId").and_then(Value::as_str).map(str::to_string);
    let seasons: Vec<Option<String>> = episodes.iter().map(|episode| season(episode)).collect();
    seasons.iter().for_each(|season| *in_season.entry(season.as_deref()).or_default() += 1);
    episodes
        .iter()
        .zip(&seasons)
        .map(|(episode, season)| match episode_image(episode) {
            // A film's one episode rightly has the film's poster.
            EpisodeImage::PosterShaped if in_season[&season.as_deref()] == 1 => EpisodeImage::Still,
            EpisodeImage::Still if summary(episode).is_some_and(|summary| having[&summary].len() > 1) => EpisodeImage::Repeated,
            image => image,
        })
        .collect()
}

pub fn episode_image(episode: &Value) -> EpisodeImage {
    let tag = field(episode, "ImageTags").and_then(|tags| field(tags, "Primary")).and_then(Value::as_str);
    let Some(tag) = tag.filter(|tag| !tag.is_empty()) else { return EpisodeImage::None };
    if field(episode, "SeriesPrimaryImageTag").and_then(Value::as_str) == Some(tag) {
        return EpisodeImage::ShowPoster;
    }
    match field(episode, "PrimaryImageAspectRatio").and_then(Value::as_f64) {
        Some(ratio) if ratio < 1.0 => EpisodeImage::PosterShaped,
        _ => EpisodeImage::Still,
    }
}

fn items(page: &Value) -> Vec<Value> {
    field(page, "Items").and_then(Value::as_array).cloned().unwrap_or_default()
}

fn id_list(ids: &[String]) -> Result<String, JellyfinError> {
    Ok(ids.iter().map(|id| safe_id(id)).collect::<Result<Vec<_>, _>>()?.join(","))
}

/// A Jellyfin item ID (hexadecimal, maybe with dashes), so it is safe in a path.
fn safe_id(id: &str) -> Result<&str, JellyfinError> {
    if !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        Ok(id)
    } else {
        Err(JellyfinError::BadId(id.chars().take(40).collect()))
    }
}

/// A JSON object's field, whatever the case of its name (Jellyfin answers in PascalCase, some proxies don't).
pub fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value)
}

/// Whether Shokofin's live link to Shoko is up.
pub fn link_connected(status: &Value) -> bool {
    field(status, "IsActive").and_then(Value::as_bool).unwrap_or(false)
        || field(status, "State").and_then(Value::as_str) == Some("Connected")
}

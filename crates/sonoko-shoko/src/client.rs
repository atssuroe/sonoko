use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::sync::RwLock;
use url::Url;

use crate::error::ShokoError;
use crate::models::*;

/// How Sonoko proves who it is to Shoko.
#[derive(Clone)]
pub enum ShokoAuth {
    /// A token made in Shoko (or saved from an earlier sign-in).
    ApiKey(String),
    /// A Shoko admin user. Sonoko signs in and keeps the token in memory.
    Password { username: String, password: String },
}

impl std::fmt::Debug for ShokoAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShokoAuth::ApiKey(_) => f.write_str("ApiKey(********)"),
            ShokoAuth::Password { username, .. } => write!(f, "Password {{ username: {username:?}, password: ******** }}"),
        }
    }
}

/// Where Shoko is and how to sign in.
#[derive(Debug, Clone)]
pub struct ShokoSettings {
    /// Shoko's base URL, such as `http://shoko:8111`. A path prefix is kept.
    pub base_url: Url,
    pub auth: ShokoAuth,
    /// The device name Shoko shows for Sonoko's token.
    pub device: String,
}

/// The files query: links to episodes, absolute paths and release info.
const FILE_INCLUDE: &str = "XRefs,AbsolutePaths,ReleaseInfo";

/// One method per use case. Routes that differ between Shoko versions stay in here.
pub struct ShokoClient {
    http: reqwest::Client,
    base: Url,
    auth: ShokoAuth,
    device: String,
    key: RwLock<Option<String>>,
}

impl ShokoClient {
    pub fn new(settings: ShokoSettings) -> Result<Self, ShokoError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let mut base = settings.base_url;
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        let key = match &settings.auth {
            ShokoAuth::ApiKey(key) => Some(key.clone()),
            ShokoAuth::Password { .. } => None,
        };
        Ok(Self { http, base, auth: settings.auth, device: settings.device, key: RwLock::new(key) })
    }

    /// Shoko's base URL, ending in `/`.
    pub fn base_url(&self) -> &Url {
        &self.base
    }

    /// The API key in use, signing in first when needed.
    pub async fn api_key(&self) -> Result<String, ShokoError> {
        if let Some(key) = self.key.read().await.clone() {
            return Ok(key);
        }
        self.sign_in().await
    }

    /// Signs in with the configured user and keeps the token. With an API key configured, returns it.
    pub async fn sign_in(&self) -> Result<String, ShokoError> {
        let ShokoAuth::Password { username, password } = &self.auth else {
            let ShokoAuth::ApiKey(key) = &self.auth else { unreachable!() };
            return Ok(key.clone());
        };
        let route = "api/v3/Auth/SignIn";
        let response = self
            .http
            .post(self.base.join(route)?)
            .json(&json!({ "User": username, "Password": password, "Device": self.device }))
            .send()
            .await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN || status == StatusCode::BAD_REQUEST {
            return Err(ShokoError::Unauthorized { status: status.as_u16() });
        }
        let token: ApiToken = decode(route, response).await?;
        *self.key.write().await = Some(token.token.clone());
        Ok(token.token)
    }

    async fn send(&self, method: Method, route: &str, query: &[(&str, String)]) -> Result<reqwest::Response, ShokoError> {
        self.send_body(method, route, query, None).await
    }

    async fn send_body(
        &self,
        method: Method,
        route: &str,
        query: &[(&str, String)],
        body: Option<&serde_json::Value>,
    ) -> Result<reqwest::Response, ShokoError> {
        let url = self.base.join(route)?;
        let mut retried = false;
        loop {
            let key = self.api_key().await?;
            let mut request = self.http.request(method.clone(), url.clone()).query(query).header("apikey", &key);
            if let Some(body) = body {
                request = request.json(body);
            }
            let response = request.send().await?;
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED {
                // A token made by signing in can expire or be revoked: sign in again once.
                if !retried && matches!(self.auth, ShokoAuth::Password { .. }) {
                    retried = true;
                    *self.key.write().await = None;
                    continue;
                }
                return Err(ShokoError::Unauthorized { status: status.as_u16() });
            }
            if status == StatusCode::FORBIDDEN {
                return Err(ShokoError::Unauthorized { status: status.as_u16() });
            }
            return Ok(response);
        }
    }

    async fn get<T: DeserializeOwned>(&self, route: &str, query: &[(&str, String)]) -> Result<T, ShokoError> {
        let response = self.send(Method::GET, route, query).await?;
        decode(route, response).await
    }

    /// GET that answers `None` on 404.
    async fn get_optional<T: DeserializeOwned>(&self, route: &str, query: &[(&str, String)]) -> Result<Option<T>, ShokoError> {
        let response = self.send(Method::GET, route, query).await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        decode(route, response).await.map(Some)
    }

    /// `GET /api/v3/Init/Version`: Shoko's version. Needs no sign-in, but the key is sent anyway.
    pub async fn version(&self) -> Result<ComponentVersionSet, ShokoError> {
        self.get("api/v3/Init/Version", &[]).await
    }

    /// `GET /api/v3/Suspension`: every service Shoko can pause, AniDB's included.
    pub async fn suspensions(&self) -> Result<Vec<SuspensionProviderStatus>, ShokoError> {
        self.get("api/v3/Suspension", &[]).await
    }

    /// `GET /api/v3/Series/AniDB`: one page of every AniDB anime Shoko has cached, owned or not, restricted included.
    /// Pages start at 1; `page_size` is at most 250.
    pub async fn anidb_anime_page(&self, page: u32, page_size: u32) -> Result<ListResult<AnidbAnime>, ShokoError> {
        let query = [
            ("page", page.to_string()),
            ("pageSize", page_size.to_string()),
            ("inCollection", "True".into()),
            ("includeRestricted", "True".into()),
        ];
        self.get("api/v3/Series/AniDB", &query).await
    }

    /// `GET /api/v3/Series/AniDB/{aid}`: one cached anime, or `None` when Shoko does not have it.
    pub async fn anidb_anime(&self, aid: i64) -> Result<Option<AnidbAnime>, ShokoError> {
        self.get_optional(&format!("api/v3/Series/AniDB/{aid}"), &[]).await
    }

    /// `GET /api/v3/Series/AniDB/Relations`: one page of every relation, in both directions. `page_size` is at most 100.
    pub async fn relations_page(&self, page: u32, page_size: u32) -> Result<ListResult<SeriesRelation>, ShokoError> {
        let query = [("page", page.to_string()), ("pageSize", page_size.to_string())];
        self.get("api/v3/Series/AniDB/Relations", &query).await
    }

    /// `GET /api/v3/Series/AniDB/{aid}/Relations`: one anime's relations, or `None` when Shoko does not have it.
    pub async fn anime_relations(&self, aid: i64) -> Result<Option<Vec<SeriesRelation>>, ShokoError> {
        self.get_optional(&format!("api/v3/Series/AniDB/{aid}/Relations"), &[]).await
    }

    /// `GET /api/v3/Episode/AniDB`: one page of every AniDB episode (admin only). `page_size` is at most 1000.
    pub async fn episodes_page(&self, page: u32, page_size: u32) -> Result<ListResult<AnidbEpisode>, ShokoError> {
        let query = [("page", page.to_string()), ("pageSize", page_size.to_string())];
        self.get("api/v3/Episode/AniDB", &query).await
    }

    /// `GET /api/v3/Series/AniDB/{aid}/Episode`: every episode of one anime, or `None` when Shoko does not have it.
    /// The route hides missing, unaired and hidden episodes unless asked, so all three are asked for.
    pub async fn anime_episodes(&self, aid: i64) -> Result<Option<Vec<AnidbEpisode>>, ShokoError> {
        let query = [
            ("pageSize", "0".to_string()),
            ("includeMissing", "True".into()),
            ("includeUnaired", "True".into()),
            ("includeHidden", "True".into()),
            ("includeWatched", "True".into()),
        ];
        let page: Option<ListResult<AnidbEpisode>> = self.get_optional(&format!("api/v3/Series/AniDB/{aid}/Episode"), &query).await?;
        Ok(page.map(|page| page.list))
    }

    /// `GET /api/v3/File`: one page of files with their episode links, absolute paths and release info.
    /// `page_size` is at most 1000.
    pub async fn files_page(&self, page: u32, page_size: u32) -> Result<ListResult<File>, ShokoError> {
        let query = [("page", page.to_string()), ("pageSize", page_size.to_string()), ("include", FILE_INCLUDE.into())];
        self.get("api/v3/File", &query).await
    }

    /// `GET /api/v3/File/{id}`: one file, or `None` when Shoko no longer has it.
    pub async fn file(&self, file_id: i64) -> Result<Option<File>, ShokoError> {
        self.get_optional(&format!("api/v3/File/{file_id}"), &[("include", FILE_INCLUDE.into())]).await
    }

    /// `GET /api/v3/File/PathEndsWith`: the files with a location whose whole path ends in `path`, by that path itself.
    pub async fn files_at(&self, path: &str) -> Result<Vec<File>, ShokoError> {
        self.get("api/v3/File/PathEndsWith", &[("path", path.to_string()), ("include", FILE_INCLUDE.into())]).await
    }

    /// `GET /api/v3/Episode/AniDB/{eid}/Episode`: the IDs of the files Shoko has for an AniDB episode; none when it has
    /// no such episode of its own.
    pub async fn episode_files(&self, eid: i64) -> Result<Vec<i64>, ShokoError> {
        let route = format!("api/v3/Episode/AniDB/{eid}/Episode");
        let episode: Option<serde_json::Value> = self.get_optional(&route, &[("includeFiles", "true".to_string())]).await?;
        let files = episode.as_ref().and_then(|episode| episode["Files"].as_array()).into_iter().flatten();
        Ok(files.filter_map(|file| file["ID"].as_i64()).collect())
    }

    /// `GET /api/v3/File/{id}?include=MediaInfo`: a file's media information, or `None` when Shoko no longer has it.
    pub async fn file_media(&self, file_id: i64) -> Result<Option<FileMedia>, ShokoError> {
        self.get_optional(&format!("api/v3/File/{file_id}"), &[("include", "MediaInfo".to_string())]).await
    }

    /// `GET /api/v3/Settings`: whether Shoko renames, and whether it moves, files on import. Nothing else is kept of the
    /// answer.
    pub async fn relocates_on_import(&self) -> Result<(bool, bool), ShokoError> {
        let settings: serde_json::Value = self.get("api/v3/Settings", &[]).await?;
        let renamer = &settings["Plugins"]["Renamer"];
        Ok((renamer["RenameOnImport"].as_bool().unwrap_or(false), renamer["MoveOnImport"].as_bool().unwrap_or(false)))
    }

    /// `GET /api/v3/Settings`: whether Shoko deletes the files it finds redundant in a series whenever a release is saved
    /// for one of its files. It looks at the whole series, so saving one file's release can delete others.
    pub async fn deletes_redundant_files(&self) -> Result<bool, ShokoError> {
        let settings: serde_json::Value = self.get("api/v3/Settings", &[]).await?;
        let preferences = &settings["ReleaseComparisonPreferences"];
        Ok(preferences["AutoDeleteOnImport"].as_bool().unwrap_or(false) && preferences["AllowDeletion"].as_bool().unwrap_or(false))
    }

    /// `GET /api/v3/User/Current`: whether the key is an administrator's.
    pub async fn is_admin(&self) -> Result<bool, ShokoError> {
        let user: serde_json::Value = self.get("api/v3/User/Current", &[]).await?;
        Ok(user["IsAdmin"].as_bool().unwrap_or(false))
    }

    /// `GET /api/v3/ReleaseInfo/File/{id}`: a file's whole release record, as Shoko wrote it, or `None` when it has none
    /// (Shoko answers 204). A file Shoko doesn't have is an error.
    pub async fn release_info(&self, file_id: i64) -> Result<Option<serde_json::Value>, ShokoError> {
        let route = format!("api/v3/ReleaseInfo/File/{file_id}");
        let response = self.send(Method::GET, &route, &[]).await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        decode(&route, response).await.map(Some)
    }

    /// `POST /api/v3/ReleaseInfo/File/{id}`: saves a file's release record in place of the one it has, and with it the
    /// episodes it is linked to. Needs an admin key. Shoko may rename or move the file, and add it to MyList.
    pub async fn save_release_info(&self, file_id: i64, release: &serde_json::Value) -> Result<(), ShokoError> {
        let route = format!("api/v3/ReleaseInfo/File/{file_id}");
        check(&route, self.send_body(Method::POST, &route, &[], Some(release)).await?).await
    }

    /// `DELETE /api/v3/ReleaseInfo/File/{id}`: removes a file's release record and its links, not the file. Needs an admin key.
    pub async fn delete_release_info(&self, file_id: i64) -> Result<(), ShokoError> {
        let route = format!("api/v3/ReleaseInfo/File/{file_id}");
        check(&route, self.send(Method::DELETE, &route, &[]).await?).await
    }

    /// `GET /api/v3/ManagedFolder`: Shoko's managed folders.
    pub async fn managed_folders(&self) -> Result<Vec<ManagedFolder>, ShokoError> {
        self.get("api/v3/ManagedFolder", &[]).await
    }

    /// `GET /api/plugin/sonoko/v1/status`: the companion plugin, or `None` when it is not installed.
    pub async fn plugin_status(&self) -> Result<Option<PluginStatus>, ShokoError> {
        self.get_optional("api/plugin/sonoko/v1/status", &[]).await
    }

    /// `GET /api/v3/Series/AniDB/Search`: AniDB's title dump, cached anime or not. At most 100 results.
    pub async fn search_anidb(&self, query: &str, limit: u32) -> Result<Vec<AnidbSearchResult>, ShokoError> {
        let query = [
            ("query", query.to_string()),
            ("fuzzy", "True".into()),
            ("includeTitles", "True".into()),
            ("searchById", "True".into()),
            ("pageSize", limit.clamp(1, 100).to_string()),
            ("page", "1".into()),
        ];
        let page: ListResult<AnidbSearchResult> = self.get("api/v3/Series/AniDB/Search", &query).await?;
        Ok(page.list)
    }

    /// `GET /api/v3/Series`: one page (from 1) of every Shoko series, with its group and AniDB anime.
    pub async fn series_page(&self, page: u32, page_size: u32) -> Result<ListResult<crate::models::ShokoSeries>, ShokoError> {
        let query = [("pageSize", page_size.clamp(1, 100).to_string()), ("page", page.max(1).to_string())];
        self.get("api/v3/Series", &query).await
    }

    /// `GET /api/v3/Series/{id}`: one Shoko series, with the group directly holding it.
    pub async fn series(&self, series_id: i64) -> Result<Option<crate::models::ShokoSeries>, ShokoError> {
        self.get_optional(&format!("api/v3/Series/{series_id}"), &[]).await
    }

    /// `GET /api/v3/Group/{id}`: one group.
    pub async fn group(&self, group_id: i64) -> Result<Option<crate::models::ShokoGroup>, ShokoError> {
        self.get_optional(&format!("api/v3/Group/{group_id}"), &[]).await
    }

    /// `GET /api/v3/Series/{id}/TMDB/Season`: the TMDB seasons a series' episodes are linked to.
    pub async fn series_tmdb_seasons(&self, series_id: i64) -> Result<Vec<crate::models::TmdbSeason>, ShokoError> {
        Ok(self.get_optional(&format!("api/v3/Series/{series_id}/TMDB/Season"), &[]).await?.unwrap_or_default())
    }

    /// `GET /api/v3/Series/{id}/TMDB/Movie`: the TMDB films a series' episodes are linked to.
    pub async fn series_tmdb_movies(&self, series_id: i64) -> Result<Vec<crate::models::TmdbMovie>, ShokoError> {
        Ok(self.get_optional(&format!("api/v3/Series/{series_id}/TMDB/Movie"), &[]).await?.unwrap_or_default())
    }

    /// `GET /api/v3/Episode/{id}/TMDB/Movie`: the TMDB films an episode is linked to.
    pub async fn episode_tmdb_movies(&self, episode_id: i64) -> Result<Vec<crate::models::TmdbMovie>, ShokoError> {
        Ok(self.get_optional(&format!("api/v3/Episode/{episode_id}/TMDB/Movie"), &[]).await?.unwrap_or_default())
    }

    /// `GET /api/v3/Episode/{id}/TMDB/Episode`: the TMDB episodes a Shoko episode is linked to, numbered in whichever order
    /// is preferred in Shoko.
    pub async fn episode_tmdb_episodes(&self, episode_id: i64) -> Result<Vec<crate::models::TmdbEpisode>, ShokoError> {
        Ok(self.get_optional(&format!("api/v3/Episode/{episode_id}/TMDB/Episode"), &[]).await?.unwrap_or_default())
    }

    /// `GET /api/v3/TMDB/Episode/{id}`: a TMDB episode, numbered in TMDB's own order.
    pub async fn tmdb_episode(&self, episode_id: i64) -> Result<Option<crate::models::TmdbEpisode>, ShokoError> {
        self.get_optional(&format!("api/v3/TMDB/Episode/{episode_id}"), &[("alternateOrderingID", "default".into())]).await
    }

    /// `GET /api/v3/Series/{id}/TMDB/Show/CrossReferences/Episode`: a series' episodes and the TMDB ones they are.
    pub async fn series_tmdb_episode_links(&self, series_id: i64) -> Result<Vec<crate::models::TmdbEpisodeLink>, ShokoError> {
        self.every_page(&format!("api/v3/Series/{series_id}/TMDB/Show/CrossReferences/Episode"), 1000, &[]).await
    }

    /// `GET /api/v3/TMDB/Show/{id}`: a TMDB show.
    pub async fn tmdb_show(&self, show_id: i64) -> Result<Option<crate::models::TmdbShow>, ShokoError> {
        self.get_optional(&format!("api/v3/TMDB/Show/{show_id}"), &[]).await
    }

    /// `GET /api/v3/TMDB/Show/{id}/Season`: a show's seasons in TMDB's own order, whichever is preferred in Shoko: other
    /// sites count that way.
    pub async fn tmdb_show_seasons(&self, show_id: i64) -> Result<Vec<crate::models::TmdbSeason>, ShokoError> {
        self.every_page(&format!("api/v3/TMDB/Show/{show_id}/Season"), 100, &[("alternateOrderingID", "default")]).await
    }

    /// `GET /api/v3/TMDB/Show/{id}/Episode`: a show's episodes in TMDB's own order.
    pub async fn tmdb_show_episodes(&self, show_id: i64) -> Result<Vec<crate::models::TmdbEpisode>, ShokoError> {
        self.every_page(&format!("api/v3/TMDB/Show/{show_id}/Episode"), 1000, &[("alternateOrderingID", "default")]).await
    }

    /// Every row of a list Shoko pages; none on 404.
    async fn every_page<T: DeserializeOwned>(&self, route: &str, size: usize, query: &[(&str, &str)]) -> Result<Vec<T>, ShokoError> {
        let mut rows = Vec::new();
        for page in 1.. {
            let mut asked: Vec<(&str, String)> = query.iter().map(|(key, value)| (*key, value.to_string())).collect();
            asked.extend([("pageSize", size.to_string()), ("page", page.to_string())]);
            let Some(found) = self.get_optional::<ListResult<T>>(route, &asked).await? else { break };
            let count = found.list.len();
            rows.extend(found.list);
            if count < size {
                break;
            }
        }
        Ok(rows)
    }

    /// `GET /api/v3/TMDB/Season/{id}`: a TMDB season (`id`: a number, or an alternate ordering's hexadecimal ID).
    pub async fn tmdb_season(&self, season_id: &str) -> Result<Option<crate::models::TmdbSeason>, ShokoError> {
        if season_id.is_empty() || !season_id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(None);
        }
        self.get_optional(&format!("api/v3/TMDB/Season/{season_id}"), &[]).await
    }

    /// `GET /api/v3/TMDB/Movie/{id}`: a TMDB film.
    pub async fn tmdb_movie(&self, movie_id: i64) -> Result<Option<crate::models::TmdbMovie>, ShokoError> {
        self.get_optional(&format!("api/v3/TMDB/Movie/{movie_id}"), &[]).await
    }

    /// `GET /api/v3/Episode/{id}/Images`: an episode's own images by type.
    pub async fn episode_images(&self, episode_id: i64) -> Result<Option<crate::models::ShokoImages>, ShokoError> {
        self.get_optional(&format!("api/v3/Episode/{episode_id}/Images"), &[]).await
    }

    /// `GET /api/v3/Episode/{id}`: the AniDB ID of a Shoko episode.
    pub async fn episode_anidb_id(&self, episode_id: i64) -> Result<Option<i64>, ShokoError> {
        let episode: Option<serde_json::Value> = self.get_optional(&format!("api/v3/Episode/{episode_id}"), &[]).await?;
        Ok(episode.and_then(|episode| episode["IDs"]["AniDB"].as_i64()))
    }

    /// `GET .../Images` of an entity: every image it can show, linked entries' included. `None`: no such entity.
    pub async fn entity_images(&self, entity: &ImageEntity) -> Result<Option<crate::models::ShokoImages>, ShokoError> {
        let id = &entity.id;
        let route = match (entity.source, entity.kind) {
            ("TMDB", "Series") => format!("api/v3/TMDB/Show/{id}/Images"),
            ("TMDB", "Collection") => format!("api/v3/TMDB/Movie/Collection/{id}/Images"),
            ("TMDB", kind) => format!("api/v3/TMDB/{kind}/{id}/Images"),
            (_, kind) => format!("api/v3/{kind}/{id}/Images"),
        };
        self.get_optional(&route, &[]).await
    }

    /// `GET /api/v3/Image/Management/CrossReference/Entity/...`: the entity's own links to images of a type (Primary,
    /// Backdrop, Logo, ...), without those it borrows from linked entries. Needs an administrator, as all below do.
    pub async fn image_links(&self, entity: &ImageEntity, image_type: &str) -> Result<Vec<ImageLink>, ShokoError> {
        let mut links = Vec::new();
        for page in 1.. {
            let query = [
                ("imageType", image_type.to_string()),
                ("linkedEntityImages", "false".into()),
                ("pageSize", "100".into()),
                ("page", page.to_string()),
            ];
            let found: ListResult<ImageLink> = self.get(&links_route(entity), &query).await?;
            let last = found.list.len() < 100;
            links.extend(found.list);
            if last {
                break;
            }
        }
        Ok(links)
    }

    /// `POST /api/v3/Image/Management/CrossReference/Entity/...`: links an image to an entity as its preferred one.
    pub async fn link_preferred_image(&self, entity: &ImageEntity, image_type: &str, uid: &str) -> Result<(), ShokoError> {
        let route = links_route(entity);
        let body = serde_json::json!({ "ImageID": uid, "ImageType": image_type, "IsPreferred": true, "IsDesired": true });
        check(&route, self.send_body(Method::POST, &route, &[], Some(&body)).await?).await
    }

    /// `PUT` or `DELETE /api/v3/Image/Management/CrossReference/{id}/Preferred`: makes a linked image the preferred one,
    /// or no longer so.
    pub async fn set_link_preferred(&self, link_id: i64, preferred: bool) -> Result<(), ShokoError> {
        let route = format!("api/v3/Image/Management/CrossReference/{link_id}/Preferred");
        check(&route, self.send(if preferred { Method::PUT } else { Method::DELETE }, &route, &[]).await?).await
    }

    /// `PATCH /api/v3/Image/Management/CrossReference/{id}`: whether a linked image is offered.
    pub async fn set_link_flags(&self, link_id: i64, enabled: bool, desired: bool) -> Result<(), ShokoError> {
        let route = format!("api/v3/Image/Management/CrossReference/{link_id}");
        let body = serde_json::json!({ "IsEnabled": enabled, "IsDesired": desired });
        check(&route, self.send_body(Method::PATCH, &route, &[], Some(&body)).await?).await
    }

    /// `DELETE /api/v3/Image/Management/CrossReference/{id}`: unlinks an image. The image itself stays.
    pub async fn remove_link(&self, link_id: i64) -> Result<(), ShokoError> {
        let route = format!("api/v3/Image/Management/CrossReference/{link_id}");
        check(&route, self.send(Method::DELETE, &route, &[]).await?).await
    }

    /// `POST /api/v3/Image/Management/{uid}/Download`: has Shoko fetch an image it only knows the address of.
    pub async fn download_image(&self, uid: &str) -> Result<(), ShokoError> {
        let route = format!("api/v3/Image/Management/{uid}/Download");
        check(&route, self.send(Method::POST, &route, &[]).await?).await
    }

    /// `POST /api/v3/Image/Management/Upload`: stores a user's image, linked to nothing yet. Shoko answers the same
    /// image for the same bytes.
    pub async fn upload_image(&self, bytes: Vec<u8>, content_type: &str) -> Result<ShokoImage, ShokoError> {
        let route = "api/v3/Image/Management/Upload";
        let part = reqwest::multipart::Part::bytes(bytes).file_name("image").mime_str(content_type)?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let key = self.api_key().await?;
        decode(route, self.http.post(self.base.join(route)?).header("apikey", &key).multipart(form).send().await?).await
    }

    /// `GET /api/v3/Group`: one page (from 1) of every group, subgroups and empty ones included.
    pub async fn groups_page(&self, page: u32, page_size: u32) -> Result<ListResult<crate::models::ShokoGroup>, ShokoError> {
        let query = [
            ("pageSize", page_size.clamp(1, 100).to_string()),
            ("page", page.max(1).to_string()),
            ("includeEmpty", "true".into()),
            ("topLevelOnly", "false".into()),
        ];
        self.get("api/v3/Group", &query).await
    }

    /// `GET /api/v3/Group/{id}/UserData`: the signed-in user's tags on a group.
    pub async fn group_user_data(&self, group_id: i64) -> Result<crate::models::GroupUserData, ShokoError> {
        self.get(&format!("api/v3/Group/{group_id}/UserData"), &[]).await
    }

    /// `PUT /api/v3/Group/{id}/UserData`: sets the signed-in user's tags on a group.
    pub async fn set_group_user_tags(&self, group_id: i64, tags: &[String]) -> Result<(), ShokoError> {
        let route = format!("api/v3/Group/{group_id}/UserData");
        let response = self.send_body(Method::PUT, &route, &[], Some(&serde_json::json!({ "UserTags": tags }))).await?;
        check(&route, response).await
    }

    /// `GET /api/v3/Group/{id}/Images`: a group's images by type, its preferred ones marked.
    pub async fn group_images(&self, group_id: i64) -> Result<crate::models::ShokoImages, ShokoError> {
        self.get(&format!("api/v3/Group/{group_id}/Images"), &[]).await
    }

    /// `PUT /api/v3/Group/{id}/Images/{type}/Default`: makes an image the group's preferred one of a type. `false`
    /// when this Shoko does not have the image.
    pub async fn set_group_default_image(&self, group_id: i64, image_type: &str, uid: &str) -> Result<bool, ShokoError> {
        let route = format!("api/v3/Group/{group_id}/Images/{image_type}/Default");
        let response = self.send_body(Method::PUT, &route, &[], Some(&serde_json::json!({ "ID": uid }))).await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        check(&route, response).await.map(|()| true)
    }

    /// `POST /api/v3/Group/{id}/Images/{type}/Upload?preferred=true`: uploads an image as the group's preferred one.
    pub async fn upload_group_image(&self, group_id: i64, image_type: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), ShokoError> {
        let route = format!("api/v3/Group/{group_id}/Images/{image_type}/Upload");
        let url = self.base.join(&route)?;
        let key = self.api_key().await?;
        let content_type = if content_type.contains('/') { content_type } else { "application/octet-stream" };
        let part = reqwest::multipart::Part::bytes(bytes).file_name("image").mime_str(content_type)?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let response = self.http.post(url).query(&[("preferred", "true")]).header("apikey", &key).multipart(form).send().await?;
        check(&route, response).await
    }

    /// `GET /api/v3/Image/{uid}`: an image's bytes, or `None` when Shoko does not hold it.
    pub async fn image_bytes(&self, uid: &str) -> Result<Option<Vec<u8>>, ShokoError> {
        let route = format!("api/v3/Image/{uid}");
        let response = self.send(Method::GET, &route, &[]).await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let status = response.status();
        if !status.is_success() {
            return Err(ShokoError::Status { status: status.as_u16(), route, body: String::new() });
        }
        Ok(Some(response.bytes().await?.to_vec()))
    }

    /// `POST /api/v3/Group`: a new group holding these series (moved out of their groups; Shoko removes groups left
    /// empty), under `parent_group` or at the top level. Needs an admin key.
    pub async fn create_group(&self, write: &crate::models::GroupWrite) -> Result<crate::models::ShokoGroup, ShokoError> {
        let route = "api/v3/Group";
        let body = group_body(write);
        let response = self.send_body(Method::POST, route, &[], Some(&body)).await?;
        decode(route, response).await
    }

    /// `PUT /api/v3/Group/{id}`: moves these series into the group and sets the details given.
    pub async fn update_group(&self, group_id: i64, write: &crate::models::GroupWrite) -> Result<crate::models::ShokoGroup, ShokoError> {
        let route = format!("api/v3/Group/{group_id}");
        let body = group_body(write);
        let response = self.send_body(Method::PUT, &route, &[], Some(&body)).await?;
        decode(&route, response).await
    }

    /// `GET /api/v3/AiringSchedule/Calendar`: the original and subtitled airings between two times (RFC 3339), one per
    /// episode, by UTC day, for every anime Shoko knows (in the collection or not). Date-only AniDB entries are left
    /// out: Sonoko has those dates itself.
    pub async fn airing_calendar(&self, from: &str, to: &str) -> Result<Vec<crate::models::AiringCalendarDay>, ShokoError> {
        let query = [
            ("from", from.to_string()),
            ("to", to.to_string()),
            ("timeZone", "UTC".into()),
            ("everyChannel", "false".into()),
            ("kind", "Original,Subtitled".into()),
            ("inCollection", "true".into()),
            ("includeDateOnly", "false".into()),
            ("preferredOnly", "true".into()),
        ];
        self.get("api/v3/AiringSchedule/Calendar", &query).await
    }

    /// `POST /api/plugin/sonoko/v1/fetch?aid=`: asks the companion plugin to fetch an anime from AniDB, within Shoko's
    /// own rate limits. Answers `false` when the plugin is not installed.
    pub async fn plugin_fetch(&self, aid: i64) -> Result<bool, ShokoError> {
        let route = "api/plugin/sonoko/v1/fetch";
        let response = self.send(Method::POST, route, &[("aid", aid.to_string())]).await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        check(route, response).await.map(|()| true)
    }

    /// `POST /api/v3/Series/AniDB/{aid}/Refresh`: queues Shoko's AniDB refresh for an anime, without its relations and
    /// without adding it to the collection. Needs an admin key.
    pub async fn refresh_anidb(&self, aid: i64) -> Result<(), ShokoError> {
        let route = format!("api/v3/Series/AniDB/{aid}/Refresh");
        let query = [("downloadRelations", "False".to_string()), ("createSeriesEntry", "False".into()), ("immediate", "False".into())];
        let response = self.send(Method::POST, &route, &query).await?;
        check(&route, response).await
    }

    /// `POST /api/v3/ManagedFolder/NotifyChangeDetected`: tells Shoko a file appeared at an absolute path (as Shoko
    /// sees it), so it is hashed and identified straight away. Needs an admin key; Shoko refuses a path outside its
    /// managed folders.
    pub async fn notify_change_detected(&self, path: &str) -> Result<(), ShokoError> {
        let route = "api/v3/ManagedFolder/NotifyChangeDetected";
        let body = serde_json::json!({ "path": path, "updateMylist": true });
        let response = self.send_body(Method::POST, route, &[], Some(&body)).await?;
        check(route, response).await
    }

    /// `DELETE /api/v3/File/Location/{id}`: deletes a file location and the file on disk, through Shoko so its
    /// database stays consistent. Needs an admin key.
    pub async fn delete_file_location(&self, location_id: i64) -> Result<(), ShokoError> {
        let route = format!("api/v3/File/Location/{location_id}");
        let response = self.send(Method::DELETE, &route, &[("deleteFile", "true".into()), ("deleteFolder", "true".into())]).await?;
        check(&route, response).await
    }

    /// `DELETE /api/v3/File/Location/{id}?deleteFile=false`: makes Shoko forget a file location whose file was moved
    /// out of the library, leaving whatever is at the path alone. An empty folder left behind goes. Needs an admin
    /// key.
    pub async fn forget_file_location(&self, location_id: i64) -> Result<(), ShokoError> {
        let route = format!("api/v3/File/Location/{location_id}");
        let response = self.send(Method::DELETE, &route, &[("deleteFile", "false".into()), ("deleteFolder", "true".into())]).await?;
        check(&route, response).await
    }

    /// An image from Shoko's image API (`route` as [`crate::models::Image::route`] gives it): the bytes and their
    /// content type, or `None` when Shoko has no such image.
    pub async fn image(&self, route: &str) -> Result<Option<(Vec<u8>, String)>, ShokoError> {
        let route = route.trim_start_matches('/');
        let response = self.send(Method::GET, route, &[]).await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(ShokoError::Status { status: status.as_u16(), route: route.to_string(), body: String::new() });
        }
        let kind =
            response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("image/jpeg").to_string();
        Ok(Some((response.bytes().await?.to_vec(), kind)))
    }

    /// The SignalR aggregate hub's URL for the given feeds, as a WebSocket URL carrying the API key.
    pub async fn aggregate_hub_url(&self, feeds: &[&str]) -> Result<Url, ShokoError> {
        let key = self.api_key().await?;
        let mut url = self.base.join("signalr/aggregate")?;
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme).map_err(|()| ShokoError::SignalR("cannot build a WebSocket URL".into()))?;
        url.query_pairs_mut().append_pair("feeds", &feeds.join(",")).append_pair("apikey", &key);
        Ok(url)
    }
}

/// Accepts any successful answer, whatever its body.
fn links_route(entity: &ImageEntity) -> String {
    format!("api/v3/Image/Management/CrossReference/Entity/{}/{}/{}", entity.source, entity.kind, entity.id)
}

/// Shoko's `CreateOrUpdateGroupBody`: the series to put in the group, a custom name, and the preferred series.
fn group_body(write: &crate::models::GroupWrite) -> serde_json::Value {
    let mut body = serde_json::json!({ "SeriesIDs": write.series });
    if let Some(name) = &write.name {
        body["Name"] = serde_json::json!(name);
        body["HasCustomName"] = serde_json::json!(true);
    }
    if let Some(description) = &write.description {
        body["Description"] = serde_json::json!(description);
        body["HasCustomDescription"] = serde_json::json!(true);
    }
    if let Some(main) = write.preferred_series {
        body["PreferredSeriesID"] = serde_json::json!(main);
    }
    if let Some(parent) = write.parent_group {
        body["ParentGroupID"] = serde_json::json!(parent);
    }
    body
}

async fn check(route: &str, response: reqwest::Response) -> Result<(), ShokoError> {
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let body = response.text().await.unwrap_or_default();
    Err(ShokoError::Status { status: status.as_u16(), route: route.to_string(), body: body.chars().take(500).collect() })
}

async fn decode<T: DeserializeOwned>(route: &str, response: reqwest::Response) -> Result<T, ShokoError> {
    let status = response.status();
    let body = response.bytes().await?;
    if !status.is_success() {
        let text = String::from_utf8_lossy(&body);
        let text: String = text.chars().take(500).collect();
        return Err(ShokoError::Status { status: status.as_u16(), route: route.to_string(), body: text });
    }
    serde_json::from_slice(&body).map_err(|source| ShokoError::Decode { route: route.to_string(), source })
}

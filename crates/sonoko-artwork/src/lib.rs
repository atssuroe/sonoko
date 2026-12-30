//! The sites Sonoko can take artwork from (`docs/artwork.md`, phase 4). Each answers for a title with the same [`Image`]s.
//!
//! - TMDB (<https://developer.themoviedb.org>): needs an account's API Read Access Token.
//! - fanart.tv (<https://api.fanart.tv>): needs a personal key, a project key or both. Shows go by TVDB ID.
//! - MediUX (<https://docs.mediux.io/api/>): needs no key for reading. Its show, season, film and collection IDs are TMDB's.
//! - TheTVDB (<https://thetvdb.github.io/v4-api/>): needs a project's v4 key, and for some keys a subscriber's PIN. Shows
//!   only, by TVDB ID: it numbers seasons its own way.
//!
//! Keys go in headers (TheTVDB's in the body of its sign-in), never in an address. Only addresses the sites themselves gave are fetched.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Response, StatusCode, header};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use thiserror::Error;
use url::Url;

/// The largest picture taken.
pub const MAX_IMAGE: usize = 20 * 1024 * 1024;
/// When a site says to slow down without saying for how long (MediUX asks for this much).
const PAUSE: Duration = Duration::from_secs(10 * 60);
/// MediUX wants to know who is asking and where to reach them.
const USER_AGENT: &str = concat!("Sonoko/", env!("CARGO_PKG_VERSION"), " (+https://github.com/atssuroe/sonoko)");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Tmdb,
    Fanart,
    Mediux,
    Tvdb,
}

impl Source {
    pub const ALL: [Self; 4] = [Self::Tmdb, Self::Fanart, Self::Mediux, Self::Tvdb];

    pub fn key(self) -> &'static str {
        match self {
            Self::Tmdb => "tmdb",
            Self::Fanart => "fanart",
            Self::Mediux => "mediux",
            Self::Tvdb => "tvdb",
        }
    }

    /// Its name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tmdb => "TMDB",
            Self::Fanart => "fanart.tv",
            Self::Mediux => "MediUX",
            Self::Tvdb => "TheTVDB",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.key() == key)
    }
}

#[derive(Debug, Error)]
pub enum SourceError {
    #[error("could not reach {site}: {}", transport_detail(.error))]
    Transport { site: &'static str, error: reqwest::Error },
    #[error("{site} refused the key (HTTP {status}): check it in Settings > General > Artwork")]
    Unauthorized { site: &'static str, status: u16 },
    #[error("{site} asks Sonoko to wait before asking again")]
    Slower { site: &'static str, wait: Duration },
    #[error("{site} answered HTTP {status}")]
    Status { site: &'static str, status: u16 },
    #[error("unexpected answer from {site}: {error}")]
    Decode { site: &'static str, error: serde_json::Error },
    #[error("the picture from {site} is over 20 MB")]
    TooLarge { site: &'static str },
}

/// The error chain of a transport failure, without the address.
fn transport_detail(error: &reqwest::Error) -> String {
    let mut text = if error.is_timeout() { "timed out".to_string() } else { "connection failed".to_string() };
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        text = format!("{text}: {inner}");
        source = inner.source();
    }
    text
}

/// What artwork is asked for, by TMDB's IDs (and TVDB's, for fanart.tv).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Title {
    /// fanart.tv answers with the seasons' posters too.
    Show {
        tmdb: i64,
        tvdb: Option<i64>,
    },
    Season {
        show: i64,
        number: i64,
        id: i64,
    },
    /// On TMDB. MediUX has an episode's pictures with its season's.
    Episode {
        show: i64,
        season: i64,
        number: i64,
    },
    Movie(i64),
    Collection(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Poster,
    Backdrop,
    Logo,
    Thumb,
    Banner,
    ClearArt,
    Disc,
    /// An episode's.
    Still,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// The site's name for it, fit for a path.
    pub id: String,
    pub kind: Kind,
    pub url: Url,
    pub preview: Url,
    /// ISO 639-1; none for a picture without words, or when the site doesn't say.
    pub language: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// Who made it, on MediUX.
    pub creator: Option<String>,
    /// The season a show's image is for.
    pub season: Option<i64>,
    /// The episode a season's image is for.
    pub episode: Option<i64>,
    /// The MediUX set it belongs to.
    pub set: Option<(SetKind, i64)>,
}

/// A kind of MediUX set, by whose set it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SetKind {
    Show,
    Movie,
    Collection,
    /// One maker's sets of several titles, meant to go together.
    Boxset,
}

impl SetKind {
    /// MediUX's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Show => "showSet",
            Self::Movie => "movieSet",
            Self::Collection => "collectionSet",
            Self::Boxset => "boxset",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [Self::Show, Self::Movie, Self::Collection, Self::Boxset].into_iter().find(|kind| kind.name() == name)
    }

    fn route(self) -> &'static str {
        match self {
            Self::Show => "show-set",
            Self::Movie => "movie-set",
            Self::Collection => "collection-set",
            Self::Boxset => "boxsets",
        }
    }
}

/// A MediUX set, without its pictures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetInfo {
    pub id: i64,
    pub title: String,
    pub creator: String,
    pub language: Option<String>,
    pub downloads: i64,
    pub updated: String,
}

/// What a set's picture is of, by TMDB's IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Of {
    Show(i64),
    Season { show: i64, number: i64 },
    Episode { show: i64, season: i64, number: i64 },
    Movie(i64),
    Collection(i64),
}

/// A set with its pictures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    pub info: SetInfo,
    pub description: Option<String>,
    /// The boxset it is part of.
    pub boxset: Option<i64>,
    /// How many sets it is made of: more than one only in a boxset.
    pub sets: usize,
    pub pictures: Vec<(Of, Image)>,
}

#[derive(Debug)]
pub enum Answer<T = Vec<Image>> {
    /// `etag` names this state of the answer, for asking again.
    Found { found: T, etag: Option<String> },
    /// The same as the one with the given `etag`.
    Unchanged,
}

/// Where the sites are. Tests point these at a stand-in.
#[derive(Debug, Clone)]
pub struct Sites {
    pub tmdb: Url,
    pub tmdb_images: Url,
    pub fanart: Url,
    pub mediux: Url,
    pub mediux_images: Url,
    pub tvdb: Url,
}

impl Default for Sites {
    fn default() -> Self {
        let url = |text: &str| Url::parse(text).expect("the address parses");
        Self {
            tmdb: url("https://api.themoviedb.org/3/"),
            tmdb_images: url("https://image.tmdb.org/t/p/"),
            fanart: url("https://webservice.fanart.tv/v3.2/"),
            mediux: url("https://api.mediux.io/"),
            mediux_images: url("https://img.mediux.io/"),
            tvdb: url("https://api4.thetvdb.com/v4/"),
        }
    }
}

/// The sites to use: each is off without what it needs.
#[derive(Clone, Default)]
pub struct Access {
    pub tmdb_token: Option<String>,
    pub fanart_key: Option<String>,
    pub fanart_personal_key: Option<String>,
    pub mediux: bool,
    pub tvdb_key: Option<String>,
    /// A subscriber's, for a key that asks for one.
    pub tvdb_pin: Option<String>,
}

impl Access {
    pub fn has(&self, source: Source) -> bool {
        match source {
            Source::Tmdb => self.tmdb_token.is_some(),
            Source::Fanart => self.fanart_key.is_some() || self.fanart_personal_key.is_some(),
            Source::Mediux => self.mediux,
            Source::Tvdb => self.tvdb_key.is_some(),
        }
    }
}

/// A sign-in at TheTVDB, good for a month. Kept over clients, which are made for each use.
#[derive(Clone, Default)]
pub struct TvdbSession(Arc<tokio::sync::Mutex<Option<SignedIn>>>);

struct SignedIn {
    /// Whose it is: other keys need another.
    key: Option<String>,
    pin: Option<String>,
    token: String,
    /// The kinds of its shows' pictures, by TheTVDB's numbers for them.
    kinds: Arc<HashMap<i64, Kind>>,
}

pub struct ArtworkClient {
    http: reqwest::Client,
    sites: Sites,
    access: Access,
    tvdb: TvdbSession,
}

impl ArtworkClient {
    pub fn new(sites: Sites, access: Access, tvdb: TvdbSession) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .user_agent(USER_AGENT)
            .build()
            .expect("the client builds");
        Self { http, sites, access, tvdb }
    }

    pub fn access(&self) -> &Access {
        &self.access
    }

    /// A title's images on a site: none for a title it doesn't have.
    pub async fn images(&self, source: Source, title: &Title, etag: Option<&str>) -> Result<Answer, SourceError> {
        let Some(route) = route(source, title) else { return Ok(Answer::Found { found: vec![], etag: None }) };
        match source {
            Source::Tmdb => self.answer(source, &route, etag, |found| self.tmdb(found)).await,
            Source::Fanart => self.answer(source, &route, etag, |found: Value| self.fanart(&found)).await,
            Source::Mediux => self.answer(source, &route, etag, |found| self.mediux(found)).await,
            Source::Tvdb => self.tvdb_images(&route).await,
        }
    }

    /// The sets MediUX has for a show, a film or a collection, newest first.
    pub async fn sets(&self, kind: SetKind, tmdb: i64, etag: Option<&str>) -> Result<Answer<Vec<SetInfo>>, SourceError> {
        let list = match kind {
            SetKind::Show => "shows",
            SetKind::Movie => "movies",
            SetKind::Collection => "collections",
            // Nothing says which boxsets a title is in, but its sets do.
            SetKind::Boxset => return Ok(Answer::Found { found: vec![], etag: None }),
        };
        let read = |found: MediuxData<Vec<MediuxSet>>| found.data.into_iter().map(MediuxSet::info).collect();
        self.answer(Source::Mediux, &format!("{list}/{tmdb}/sets"), etag, read).await
    }

    /// A MediUX set with its pictures; none when it is gone.
    pub async fn set(&self, kind: SetKind, id: i64, etag: Option<&str>) -> Result<Answer<Option<Set>>, SourceError> {
        let read = |found: MediuxData<MediuxSet>| Some(self.mediux_set(kind, found.data));
        self.answer(Source::Mediux, &format!("{}/{id}", kind.route()), etag, read).await
    }

    async fn answer<A: DeserializeOwned, T: Default>(
        &self,
        source: Source,
        route: &str,
        etag: Option<&str>,
        read: impl FnOnce(A) -> T,
    ) -> Result<Answer<T>, SourceError> {
        let mut request = self.request(source, route);
        if let Some(etag) = etag {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let response = self.send(source, request).await?;
        match response.status() {
            StatusCode::NOT_MODIFIED => return Ok(Answer::Unchanged),
            StatusCode::NOT_FOUND | StatusCode::GONE => return Ok(Answer::Found { found: T::default(), etag: None }),
            status if !status.is_success() => return Err(SourceError::Status { site: source.name(), status: status.as_u16() }),
            _ => {}
        }
        let etag = response.headers().get(header::ETAG).and_then(|etag| etag.to_str().ok()).map(str::to_string);
        Ok(Answer::Found { found: read(decode(source, response).await?), etag })
    }

    /// A show's TVDB ID, by TMDB.
    pub async fn tvdb_id(&self, tmdb: i64, etag: Option<&str>) -> Result<Answer<Option<i64>>, SourceError> {
        let read = |found: Value| found["tvdb_id"].as_i64().filter(|id| *id > 0);
        self.answer(Source::Tmdb, &format!("tv/{tmdb}/external_ids"), etag, read).await
    }

    /// TheTVDB's token and the kinds of its pictures, signing in when there is none for these keys. `stale`: a token it
    /// no longer takes.
    async fn tvdb_token(&self, stale: Option<&str>) -> Result<(String, Arc<HashMap<i64, Kind>>), SourceError> {
        let site = Source::Tvdb;
        let mut session = self.tvdb.0.lock().await;
        if let Some(known) = session
            .as_ref()
            .filter(|known| known.key == self.access.tvdb_key && known.pin == self.access.tvdb_pin && Some(known.token.as_str()) != stale)
        {
            return Ok((known.token.clone(), known.kinds.clone()));
        }
        let mut body = json!({ "apikey": self.access.tvdb_key });
        if let Some(pin) = &self.access.tvdb_pin {
            body["pin"] = json!(pin);
        }
        let address = self.sites.tvdb.join("login").expect("the route parses");
        let response = checked(site, self.send(site, self.http.post(address).json(&body)).await?)?;
        let found: Value = decode(site, response).await?;
        let token = found["data"]["token"].as_str().unwrap_or_default().to_string();
        let address = self.sites.tvdb.join("artwork/types").expect("the route parses");
        let response = checked(site, self.send(site, self.http.get(address).bearer_auth(&token)).await?)?;
        let types: Value = decode(site, response).await?;
        let kinds = types["data"].as_array().into_iter().flatten().filter_map(|kind| {
            if !kind["recordType"].as_str()?.eq_ignore_ascii_case("series") {
                return None;
            }
            let of = match kind["name"].as_str()?.to_ascii_lowercase().as_str() {
                "poster" => Kind::Poster,
                "background" => Kind::Backdrop,
                "clearlogo" => Kind::Logo,
                "banner" => Kind::Banner,
                "clearart" => Kind::ClearArt,
                _ => return None,
            };
            Some((kind["id"].as_i64()?, of))
        });
        let kinds = Arc::new(kinds.collect::<HashMap<i64, Kind>>());
        let (key, pin) = (self.access.tvdb_key.clone(), self.access.tvdb_pin.clone());
        *session = Some(SignedIn { key, pin, token: token.clone(), kinds: kinds.clone() });
        Ok((token, kinds))
    }

    async fn tvdb_images(&self, route: &str) -> Result<Answer, SourceError> {
        let site = Source::Tvdb;
        let address = self.sites.tvdb.join(route).expect("routes are made of numbers");
        let (mut token, mut kinds) = self.tvdb_token(None).await?;
        let mut response = self.send(site, self.http.get(address.clone()).bearer_auth(&token)).await;
        if matches!(response, Err(SourceError::Unauthorized { .. })) {
            // Its month is over.
            (token, kinds) = self.tvdb_token(Some(&token)).await?;
            response = self.send(site, self.http.get(address).bearer_auth(&token)).await;
        }
        let response = response?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(Answer::Found { found: vec![], etag: None });
        }
        let found: Value = decode(site, checked(site, response)?).await?;
        let mut all: Vec<(f64, Image)> = Vec::new();
        for picture in found["data"]["artworks"].as_array().into_iter().flatten() {
            let Some(kind) = picture["type"].as_i64().and_then(|kind| kinds.get(&kind)).copied() else { continue };
            // An address of a folder stands for no picture.
            let address = |name: &str| {
                picture[name].as_str().and_then(|url| Url::parse(url).ok()).filter(|url| self.is_tvdb(url) && usable(url.path()))
            };
            let (Some(id), Some(url)) = (picture["id"].as_i64(), address("image")) else { continue };
            let words = picture["includesText"] != false;
            let image = Image {
                id: id.to_string(),
                kind,
                preview: address("thumbnail").unwrap_or_else(|| url.clone()),
                url,
                language: picture["language"].as_str().filter(|code| words && !code.is_empty()).map(two_letters),
                width: picture["width"].as_i64().filter(|width| *width > 0),
                height: picture["height"].as_i64().filter(|height| *height > 0),
                creator: None,
                season: None,
                episode: None,
                set: None,
            };
            all.push((picture["score"].as_f64().unwrap_or_default(), image));
        }
        // The best liked first, as the other sites have it.
        all.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        Ok(Answer::Found { found: all.into_iter().map(|(_, image)| image).collect(), etag: None })
    }

    fn is_tvdb(&self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default();
        host == "thetvdb.com" || host.ends_with(".thetvdb.com") || url.origin() == self.sites.tvdb.origin()
    }

    /// Whether a site answers, with these keys.
    pub async fn test(&self, source: Source) -> Result<(), SourceError> {
        // fanart.tv has nothing but titles: this is a film it has long had.
        let route = match source {
            Source::Tmdb => "authentication",
            Source::Fanart => "movies/550",
            Source::Mediux => "config",
            Source::Tvdb => {
                *self.tvdb.0.lock().await = None;
                return self.tvdb_token(None).await.map(|_| ());
            }
        };
        let response = self.send(source, self.request(source, route)).await?;
        match response.status() {
            status if status.is_success() => Ok(()),
            status => Err(SourceError::Status { site: source.name(), status: status.as_u16() }),
        }
    }

    /// A picture's bytes, and its type as the site says.
    pub async fn fetch(&self, source: Source, url: &Url) -> Result<(Vec<u8>, String), SourceError> {
        let site = source.name();
        // The image hosts take no keys, and get none.
        let mut response = self.send(source, self.http.get(url.clone())).await?;
        if !response.status().is_success() {
            return Err(SourceError::Status { site, status: response.status().as_u16() });
        }
        let kind = response.headers().get(header::CONTENT_TYPE).and_then(|kind| kind.to_str().ok()).unwrap_or_default().to_string();
        let mut bytes = Vec::new();
        while let Some(part) = response.chunk().await.map_err(|error| SourceError::Transport { site, error })? {
            if bytes.len() + part.len() > MAX_IMAGE {
                return Err(SourceError::TooLarge { site });
            }
            bytes.extend_from_slice(&part);
        }
        Ok((bytes, kind))
    }

    fn request(&self, source: Source, route: &str) -> reqwest::RequestBuilder {
        let site = match source {
            Source::Tmdb => &self.sites.tmdb,
            Source::Fanart => &self.sites.fanart,
            Source::Mediux => &self.sites.mediux,
            Source::Tvdb => &self.sites.tvdb,
        };
        let mut request = self.http.get(site.join(route).expect("routes are made of numbers")).header(header::ACCEPT, "application/json");
        match source {
            Source::Tmdb => request = request.bearer_auth(self.access.tmdb_token.as_deref().unwrap_or_default()),
            Source::Fanart => {
                // Either does alone; with both, fanart.tv goes by the personal one.
                if let Some(key) = &self.access.fanart_key {
                    request = request.header("api-key", key);
                }
                if let Some(key) = &self.access.fanart_personal_key {
                    request = request.header("client-key", key);
                }
            }
            // TheTVDB's token is given where it is asked.
            Source::Mediux | Source::Tvdb => {}
        }
        request
    }

    async fn send(&self, source: Source, request: reqwest::RequestBuilder) -> Result<Response, SourceError> {
        let site = source.name();
        let response = request.send().await.map_err(|error| SourceError::Transport { site, error: error.without_url() })?;
        match response.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(SourceError::Unauthorized { site, status: response.status().as_u16() }),
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
                let after = response.headers().get(header::RETRY_AFTER).and_then(|after| after.to_str().ok()?.parse().ok());
                Err(SourceError::Slower { site, wait: after.map_or(PAUSE, |after: u64| Duration::from_secs(after.min(24 * 60 * 60))) })
            }
            _ => Ok(response),
        }
    }

    fn tmdb(&self, found: TmdbImages) -> Vec<Image> {
        let list = |list: Vec<TmdbImage>, kind: Kind, size: &str| -> Vec<Image> {
            list.into_iter()
                .filter_map(|image| {
                    let id = image.file_path.strip_prefix('/').filter(|id| usable(id) && !id.contains('/'))?.to_string();
                    Some(Image {
                        url: self.sites.tmdb_images.join(&format!("original/{id}")).ok()?,
                        preview: self.sites.tmdb_images.join(&format!("{size}/{id}")).ok()?,
                        id,
                        kind,
                        language: language(image.iso_639_1),
                        width: image.width,
                        height: image.height,
                        creator: None,
                        season: None,
                        episode: None,
                        set: None,
                    })
                })
                .collect()
        };
        let mut all = list(found.posters, Kind::Poster, "w342");
        all.extend(list(found.backdrops, Kind::Backdrop, "w780"));
        all.extend(list(found.logos, Kind::Logo, "w500"));
        all.extend(list(found.stills, Kind::Still, "w300"));
        all
    }

    fn fanart(&self, found: &Value) -> Vec<Image> {
        const LISTS: [(&str, Kind); 21] = [
            ("tvposter", Kind::Poster),
            ("seasonposter", Kind::Poster),
            ("movieposter", Kind::Poster),
            ("showbackground", Kind::Backdrop),
            ("moviebackground", Kind::Backdrop),
            ("hdtvlogo", Kind::Logo),
            ("clearlogo", Kind::Logo),
            ("hdmovielogo", Kind::Logo),
            ("movielogo", Kind::Logo),
            ("hdclearlogo", Kind::Logo),
            ("tvthumb", Kind::Thumb),
            ("seasonthumb", Kind::Thumb),
            ("moviethumb", Kind::Thumb),
            ("tvbanner", Kind::Banner),
            ("seasonbanner", Kind::Banner),
            ("moviebanner", Kind::Banner),
            ("hdclearart", Kind::ClearArt),
            ("clearart", Kind::ClearArt),
            ("hdmovieclearart", Kind::ClearArt),
            ("movieart", Kind::ClearArt),
            ("moviedisc", Kind::Disc),
        ];
        // Numbers come as text or as numbers.
        let number = |value: &Value| value.as_i64().or_else(|| value.as_str()?.parse().ok());
        let mut all = Vec::new();
        for (list, kind) in LISTS {
            for image in found[list].as_array().into_iter().flatten() {
                let Some(url) = image["url"].as_str().and_then(|url| Url::parse(url).ok()).filter(|url| self.is_fanart(url)) else {
                    continue;
                };
                let Some(id) = number(&image["id"]).map(|id| id.to_string()).filter(|_| usable(url.path())) else { continue };
                // "all" is every season's: the show's.
                let season = number(&image["season"]);
                if list.starts_with("season") && season.is_none() {
                    continue;
                }
                let mut preview = url.clone();
                preview.set_path(&url.path().replacen("/fanart/", "/preview/", 1));
                all.push(Image {
                    id,
                    kind,
                    url,
                    preview,
                    language: language(image["lang"].as_str().map(str::to_string)),
                    width: number(&image["width"]).filter(|width| *width > 0),
                    height: number(&image["height"]).filter(|height| *height > 0),
                    creator: None,
                    season,
                    episode: None,
                    set: None,
                });
            }
        }
        all
    }

    fn is_fanart(&self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default();
        host == "fanart.tv" || host.ends_with(".fanart.tv") || url.origin() == self.sites.fanart.origin()
    }

    /// None for a file Shoko and Jellyfin don't take.
    fn mediux_image(&self, asset: MediuxAsset, kind: Kind) -> Option<Image> {
        let id = asset.id;
        if id.len() != 36 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return None;
        }
        // Shoko and Jellyfin take no AVIF. MediUX has a JPEG of each but logos.
        let path = match asset.extension.as_str() {
            "avif" if kind != Kind::Logo => format!("assets/jpg/{id}.jpg"),
            extension if usable(&format!(".{extension}")) => format!("assets/original/{id}.{extension}"),
            _ => return None,
        };
        Some(Image {
            url: self.sites.mediux_images.join(&path).ok()?,
            preview: self.sites.mediux_images.join(&format!("assets/w300/{id}.avif")).ok()?,
            id,
            kind,
            language: language(asset.language),
            width: asset.width,
            height: asset.height,
            creator: asset.creator.map(|creator| creator.username),
            season: None,
            episode: None,
            set: asset.set.and_then(|set| Some((SetKind::parse(&set.kind)?, set.id))),
        })
    }

    fn mediux_set(&self, kind: SetKind, mut set: MediuxSet) -> Set {
        let mut pictures = Vec::new();
        let mut add = |of: Of, kind: Kind, asset: Option<MediuxAsset>| {
            pictures.extend(asset.and_then(|asset| self.mediux_image(asset, kind)).map(|image| (of, image)));
        };
        let mut slots = |of: Of, title: &mut MediuxTitle| {
            add(of, Kind::Poster, title.poster.take());
            add(of, Kind::Backdrop, title.backdrop.take());
            add(of, Kind::Logo, title.logo.take());
            add(of, Kind::Thumb, title.thumb.take());
        };
        if let Some(show) = &mut set.show {
            let id = show.id;
            slots(Of::Show(id), show);
            for season in &mut show.seasons {
                let number = season.season_number;
                let mut own = MediuxTitle { poster: season.poster.take(), backdrop: season.backdrop.take(), ..Default::default() };
                slots(Of::Season { show: id, number }, &mut own);
                for episode in &mut season.episodes {
                    let mut card = MediuxTitle { thumb: episode.titlecard.take(), ..Default::default() };
                    slots(Of::Episode { show: id, season: number, number: episode.episode_number }, &mut card);
                }
            }
        }
        if let Some(movie) = &mut set.movie {
            slots(Of::Movie(movie.id), movie);
        }
        if let Some(collection) = &mut set.collection {
            slots(Of::Collection(collection.id), collection);
            for movie in &mut collection.movies {
                slots(Of::Movie(movie.id), movie);
            }
        }
        let description = set.description.take().filter(|text| !text.is_empty());
        let boxset = set.group.take().filter(|group| SetKind::parse(&group.kind) == Some(SetKind::Boxset)).map(|group| group.id);
        let inner = std::mem::take(&mut set.sets);
        let sets = inner.len().max(1);
        for set in inner {
            pictures.extend(self.mediux_set(kind, set).pictures);
        }
        let info = set.info();
        for (of, image) in &mut pictures {
            if matches!(of, Of::Episode { .. }) {
                image.kind = Kind::Still;
            }
            image.creator = Some(info.creator.clone());
            image.set = Some((kind, info.id));
        }
        Set { info, description, boxset, sets, pictures }
    }

    fn mediux(&self, found: MediuxData<MediuxAssets>) -> Vec<Image> {
        let list = |list: Vec<MediuxAsset>, kind: Kind| -> Vec<Image> {
            list.into_iter().filter_map(|asset| self.mediux_image(asset, kind)).collect()
        };
        let mut all = list(found.data.posters, Kind::Poster);
        all.extend(list(found.data.backdrops, Kind::Backdrop));
        all.extend(list(found.data.logos, Kind::Logo));
        all.extend(list(found.data.thumbs, Kind::Thumb));
        for episode in found.data.episodes {
            let cards = list(episode.titlecards, Kind::Still);
            all.extend(cards.into_iter().map(|card| Image { episode: Some(episode.episode_number), ..card }));
        }
        all
    }
}

/// Where a site keeps a title's images, if it has that sort of title.
fn route(source: Source, title: &Title) -> Option<String> {
    Some(match (source, title) {
        (Source::Tmdb, Title::Show { tmdb, .. }) => format!("tv/{tmdb}/images"),
        (Source::Tmdb, Title::Season { show, number, .. }) => format!("tv/{show}/season/{number}/images"),
        (Source::Tmdb, Title::Episode { show, season, number }) => format!("tv/{show}/season/{season}/episode/{number}/images"),
        (Source::Tmdb, Title::Movie(id)) => format!("movie/{id}/images"),
        (Source::Tmdb, Title::Collection(id)) => format!("collection/{id}/images"),
        (Source::Fanart, Title::Show { tvdb, .. }) => format!("tv/{}", (*tvdb)?),
        (Source::Fanart, Title::Movie(id)) => format!("movies/{id}"),
        (Source::Fanart, Title::Season { .. } | Title::Episode { .. } | Title::Collection(_)) | (Source::Mediux, Title::Episode { .. }) => {
            return None;
        }
        (Source::Tvdb, Title::Show { tvdb, .. }) => format!("series/{}/artworks", (*tvdb)?),
        (Source::Tvdb, _) => return None,
        (Source::Mediux, Title::Show { tmdb, .. }) => format!("shows/{tmdb}/assets"),
        (Source::Mediux, Title::Season { id, .. }) => format!("seasons/{id}/assets"),
        (Source::Mediux, Title::Movie(id)) => format!("movies/{id}/assets"),
        (Source::Mediux, Title::Collection(id)) => format!("collections/{id}/assets"),
    })
}

/// Two letters for a language, as the other sites give it, for those anime artwork comes in.
fn two_letters(code: &str) -> String {
    match code {
        "eng" => "en",
        "jpn" => "ja",
        code => code,
    }
    .to_string()
}

fn checked(source: Source, response: Response) -> Result<Response, SourceError> {
    match response.status() {
        status if status.is_success() => Ok(response),
        status => Err(SourceError::Status { site: source.name(), status: status.as_u16() }),
    }
}

async fn decode<T: DeserializeOwned>(source: Source, response: Response) -> Result<T, SourceError> {
    let site = source.name();
    let bytes = response.bytes().await.map_err(|error| SourceError::Transport { site, error: error.without_url() })?;
    serde_json::from_slice(&bytes).map_err(|error| SourceError::Decode { site, error })
}

/// Whether Shoko and Jellyfin both take the file, by its ending.
fn usable(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp"].iter().any(|ending| name.ends_with(ending))
}

/// The sites' ways of saying a picture has no words: `null`, empty, `00` (fanart.tv), `xx` (TMDB and MediUX).
fn language(code: Option<String>) -> Option<String> {
    code.filter(|code| !matches!(code.as_str(), "" | "00" | "xx"))
}

#[derive(Deserialize)]
struct TmdbImages {
    #[serde(default)]
    posters: Vec<TmdbImage>,
    #[serde(default)]
    backdrops: Vec<TmdbImage>,
    #[serde(default)]
    logos: Vec<TmdbImage>,
    #[serde(default)]
    stills: Vec<TmdbImage>,
}

#[derive(Deserialize)]
struct TmdbImage {
    file_path: String,
    #[serde(default)]
    iso_639_1: Option<String>,
    #[serde(default)]
    width: Option<i64>,
    #[serde(default)]
    height: Option<i64>,
}

#[derive(Deserialize)]
struct MediuxData<T> {
    data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediuxSet {
    id: i64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    /// A boxset names its maker once, not in each of its sets.
    #[serde(default)]
    creator: MediuxCreator,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    download_count: i64,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    show: Option<MediuxTitle>,
    #[serde(default)]
    movie: Option<MediuxTitle>,
    #[serde(default)]
    collection: Option<MediuxTitle>,
    #[serde(default)]
    group: Option<MediuxSetName>,
    #[serde(default)]
    sets: Vec<MediuxSet>,
}

impl MediuxSet {
    fn info(self) -> SetInfo {
        SetInfo {
            id: self.id,
            title: self.title,
            creator: self.creator.username,
            language: language(self.language),
            downloads: self.download_count,
            updated: self.updated_at,
        }
    }
}

/// A show, a film or a collection in a set, with the pictures the set has for it.
#[derive(Default, Deserialize)]
struct MediuxTitle {
    id: i64,
    #[serde(default)]
    poster: Option<MediuxAsset>,
    #[serde(default)]
    backdrop: Option<MediuxAsset>,
    #[serde(default)]
    logo: Option<MediuxAsset>,
    #[serde(default)]
    thumb: Option<MediuxAsset>,
    #[serde(default)]
    seasons: Vec<MediuxSeason>,
    #[serde(default)]
    movies: Vec<MediuxTitle>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediuxSeason {
    season_number: i64,
    #[serde(default)]
    poster: Option<MediuxAsset>,
    #[serde(default)]
    backdrop: Option<MediuxAsset>,
    #[serde(default)]
    episodes: Vec<MediuxCard>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediuxCard {
    episode_number: i64,
    #[serde(default)]
    titlecard: Option<MediuxAsset>,
}

#[derive(Deserialize)]
struct MediuxSetName {
    kind: String,
    id: i64,
}

#[derive(Deserialize)]
struct MediuxAssets {
    #[serde(default)]
    posters: Vec<MediuxAsset>,
    #[serde(default)]
    backdrops: Vec<MediuxAsset>,
    #[serde(default)]
    logos: Vec<MediuxAsset>,
    #[serde(default)]
    thumbs: Vec<MediuxAsset>,
    /// A season's episodes that have title cards.
    #[serde(default)]
    episodes: Vec<MediuxEpisode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediuxEpisode {
    episode_number: i64,
    #[serde(default)]
    titlecards: Vec<MediuxAsset>,
}

#[derive(Deserialize)]
struct MediuxAsset {
    id: String,
    extension: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    width: Option<i64>,
    #[serde(default)]
    height: Option<i64>,
    #[serde(default)]
    creator: Option<MediuxCreator>,
    #[serde(default)]
    set: Option<MediuxSetName>,
}

#[derive(Default, Deserialize)]
struct MediuxCreator {
    username: String,
}

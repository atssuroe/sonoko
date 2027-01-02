//! Franchises as Sonarr series: a franchise is a `series`, its entries are its `seasons` (in display order, so a
//! season number is an entry's position), and AniDB episodes are `episode`s. Fields Sonarr lacks are added beside
//! Sonarr's own (`aid`, `kind`, `relationBadge`, `airRange`, `mainLineSeason`, ...).

use std::collections::{BTreeSet, HashMap};

use axum::Json;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use sonoko_franchise::OverrideAction;
use sonoko_library::{AddOptions, Added, LibraryError};
use sonoko_store::{AnimeFactsRow, AnimeMedia, EntryRow, EntryStats, FranchiseEdit, FranchiseRow, LinkRow};

use crate::{ApiError, AppState};

const MONITOR_MODES: [&str; 3] = ["all", "main_only", "none"];

impl From<LibraryError> for ApiError {
    fn from(error: LibraryError) -> Self {
        match error {
            LibraryError::Invalid(message) => ApiError::bad_request(message),
            other => ApiError::internal(other.to_string()),
        }
    }
}

// ── Resources ───────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Statistics {
    pub season_count: i64,
    pub episode_file_count: i64,
    /// Regular episodes that aired.
    pub episode_count: i64,
    pub total_episode_count: i64,
    pub monitored_episode_count: i64,
    pub size_on_disk: i64,
    pub percent_of_episodes: f64,
    pub monitored_missing: i64,
    pub previous_airing: Option<String>,
    pub next_airing: Option<String>,
    pub release_groups: Vec<String>,
    pub release_types: Vec<String>,
    pub episode_file_qualities: Vec<Value>,
}

impl Statistics {
    fn add(&mut self, entry: &EntryStats) {
        self.episode_file_count += entry.have;
        self.episode_count += entry.aired;
        self.total_episode_count += entry.total;
        self.monitored_episode_count += entry.monitored;
        self.size_on_disk += entry.size_on_disk;
        self.monitored_missing += entry.monitored_missing;
        self.previous_airing = self.previous_airing.take().max(entry.previous_airing.clone());
        self.next_airing = match (self.next_airing.take(), entry.next_airing.clone()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        self.percent_of_episodes = percent(self.episode_file_count, self.episode_count);
    }
}

fn percent(have: i64, of: i64) -> f64 {
    if of == 0 { 0.0 } else { (have as f64 * 1000.0 / of as f64).round() / 10.0 }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AirRange {
    pub start: Option<String>,
    pub end: Option<String>,
    /// The start date lacks its day.
    pub approx: bool,
}

/// Sonarr's image entry: `url` is served by Sonoko (with the URL base), `remoteUrl` likewise (Shoko's own URL would
/// need its key).
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ImageResource {
    pub cover_type: &'static str,
    pub url: String,
    pub remote_url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonResource {
    /// The entry's position, 1..N oldest first.
    pub season_number: i64,
    pub monitored: bool,
    pub aid: i64,
    pub title: String,
    /// tv | web | ova | tv_special | movie | music_video | other
    pub kind: String,
    pub relation_badge: Option<String>,
    /// The entry's place on the main line (the "season" in a season-tagged release), if it is on it.
    pub main_line_season: Option<i64>,
    pub hidden: bool,
    pub merged_into_aid: Option<i64>,
    pub air_range: AirRange,
    /// Regular episodes, as AniDB counts them (None while unknown).
    pub anidb_episode_count: Option<i64>,
    pub shoko_series_id: Option<i64>,
    pub images: Vec<ImageResource>,
    pub statistics: Statistics,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkResource {
    pub aid: i64,
    pub related_aid: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub related_title: Option<String>,
    pub related_series_id: Option<i64>,
}

impl From<LinkRow> for LinkResource {
    fn from(link: LinkRow) -> Self {
        Self {
            aid: link.aid,
            related_aid: link.related_aid,
            kind: link.kind,
            related_title: link.related_title,
            related_series_id: link.related_franchise_id,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageResource {
    pub id: i64,
    pub name: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesResource {
    pub id: i64,
    pub title: String,
    pub sort_title: String,
    pub clean_title: String,
    /// `{slug}-{id}`: unique, and the franchise page's address.
    pub title_slug: String,
    /// continuing | ended | upcoming
    pub status: &'static str,
    pub ended: bool,
    pub overview: String,
    pub year: i64,
    pub first_aired: Option<String>,
    pub last_aired: Option<String>,
    pub previous_airing: Option<String>,
    pub next_airing: Option<String>,
    pub monitored: bool,
    /// Sonarr's two-way switch: `all` unless new entries are left unmonitored.
    pub monitor_new_items: &'static str,
    /// all | main_only | none
    pub monitor_new_entries: String,
    pub quality_profile_id: i64,
    /// Sonoko: the franchise's audio-language rule (english, japanese or any); `None` follows the library's default.
    pub audio_language: Option<String>,
    pub series_type: &'static str,
    pub season_folder: bool,
    pub use_scene_numbering: bool,
    /// Shoko owns the files; there is no series folder.
    pub path: String,
    pub root_folder_path: String,
    pub network: String,
    pub runtime: i64,
    pub certification: String,
    pub genres: Vec<String>,
    pub tags: Vec<i64>,
    pub images: Vec<ImageResource>,
    pub ratings: Value,
    pub alternate_titles: Vec<Value>,
    pub original_language: LanguageResource,
    pub tvdb_id: i64,
    pub tv_rage_id: i64,
    pub tv_maze_id: i64,
    pub tmdb_id: i64,
    pub added: String,
    pub anchor_aid: i64,
    pub title_override: Option<String>,
    pub sort_direction: Option<String>,
    pub needs_review: bool,
    /// The franchise's first entry in Shoko's web UI, when Shoko is configured.
    pub shoko_url: Option<String>,
    pub seasons: Vec<SeasonResource>,
    pub statistics: Statistics,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<LinkResource>>,
    /// Related anime the franchise will take in once Shoko has them (the franchise page only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<Vec<sonoko_library::Waiting>>,
}

pub(crate) fn year_of(date: Option<&str>) -> Option<i64> {
    date.and_then(|date| date.get(..4)).and_then(|year| year.parse().ok())
}

/// Lower-case ASCII words joined by dashes.
/// AniDB's description without its link codes: `http://anidb.net/ch2116 [Son Gokuu]` is `Son Gokuu`.
fn plain(description: &str) -> String {
    static LINK: std::sync::LazyLock<fancy_regex::Regex> =
        std::sync::LazyLock::new(|| fancy_regex::Regex::new(r"https?://anidb\.net/\S+ \[([^\]]+)\]").expect("a valid pattern"));
    LINK.replace_all(description, "$1").into_owned()
}

fn slug(title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').chars().take(80).collect()
}

/// The resource's `titleSlug` (`{slug}-{id}`, or the ID alone for titles with no ASCII letters).
pub fn title_slug(title: &str, id: i64) -> String {
    let slug = slug(title);
    if slug.is_empty() { id.to_string() } else { format!("{slug}-{id}") }
}

/// Everything the series resources are made from, read once per request.
pub struct Catalog {
    facts: HashMap<i64, AnimeFactsRow>,
    media: HashMap<i64, AnimeMedia>,
    stats: HashMap<(i64, i64), EntryStats>,
    tags: HashMap<i64, Vec<i64>>,
    base: String,
    shoko_web: Option<String>,
}

impl Catalog {
    pub async fn load(state: &AppState) -> Result<Self, ApiError> {
        Ok(Self {
            facts: state.store.anime_facts().await?,
            media: state.store.anime_media().await?,
            stats: state.store.entry_stats(&sonoko_library::today()).await?,
            tags: state.store.franchise_tags().await?,
            base: state.info.url_base.trim_end_matches('/').to_string(),
            shoko_web: state.shoko.client().map(|shoko| shoko.base_url().as_str().trim_end_matches('/').to_string()),
        })
    }

    fn poster(&self, aid: i64) -> Vec<ImageResource> {
        if self.media.get(&aid).and_then(|media| media.poster_url.as_ref()).is_none() {
            return Vec::new();
        }
        let url = format!("{}/MediaCover/anime/{aid}/poster.jpg", self.base);
        vec![ImageResource { cover_type: "poster", remote_url: url.clone(), url }]
    }

    fn season(&self, entry: &EntryRow) -> SeasonResource {
        let anime = self.facts.get(&entry.aid);
        let mut statistics = Statistics { season_count: 1, ..Statistics::default() };
        if let Some(stats) = self.stats.get(&(entry.franchise_id, entry.aid)) {
            statistics.add(stats);
        }
        SeasonResource {
            season_number: entry.sort_order,
            monitored: entry.monitored,
            aid: entry.aid,
            title: anime.map(|anime| anime.title.clone()).unwrap_or_else(|| format!("AniDB {}", entry.aid)),
            kind: entry.kind.clone(),
            relation_badge: entry.relation_badge.clone(),
            main_line_season: entry.season_number,
            hidden: entry.visibility == "hidden",
            merged_into_aid: entry.merged_into_aid,
            air_range: AirRange {
                start: anime.and_then(|anime| anime.start_date.clone()),
                end: anime.and_then(|anime| anime.end_date.clone()),
                approx: entry.approx_date,
            },
            anidb_episode_count: anime.and_then(|anime| anime.eps_regular),
            shoko_series_id: anime.and_then(|anime| anime.shoko_series_id),
            images: self.poster(entry.aid),
            statistics,
        }
    }

    pub fn series(&self, franchise: FranchiseRow, entries: &[&EntryRow]) -> SeriesResource {
        let seasons: Vec<SeasonResource> = entries.iter().map(|entry| self.season(entry)).collect();
        let shown: Vec<&SeasonResource> = seasons.iter().filter(|season| !season.hidden).collect();
        let mut statistics = Statistics { season_count: shown.len() as i64, ..Statistics::default() };
        for entry in entries.iter().filter(|entry| entry.visibility == "shown") {
            if let Some(stats) = self.stats.get(&(entry.franchise_id, entry.aid)) {
                statistics.add(stats);
            }
        }
        // The poster and overview come from the main line's first entry, else the first entry, else the anchor.
        let lead = shown
            .iter()
            .find(|season| season.main_line_season.is_some() && !season.images.is_empty())
            .or_else(|| shown.iter().find(|season| !season.images.is_empty()))
            .map(|season| season.aid)
            .unwrap_or(franchise.anchor_aid);
        let first_aired = shown.iter().filter_map(|season| season.air_range.start.clone()).min();
        let last_aired = shown.iter().filter_map(|season| season.air_range.end.clone().or(season.statistics.previous_airing.clone())).max();
        let open = shown.iter().any(|season| season.air_range.end.is_none());
        let upcoming = !shown.is_empty() && statistics.episode_count == 0 && statistics.total_episode_count > 0;
        let continuing = open || statistics.total_episode_count > statistics.episode_count;
        let status = if upcoming {
            "upcoming"
        } else if continuing {
            "continuing"
        } else {
            "ended"
        };
        let shoko_url = self.shoko_web.as_ref().and_then(|web| {
            let series = shown.iter().find_map(|season| season.shoko_series_id)?;
            Some(format!("{web}/webui/collection/series/{series}"))
        });
        let sort_title = franchise.sort_title.clone().unwrap_or_else(|| franchise.title.to_lowercase());
        SeriesResource {
            id: franchise.id,
            title_slug: title_slug(&franchise.title, franchise.id),
            clean_title: slug(&franchise.title).replace('-', ""),
            title: franchise.title,
            sort_title,
            status,
            ended: status == "ended",
            overview: self.media.get(&lead).and_then(|media| media.description.as_deref()).map(plain).unwrap_or_default(),
            year: year_of(first_aired.as_deref()).unwrap_or(0),
            first_aired,
            last_aired,
            previous_airing: statistics.previous_airing.clone(),
            next_airing: statistics.next_airing.clone(),
            monitored: franchise.monitored,
            monitor_new_items: if franchise.monitor_new_entries == "none" { "none" } else { "all" },
            monitor_new_entries: franchise.monitor_new_entries,
            quality_profile_id: franchise.quality_profile_id,
            audio_language: franchise.audio_language.clone(),
            series_type: "anime",
            season_folder: true,
            use_scene_numbering: false,
            path: String::new(),
            root_folder_path: String::new(),
            network: String::new(),
            runtime: 0,
            certification: String::new(),
            genres: Vec::new(),
            tags: self.tags.get(&franchise.id).cloned().unwrap_or_default(),
            images: self.poster(lead),
            ratings: json!({ "votes": 0, "value": 0 }),
            alternate_titles: Vec::new(),
            original_language: LanguageResource { id: 8, name: "Japanese" },
            tvdb_id: 0,
            tv_rage_id: 0,
            tv_maze_id: 0,
            tmdb_id: 0,
            added: franchise.added_at,
            anchor_aid: franchise.anchor_aid,
            title_override: franchise.title_override,
            sort_direction: franchise.sort_direction,
            needs_review: franchise.needs_review,
            shoko_url,
            seasons,
            statistics,
            links: None,
            waiting_for: None,
        }
    }
}

/// One franchise as a series, with its cross-links.
pub async fn series_detail(state: &AppState, id: i64) -> Result<Option<SeriesResource>, ApiError> {
    let Some(franchise) = state.store.franchise(id).await? else { return Ok(None) };
    let catalog = Catalog::load(state).await?;
    let entries = state.store.entries(id).await?;
    let refs: Vec<&EntryRow> = entries.iter().collect();
    let mut resource = catalog.series(franchise, &refs);
    resource.links = Some(state.store.links(id).await?.into_iter().map(LinkResource::from).collect());
    resource.waiting_for = Some(state.library.waiting(id).await?);
    Ok(Some(resource))
}

// ── Series ──────────────────────────────────────────────────────────────────

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<SeriesResource>>, ApiError> {
    let catalog = Catalog::load(&state).await?;
    let all = state.store.all_entries().await?;
    let mut by_franchise: HashMap<i64, Vec<&EntryRow>> = HashMap::new();
    for entry in &all {
        by_franchise.entry(entry.franchise_id).or_default().push(entry);
    }
    let resources = state
        .store
        .franchises()
        .await?
        .into_iter()
        .map(|franchise| {
            let entries = by_franchise.remove(&franchise.id).unwrap_or_default();
            catalog.series(franchise, &entries)
        })
        .collect();
    Ok(Json(resources))
}

pub async fn get_one(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<SeriesResource>, ApiError> {
    series_detail(&state, id).await?.map(Json).ok_or_else(ApiError::not_found)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddSeries {
    #[serde(alias = "anidbId")]
    pub aid: i64,
    #[serde(default = "yes")]
    pub monitored: bool,
    #[serde(default)]
    pub monitor_new_entries: Option<String>,
    #[serde(default)]
    pub quality_profile_id: Option<i64>,
}

fn yes() -> bool {
    true
}

pub async fn add(State(state): State<AppState>, Json(body): Json<AddSeries>) -> Result<Response, ApiError> {
    let mode = body.monitor_new_entries.unwrap_or_else(|| "all".into());
    if !MONITOR_MODES.contains(&mode.as_str()) {
        return Err(ApiError::bad_request(format!("monitorNewEntries must be one of {MONITOR_MODES:?}")));
    }
    if let Some(profile) = body.quality_profile_id {
        check_profile(&state, profile).await?;
    }
    let options = AddOptions { monitored: body.monitored, monitor_new_entries: mode };
    match state.library.add(body.aid, options).await? {
        Added::Created(outcome) => {
            if let Some(profile) = body.quality_profile_id {
                let edit = FranchiseEdit { quality_profile_id: Some(profile), ..FranchiseEdit::default() };
                state.library.edit(outcome.franchise_id, edit).await?;
            }
            if let Some(fetcher) = state.shoko.fetcher() {
                fetcher.fetch(outcome.missing.iter().copied().collect()).await;
            }
            let resource = series_detail(&state, outcome.franchise_id).await?.ok_or_else(ApiError::not_found)?;
            Ok((StatusCode::CREATED, Json(resource)).into_response())
        }
        Added::Exists(id) => {
            Err(ApiError::new(StatusCode::CONFLICT, format!("anime {} is already in series {id}", body.aid)).with("seriesId", json!(id)))
        }
        Added::NotCached => match state.shoko.fetcher() {
            Some(fetcher) => {
                let asked = fetcher.fetch(BTreeSet::from([body.aid])).await > 0;
                let message = if asked {
                    format!("Shoko is fetching anime {} from AniDB; add it again once it arrives", body.aid)
                } else {
                    format!("Shoko does not have anime {} yet and was asked for it recently, or AniDB is paused", body.aid)
                };
                Ok((StatusCode::ACCEPTED, Json(json!({ "message": message, "aid": body.aid, "requested": asked }))).into_response())
            }
            None => Err(ApiError::new(StatusCode::NOT_FOUND, format!("Shoko does not have anime {}", body.aid))),
        },
    }
}

/// `null` and a value both count as given; a missing field does not.
fn some_option<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonEdit {
    pub aid: Option<i64>,
    pub season_number: Option<i64>,
    pub monitored: bool,
}

/// What `PUT /series/{id}` changes. Sonarr's UI sends the whole resource; fields it cannot change are ignored.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditSeries {
    /// Sonarr's UI puts to `/series` with the id in the body.
    pub id: Option<i64>,
    pub monitored: Option<bool>,
    pub monitor_new_entries: Option<String>,
    #[serde(default, deserialize_with = "some_option")]
    pub title_override: Option<Option<String>>,
    #[serde(default, deserialize_with = "some_option")]
    pub sort_direction: Option<Option<String>>,
    pub seasons: Option<Vec<SeasonEdit>>,
    pub tags: Option<Vec<i64>>,
    /// Sonarr's switch, used when `monitorNewEntries` is not given: `none`, or `all` (which keeps `main_only`).
    pub monitor_new_items: Option<String>,
    pub quality_profile_id: Option<i64>,
    /// `null` returns to the library's default.
    #[serde(default, deserialize_with = "some_option")]
    pub audio_language: Option<Option<String>>,
}

/// Refuses a quality profile that does not exist.
async fn check_profile(state: &AppState, id: i64) -> Result<(), ApiError> {
    if state.store.json_row(sonoko_store::JsonTable::QualityProfile, id).await?.is_none() {
        return Err(ApiError::bad_request(format!("there is no quality profile {id}")));
    }
    Ok(())
}

pub async fn edit(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<EditSeries>,
) -> Result<Json<SeriesResource>, ApiError> {
    if let Some(mode) = &body.monitor_new_entries
        && !MONITOR_MODES.contains(&mode.as_str())
    {
        return Err(ApiError::bad_request(format!("monitorNewEntries must be one of {MONITOR_MODES:?}")));
    }
    if let Some(Some(direction)) = &body.sort_direction
        && direction != "asc"
        && direction != "desc"
    {
        return Err(ApiError::bad_request("sortDirection must be asc or desc"));
    }
    if let Some(profile) = body.quality_profile_id {
        check_profile(&state, profile).await?;
    }
    if let Some(Some(language)) = &body.audio_language
        && !["english", "japanese", "any"].contains(&language.as_str())
    {
        return Err(ApiError::bad_request("audioLanguage must be english, japanese, any or null"));
    }
    let title_override = body.title_override.map(|title| title.map(|title| title.trim().to_string()).filter(|title| !title.is_empty()));
    let Some(current) = state.store.franchise(id).await? else { return Err(ApiError::not_found()) };
    let monitor_new_entries = body.monitor_new_entries.or_else(|| match body.monitor_new_items.as_deref() {
        Some("none") => Some("none".to_string()),
        Some("all") if current.monitor_new_entries == "none" => Some("all".to_string()),
        _ => None,
    });
    let edit = FranchiseEdit {
        monitored: body.monitored,
        monitor_new_entries,
        title_override,
        sort_direction: body.sort_direction,
        quality_profile_id: body.quality_profile_id,
        audio_language: body.audio_language,
    };
    if !state.library.edit(id, edit).await? {
        return Err(ApiError::not_found());
    }
    if let Some(seasons) = body.seasons {
        let entries = state.store.entries(id).await?;
        let mut tx = state.store.begin().await?;
        for season in seasons {
            let aid = season.aid.or_else(|| {
                season.season_number.and_then(|number| entries.iter().find(|entry| entry.sort_order == number).map(|entry| entry.aid))
            });
            let Some(aid) = aid else { continue };
            let Some(entry) = entries.iter().find(|entry| entry.aid == aid) else { continue };
            if entry.monitored != season.monitored {
                sonoko_store::set_entry_monitored(&mut tx, id, aid, season.monitored).await?;
            }
        }
        tx.commit().await?;
    }
    if let Some(tags) = &body.tags {
        state.store.set_franchise_tags(id, tags).await?;
    }
    let resource = series_detail(&state, id).await?.ok_or_else(ApiError::not_found)?;
    // Season monitoring and tags change outside the library; tell the other browsers.
    state.hub.send("series", "updated", json!(&resource));
    Ok(Json(resource))
}

/// `PUT /series`, as Sonarr's UI saves: the id is in the body.
pub async fn edit_body(State(state): State<AppState>, Json(body): Json<EditSeries>) -> Result<Json<SeriesResource>, ApiError> {
    let Some(id) = body.id else { return Err(ApiError::bad_request("id is required")) };
    edit(State(state), Path(id), Json(body)).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonToggle {
    pub season_number: i64,
    pub monitored: bool,
}

/// `PUT /series/{id}/season`: monitor or unmonitor one entry.
pub async fn edit_season(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<SeasonToggle>,
) -> Result<Json<SeriesResource>, ApiError> {
    let seasons = vec![SeasonEdit { aid: None, season_number: Some(body.season_number), monitored: body.monitored }];
    edit(State(state), Path(id), Json(EditSeries { seasons: Some(seasons), ..EditSeries::default() })).await
}

/// The series editor's bulk change: monitoring, new-entry monitoring and tags.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesEditor {
    pub series_ids: Vec<i64>,
    pub monitored: Option<bool>,
    pub monitor_new_items: Option<String>,
    pub tags: Option<Vec<i64>>,
    /// add | remove | replace
    pub apply_tags: Option<String>,
    pub quality_profile_id: Option<i64>,
}

pub async fn edit_many(State(state): State<AppState>, Json(body): Json<SeriesEditor>) -> Result<Json<Vec<SeriesResource>>, ApiError> {
    let current_tags = state.store.franchise_tags().await?;
    let mut changed = Vec::new();
    for id in body.series_ids {
        let tags = body.tags.as_ref().map(|tags| {
            let mut now: BTreeSet<i64> = current_tags.get(&id).into_iter().flatten().copied().collect();
            match body.apply_tags.as_deref() {
                Some("remove") => tags.iter().for_each(|tag| {
                    now.remove(tag);
                }),
                Some("replace") => now = tags.iter().copied().collect(),
                _ => now.extend(tags.iter().copied()),
            }
            now.into_iter().collect()
        });
        let edit_body = EditSeries {
            monitored: body.monitored,
            monitor_new_items: body.monitor_new_items.clone(),
            tags,
            quality_profile_id: body.quality_profile_id,
            ..EditSeries::default()
        };
        match edit(State(state.clone()), Path(id), Json(edit_body)).await {
            Ok(Json(resource)) => changed.push(resource),
            Err(error) if error.status == StatusCode::NOT_FOUND => {}
            Err(error) => return Err(error),
        }
    }
    Ok(Json(changed))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesIds {
    pub series_ids: Vec<i64>,
}

pub async fn delete_many(State(state): State<AppState>, Json(body): Json<SeriesIds>) -> Result<Json<Value>, ApiError> {
    for id in body.series_ids {
        state.library.delete(id).await?;
    }
    Ok(Json(json!({})))
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.library.delete(id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

pub async fn recompute(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<SeriesResource>, ApiError> {
    let Some(outcome) = state.library.recompute(id).await? else { return Err(ApiError::not_found()) };
    if let Some(fetcher) = state.shoko.fetcher() {
        fetcher.fetch(outcome.missing.iter().copied().collect()).await;
    }
    // A recompute can merge this franchise into an older one.
    series_detail(&state, outcome.franchise_id).await?.map(Json).ok_or_else(ApiError::not_found)
}

// ── Lookup and preview ──────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct LookupQuery {
    #[serde(default)]
    pub term: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupResult {
    pub aid: i64,
    pub title: String,
    pub kind: Option<String>,
    pub year: Option<i64>,
    pub start_date: Option<String>,
    pub episode_count: Option<i64>,
    /// Sonoko's mirror holds it (so it can be added now).
    pub cached: bool,
    /// It is in Shoko's collection.
    pub collected: bool,
    /// The series already holding it.
    pub series_id: Option<i64>,
    /// That series' address.
    pub series_title_slug: Option<String>,
    pub overview: Option<String>,
    /// A poster, for cached anime that have one.
    pub images: Vec<ImageResource>,
}

pub async fn lookup(State(state): State<AppState>, Query(query): Query<LookupQuery>) -> Result<Json<Vec<LookupResult>>, ApiError> {
    let term = query.term.trim();
    if term.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let term = term.strip_prefix("anidb:").or_else(|| term.strip_prefix("aid:")).unwrap_or(term).trim();
    let mut found: Vec<AnimeFactsRow> = Vec::new();
    if let Ok(aid) = term.parse::<i64>()
        && let Some(anime) = state.store.anime_facts().await?.remove(&aid)
    {
        found.push(anime);
    }
    found.extend(state.store.search_anime(term, 25).await?);
    let catalog = Catalog::load(&state).await?;
    let mut results: Vec<LookupResult> = Vec::new();
    for anime in found {
        if results.iter().any(|result| result.aid == anime.aid) {
            continue;
        }
        let series_id = state.store.franchise_of(anime.aid).await?;
        let series_title_slug = match series_id {
            Some(id) => state.store.franchise(id).await?.map(|franchise| title_slug(&franchise.title, id)),
            None => None,
        };
        results.push(LookupResult {
            series_title_slug,
            overview: catalog.media.get(&anime.aid).and_then(|media| media.description.as_deref()).map(plain),
            images: catalog.poster(anime.aid),
            aid: anime.aid,
            year: year_of(anime.start_date.as_deref()),
            title: anime.title,
            kind: Some(anime.kind),
            start_date: anime.start_date,
            episode_count: anime.eps_regular,
            cached: true,
            collected: anime.shoko_series_id.is_some(),
            series_id,
        });
    }
    // AniDB's title dump through Shoko finds anime Shoko has not cached yet.
    if let Some(shoko) = state.shoko.client() {
        match shoko.search_anidb(term, 25).await {
            Ok(hits) => {
                for hit in hits {
                    if results.iter().any(|result| result.aid == hit.id) {
                        continue;
                    }
                    results.push(LookupResult {
                        aid: hit.id,
                        year: year_of(hit.air_date.as_deref()),
                        title: hit.title,
                        // Title-dump hits for anime Shoko has not cached say `Unknown`.
                        kind: hit.kind.filter(|kind| kind != "Unknown").map(|kind| sonoko_mirror::anime_kind(&kind).to_string()),
                        start_date: hit.air_date,
                        episode_count: hit.episode_count,
                        cached: false,
                        collected: hit.shoko_id.is_some(),
                        series_id: None,
                        series_title_slug: None,
                        overview: None,
                        images: Vec::new(),
                    });
                }
            }
            Err(error) => tracing::warn!(%error, "Shoko's AniDB search failed"),
        }
    }
    Ok(Json(results))
}

#[derive(Debug, Deserialize)]
pub struct PreviewQuery {
    pub aid: i64,
}

pub async fn preview(State(state): State<AppState>, Query(query): Query<PreviewQuery>) -> Result<Json<Value>, ApiError> {
    let layout = state.library.preview(query.aid).await?;
    let facts = state.store.anime_facts().await?;
    let title = |aid: i64| facts.get(&aid).map(|anime| anime.title.clone());
    let entries: Vec<Value> = layout
        .entries
        .iter()
        .map(|entry| {
            json!({
                "seasonNumber": entry.sort_order,
                "aid": entry.aid,
                "title": title(entry.aid),
                "kind": entry.kind,
                "relationBadge": entry.badge.map(|badge| badge.name()),
                "mainLineSeason": entry.season_number,
                "hidden": entry.hidden,
                "airRange": { "start": entry.sort_date, "approx": entry.approx },
            })
        })
        .collect();
    let links: Vec<Value> = layout
        .links
        .iter()
        .map(|link| json!({ "aid": link.aid, "relatedAid": link.related_aid, "type": link.relation.name(), "relatedTitle": title(link.related_aid) }))
        .collect();
    Ok(Json(json!({
        "aid": query.aid,
        "title": layout.title,
        "seriesId": state.store.franchise_of(query.aid).await?,
        "needsReview": layout.needs_review,
        "missing": layout.missing,
        "seasons": entries,
        "links": links,
    })))
}

// ── Overrides ───────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverrideResource {
    pub id: i64,
    pub series_id: i64,
    pub aid: Option<i64>,
    pub kind: String,
    pub action: Value,
    pub created_at: String,
    pub orphaned: bool,
}

pub async fn overrides(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Vec<OverrideResource>>, ApiError> {
    if state.store.franchise(id).await?.is_none() {
        return Err(ApiError::not_found());
    }
    let rows = state.store.overrides(id).await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| OverrideResource {
                id: row.id,
                series_id: row.franchise_id,
                aid: row.aid,
                action: serde_json::from_str(&row.payload_json).unwrap_or(Value::Null),
                kind: row.kind,
                created_at: row.created_at,
                orphaned: row.orphaned,
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct AddOverride {
    pub aid: Option<i64>,
    /// As stored, e.g. `{"hide": {}}`, `{"order": {"after_aid": 12}}` or `{"title": {"text": "..."}}`.
    pub action: OverrideAction,
}

pub async fn add_override(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<AddOverride>) -> Result<Response, ApiError> {
    if state.store.franchise(id).await?.is_none() {
        return Err(ApiError::not_found());
    }
    let override_id = state.library.add_override(id, body.aid, body.action).await?;
    // The override may have moved with a merge; find it wherever it is now.
    let owner = state.store.overrides(id).await?.into_iter().find(|row| row.id == override_id).map(|row| row.franchise_id).unwrap_or(id);
    let list = overrides(State(state), Path(owner)).await?.0;
    let created = list.into_iter().find(|resource| resource.id == override_id);
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

pub async fn delete_override(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.library.delete_override(id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

// ── Episodes ────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeResource {
    pub id: i64,
    pub series_id: i64,
    /// The entry's position, as in the series' seasons. Sonoko never shows it: see `season_title`.
    pub season_number: i64,
    /// Sonoko: the entry's title, which the UI shows where Sonarr shows a season number.
    pub season_title: Option<String>,
    pub episode_number: i64,
    pub absolute_episode_number: Option<i64>,
    pub title: Option<String>,
    pub air_date: Option<String>,
    pub monitored: bool,
    pub has_file: bool,
    pub aid: i64,
    pub eid: i64,
    /// regular | special | credit | trailer | parody | other
    pub episode_type: &'static str,
    /// have | missing | unaired | grabbed | ignored
    pub status: String,
    pub file_count: i64,
    pub shoko_episode_id: Option<i64>,
}

pub(crate) fn episode_type(ep_type: i64) -> &'static str {
    match ep_type {
        1 => "regular",
        2 => "special",
        3 => "credit",
        4 => "trailer",
        5 => "parody",
        _ => "other",
    }
}

/// `GET /episode?seriesId=`, or `?episodeIds=1&episodeIds=2` (also comma-separated), as Sonarr's pages ask.
pub async fn episodes(State(state): State<AppState>, RawQuery(query): RawQuery) -> Result<Json<Vec<EpisodeResource>>, ApiError> {
    let pairs: Vec<(String, String)> = url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()).into_owned().collect();
    let series_id = pairs.iter().find(|(key, _)| key == "seriesId").and_then(|(_, value)| value.parse::<i64>().ok());
    let wanted: Vec<i64> = pairs
        .iter()
        .filter(|(key, _)| key == "episodeIds" || key == "episodeIds[]")
        .flat_map(|(_, value)| value.split(',').filter_map(|id| id.trim().parse().ok()).collect::<Vec<i64>>())
        .collect();
    let franchises: Vec<i64> = match series_id {
        Some(id) => vec![id],
        None if !wanted.is_empty() => {
            let mut ids = Vec::new();
            for eid in &wanted {
                if let Some(id) = state.store.franchise_of_episode(*eid).await?
                    && !ids.contains(&id)
                {
                    ids.push(id);
                }
            }
            ids
        }
        None => return Err(ApiError::bad_request("give seriesId or episodeIds")),
    };
    let facts = state.store.anime_facts().await?;
    let mut out = Vec::new();
    for franchise_id in franchises {
        let entries = state.store.entries(franchise_id).await?;
        let position: HashMap<i64, i64> = entries.iter().map(|entry| (entry.aid, entry.sort_order)).collect();
        for episode in state.store.franchise_episodes(franchise_id).await? {
            if !wanted.is_empty() && !wanted.contains(&episode.eid) {
                continue;
            }
            out.push(EpisodeResource {
                id: episode.eid,
                series_id: episode.franchise_id,
                season_number: position.get(&episode.aid).copied().unwrap_or(0),
                season_title: facts.get(&episode.aid).map(|anime| anime.title.clone()),
                episode_number: episode.ep_number,
                absolute_episode_number: episode.absolute_number,
                title: episode.title_en.or(episode.title_romaji),
                air_date: episode.air_date,
                monitored: episode.monitored,
                has_file: episode.status == "have",
                aid: episode.aid,
                eid: episode.eid,
                episode_type: episode_type(episode.ep_type),
                status: episode.status,
                file_count: episode.file_count,
                shoko_episode_id: episode.shoko_episode_id,
            });
        }
    }
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorEpisodes {
    pub episode_ids: Vec<i64>,
    pub monitored: bool,
}

pub async fn monitor_episodes(State(state): State<AppState>, Json(body): Json<MonitorEpisodes>) -> Result<Response, ApiError> {
    let mut tx = state.store.begin().await?;
    let changed = sonoko_store::set_episode_monitored(&mut tx, &body.episode_ids, body.monitored).await?;
    tx.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "changed": changed }))).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_lose_anidbs_link_codes() {
        let text = "http://anidb.net/ch10070 [Bulma] is a girl. The boy, http://anidb.net/ch2116 [Son Gokuu], lived alone. [Note]";
        assert_eq!(plain(text), "Bulma is a girl. The boy, Son Gokuu, lived alone. [Note]");
    }
}

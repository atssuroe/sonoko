//! Franchises as Sonarr series: a franchise is a `series`, its entries are its `seasons` (in display order, so a
//! season number is an entry's position), and AniDB episodes are `episode`s. Fields Sonarr lacks are added beside
//! Sonarr's own (`aid`, `kind`, `relationBadge`, `airRange`, `mainLineSeason`, ...).

use std::collections::{BTreeSet, HashMap};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use sonoko_franchise::OverrideAction;
use sonoko_library::{AddOptions, Added, LibraryError};
use sonoko_store::{AnimeFactsRow, EntryRow, EpisodeView, FranchiseEdit, FranchiseRow, FranchiseStats, LinkRow};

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
    pub size_on_disk: i64,
    pub percent_of_episodes: f64,
    pub monitored_missing: i64,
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
    pub episode_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statistics: Option<Statistics>,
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
pub struct SeriesResource {
    pub id: i64,
    pub title: String,
    pub sort_title: Option<String>,
    /// continuing | ended
    pub status: &'static str,
    pub year: Option<i64>,
    pub monitored: bool,
    /// Sonarr's two-way switch: `all` unless new entries are left unmonitored.
    pub monitor_new_items: &'static str,
    /// all | main_only | none
    pub monitor_new_entries: String,
    pub quality_profile_id: i64,
    pub series_type: &'static str,
    pub season_folder: bool,
    pub added: String,
    pub anchor_aid: i64,
    pub title_override: Option<String>,
    pub sort_direction: Option<String>,
    pub needs_review: bool,
    pub seasons: Vec<SeasonResource>,
    pub statistics: Statistics,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<LinkResource>>,
}

fn year_of(date: Option<&str>) -> Option<i64> {
    date.and_then(|date| date.get(..4)).and_then(|year| year.parse().ok())
}

fn season(entry: &EntryRow, facts: &HashMap<i64, AnimeFactsRow>, statistics: Option<Statistics>) -> SeasonResource {
    let anime = facts.get(&entry.aid);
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
        episode_count: anime.and_then(|anime| anime.eps_regular),
        statistics,
    }
}

fn series(
    franchise: FranchiseRow,
    entries: &[&EntryRow],
    facts: &HashMap<i64, AnimeFactsRow>,
    stats: FranchiseStats,
    seasons: Vec<SeasonResource>,
) -> SeriesResource {
    let first_dated = entries.iter().filter_map(|entry| facts.get(&entry.aid)).find_map(|anime| anime.start_date.as_deref());
    // Ongoing while any shown entry has no end date yet or episodes still to air.
    let open = entries
        .iter()
        .filter(|entry| entry.visibility == "shown")
        .any(|entry| facts.get(&entry.aid).is_some_and(|anime| anime.end_date.is_none()));
    let continuing = open || stats.total_episode_count > stats.episode_count;
    SeriesResource {
        id: franchise.id,
        title: franchise.title,
        sort_title: franchise.sort_title,
        status: if continuing { "continuing" } else { "ended" },
        year: year_of(first_dated),
        monitored: franchise.monitored,
        monitor_new_items: if franchise.monitor_new_entries == "none" { "none" } else { "all" },
        monitor_new_entries: franchise.monitor_new_entries,
        quality_profile_id: franchise.quality_profile_id,
        series_type: "anime",
        season_folder: true,
        added: franchise.added_at,
        anchor_aid: franchise.anchor_aid,
        title_override: franchise.title_override,
        sort_direction: franchise.sort_direction,
        needs_review: franchise.needs_review,
        seasons,
        statistics: Statistics {
            season_count: stats.entry_count,
            episode_file_count: stats.episode_file_count,
            episode_count: stats.episode_count,
            total_episode_count: stats.total_episode_count,
            size_on_disk: stats.size_on_disk,
            percent_of_episodes: percent(stats.episode_file_count, stats.episode_count),
            monitored_missing: stats.monitored_missing,
        },
        links: None,
    }
}

/// One franchise with per-season statistics and cross-links.
async fn series_detail(state: &AppState, id: i64) -> Result<Option<SeriesResource>, ApiError> {
    let Some(franchise) = state.store.franchise(id).await? else { return Ok(None) };
    let facts = state.store.anime_facts().await?;
    let entries = state.store.entries(id).await?;
    let episodes = state.store.franchise_episodes(id).await?;
    let stats = state.store.franchise_stats().await?.remove(&id).unwrap_or_default();
    let seasons = entries
        .iter()
        .map(|entry| {
            let own: Vec<&EpisodeView> = episodes.iter().filter(|episode| episode.aid == entry.aid && episode.ep_type == 1).collect();
            let aired = own.iter().filter(|episode| episode.status != "unaired").count() as i64;
            let have = own.iter().filter(|episode| episode.status == "have").count() as i64;
            let statistics = Statistics {
                season_count: 1,
                episode_file_count: have,
                episode_count: aired,
                total_episode_count: own.len() as i64,
                size_on_disk: 0,
                percent_of_episodes: percent(have, aired),
                monitored_missing: own.iter().filter(|episode| episode.monitored && episode.status == "missing").count() as i64,
            };
            season(entry, &facts, Some(statistics))
        })
        .collect();
    let refs: Vec<&EntryRow> = entries.iter().collect();
    let mut resource = series(franchise, &refs, &facts, stats, seasons);
    resource.links = Some(state.store.links(id).await?.into_iter().map(LinkResource::from).collect());
    Ok(Some(resource))
}

// ── Series ──────────────────────────────────────────────────────────────────

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<SeriesResource>>, ApiError> {
    let facts = state.store.anime_facts().await?;
    let mut stats = state.store.franchise_stats().await?;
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
            let seasons = entries.iter().map(|entry| season(entry, &facts, None)).collect();
            let stats = stats.remove(&franchise.id).unwrap_or_default();
            series(franchise, &entries, &facts, stats, seasons)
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
}

fn yes() -> bool {
    true
}

pub async fn add(State(state): State<AppState>, Json(body): Json<AddSeries>) -> Result<Response, ApiError> {
    let mode = body.monitor_new_entries.unwrap_or_else(|| "all".into());
    if !MONITOR_MODES.contains(&mode.as_str()) {
        return Err(ApiError::bad_request(format!("monitorNewEntries must be one of {MONITOR_MODES:?}")));
    }
    let options = AddOptions { monitored: body.monitored, monitor_new_entries: mode };
    match state.library.add(body.aid, options).await? {
        Added::Created(outcome) => {
            if let Some(fetcher) = &state.fetcher {
                fetcher.fetch(outcome.missing.iter().copied().collect()).await;
            }
            let resource = series_detail(&state, outcome.franchise_id).await?.ok_or_else(ApiError::not_found)?;
            Ok((StatusCode::CREATED, Json(resource)).into_response())
        }
        Added::Exists(id) => {
            Err(ApiError::new(StatusCode::CONFLICT, format!("anime {} is already in series {id}", body.aid)).with("seriesId", json!(id)))
        }
        Added::NotCached => match &state.fetcher {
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
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditSeries {
    pub monitored: Option<bool>,
    pub monitor_new_entries: Option<String>,
    #[serde(default, deserialize_with = "some_option")]
    pub title_override: Option<Option<String>>,
    #[serde(default, deserialize_with = "some_option")]
    pub sort_direction: Option<Option<String>>,
    pub seasons: Option<Vec<SeasonEdit>>,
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
    let title_override = body.title_override.map(|title| title.map(|title| title.trim().to_string()).filter(|title| !title.is_empty()));
    let edit = FranchiseEdit {
        monitored: body.monitored,
        monitor_new_entries: body.monitor_new_entries,
        title_override,
        sort_direction: body.sort_direction,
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
    series_detail(&state, id).await?.map(Json).ok_or_else(ApiError::not_found)
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.library.delete(id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

pub async fn recompute(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<SeriesResource>, ApiError> {
    let Some(outcome) = state.library.recompute(id).await? else { return Err(ApiError::not_found()) };
    if let Some(fetcher) = &state.fetcher {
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
    let mut results: Vec<LookupResult> = Vec::new();
    for anime in found {
        if results.iter().any(|result| result.aid == anime.aid) {
            continue;
        }
        results.push(LookupResult {
            aid: anime.aid,
            year: year_of(anime.start_date.as_deref()),
            title: anime.title,
            kind: Some(anime.kind),
            start_date: anime.start_date,
            episode_count: anime.eps_regular,
            cached: true,
            collected: anime.shoko_series_id.is_some(),
            series_id: state.store.franchise_of(anime.aid).await?,
        });
    }
    // AniDB's title dump through Shoko finds anime Shoko has not cached yet.
    if let Some(shoko) = &state.shoko {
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
    /// The entry's position, as in the series' seasons.
    pub season_number: i64,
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

fn episode_type(ep_type: i64) -> &'static str {
    match ep_type {
        1 => "regular",
        2 => "special",
        3 => "credit",
        4 => "trailer",
        5 => "parody",
        _ => "other",
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeQuery {
    pub series_id: i64,
}

pub async fn episodes(State(state): State<AppState>, Query(query): Query<EpisodeQuery>) -> Result<Json<Vec<EpisodeResource>>, ApiError> {
    let entries = state.store.entries(query.series_id).await?;
    let position: HashMap<i64, i64> = entries.iter().map(|entry| (entry.aid, entry.sort_order)).collect();
    let episodes = state.store.franchise_episodes(query.series_id).await?;
    Ok(Json(
        episodes
            .into_iter()
            .map(|episode| EpisodeResource {
                id: episode.eid,
                series_id: episode.franchise_id,
                season_number: position.get(&episode.aid).copied().unwrap_or(0),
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
            })
            .collect(),
    ))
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

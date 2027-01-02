//! What Sonarr's UI asks for before it shows a page: translations, settings, tags, custom filters, languages,
//! quality profiles, commands, and the small status resources. Most are stored for real (settings, tags, filters);
//! the ones whose features come in later milestones answer with an empty or fixed value.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::OnceLock;

use crate::{ApiError, AppState};

// ── Translations ────────────────────────────────────────────────────────────

/// Sonarr's English strings, with Sonoko's changes laid over them.
pub(crate) fn strings() -> &'static Value {
    static STRINGS: OnceLock<Value> = OnceLock::new();
    STRINGS.get_or_init(|| {
        let mut strings: Map<String, Value> =
            serde_json::from_str(include_str!("../../../ui/localization/en.json")).expect("the English strings parse");
        let ours: Map<String, Value> =
            serde_json::from_str(include_str!("../../../ui/localization/sonoko-en.json")).expect("Sonoko's strings parse");
        strings.extend(ours);
        Value::Object(strings)
    })
}

pub async fn localization() -> Json<Value> {
    Json(json!({ "strings": strings() }))
}

pub async fn localization_language() -> Json<Value> {
    Json(json!({ "identifier": "en" }))
}

pub async fn languages() -> Json<Value> {
    // Release languages arrive with the parser (M3); until then the UI needs only a list to pick from.
    Json(json!([
        { "id": -1, "name": "Any" },
        { "id": 0, "name": "Unknown" },
        { "id": 1, "name": "English" },
        { "id": 8, "name": "Japanese" },
    ]))
}

// ── Settings sections ───────────────────────────────────────────────────────

fn default_section(section: &str) -> Option<Value> {
    match section {
        "ui" => Some(json!({
            "theme": "auto",
            "showRelativeDates": true,
            "shortDateFormat": "MMM D YYYY",
            "longDateFormat": "dddd, MMMM D YYYY",
            "timeFormat": "h(:mm)a",
            "timeZone": "",
            "firstDayOfWeek": 0,
            "enableColorImpairedMode": false,
            "headerColor": "fullColor",
            "calendarWeekColumnHeader": "ddd M/D",
            "uiLanguage": 1,
            // Sonoko: the franchise page's default block order (bible, "Sort direction").
            "franchiseSort": "desc",
        })),
        "metadata" => Some(json!({ "preferredMetadataLanguage": 1 })),
        // Sonarr's indexer options, plus Sonoko's search and decision settings (bible, "Search actions" and
        // "Decision specifications").
        // Sonoko: the hand-off to Shoko and failed downloads (bible, "Hand-off to Shoko", "Queue polling").
        "handoff" => Some(json!({
            "placeNextToExisting": false,
            "shokoIdentifyTimeout": 120,
            "removeReplacedFiles": false,
            "stallTimeout": 360,
            "redownloadFailed": true,
            // Sonoko: how torrents reach Shoko. "hardlink" keeps them seeding; "move" takes them out of the client;
            // "seedThenMove" waits for their seeding limits; "moveAndSeed" has the client move them and seed on.
            "torrentTransfer": "hardlink",
            // Sonoko: where files leave the library for checking (paths in Sonoko's container), and whether the
            // Check Library Files task moves them there by itself.
            "wrongAudioFolder": "",
            "duplicatesFolder": "",
            "dumpFolder": "",
            "moveWrongAudio": false,
            "moveDuplicates": false,
        })),
        "indexer" => Some(json!({
            "minimumAge": 0,
            "retention": 0,
            "maximumSize": 0,
            "rssSyncInterval": 15,
            // Sonoko: automatic grabbing, off by default (bible, "Automatic grabbing").
            "enableRss": false,
            "researchOnDelete": false,
            "minimumSeeders": 1,
            "autoGrabConfidence": 85,
            "batchMinCoverage": 50,
            "maxQueriesPerSearch": 6,
            // Sonoko: Anime Tosho, looked up by AniDB IDs (off until turned on).
            "animeToshoEnabled": false,
            "animeToshoUrl": sonoko_tosho::DEFAULT_URL,
            "animeToshoTorrent": true,
            "animeToshoUsenet": false,
            "animeToshoPriority": 25,
            // Off: Anime Tosho is used by interactive searches only unless turned on for automatic ones.
            "animeToshoAutomatic": false,
            // Sonoko: the audio-language rule's library default (english, japanese or any) and its evidence.
            "audioLanguage": "any",
            // Sonoko: which files the audio checks judge: all, skipExtras (not openings, endings and other extras) or
            // skipExtrasAndSpecials.
            "audioCheckScope": "skipExtras",
            "dubTerms": sonoko_decision::language::DEFAULT_DUB_TERMS,
            "dubGroups": [],
            // Check releases' audio tracks with Anime Tosho's MediaInfo (franchises with an audio rule only).
            "verifyAudioTracks": true,
            // Learn a franchise's dub groups from the audio of its files in Shoko.
            "learnDubGroups": true,
            // Seconds between the steps of Search All Missing (it pauses so indexers are not flooded).
            "catchupPause": 30,
        })),
        // Sonoko: AnimeSchedule.net, for Add New's seasonal anime and the calendar. The token is sealed when stored and
        // reads back as `********`. `subSchedule` says where subbed episodes' dates come from: `shoko` (Shoko's
        // airing calendar) or `animeschedule`; dubbed ones always come from AnimeSchedule.
        // Sonoko: franchises and Shoko's groups kept in step (groups.rs): `off` (default), `franchises` (franchises
        // drive groups), `groups` (groups drive franchises) or `hybrid` (franchises place new series, then groups win).
        "groups" => Some(json!({
            "groupSync": "off",
            "nameGroupsAfterFranchises": true,
        })),
        // Sonoko: Jellyfin, for System > Status (its state and the Shokofin plugin's). The key is sealed when stored.
        "jellyfin" => Some(json!({
            "url": "",
            "apiKey": "",
        })),
        // Sonoko: a Jellyfin collection for each franchise (collections.rs).
        "collections" => Some(json!({ "enabled": false })),
        // Sonoko: the sites artwork can be taken from, each off without its key (MediUX needs none).
        "artwork" => Some(json!({
            "tmdbToken": "",
            "fanartKey": "",
            "fanartPersonalKey": "",
            "tvdbKey": "",
            "tvdbPin": "",
            "mediux": false,
            // Whether the daily check gives episodes the pictures it finds for them.
            "fillEpisodes": false,
            // The same for the other kinds, and the language to look for.
            "fillPosters": false,
            "fillBackdrops": false,
            "fillLogos": false,
            "fillThumbs": false,
            "fillBanners": false,
            "fillLanguage": "en",
        })),
        "schedule" => Some(json!({
            "animeScheduleToken": "",
            "subSchedule": "shoko",
        })),
        _ => None,
    }
}

/// Fields stored sealed, by section: they read back as `********`, and `********` in a body keeps the stored value.
const SECRET_FIELDS: &[(&str, &str)] = &[
    ("schedule", "animeScheduleToken"),
    ("jellyfin", "apiKey"),
    ("artwork", "tmdbToken"),
    ("artwork", "fanartKey"),
    ("artwork", "fanartPersonalKey"),
    ("artwork", "tvdbKey"),
    ("artwork", "tvdbPin"),
];

fn is_secret(section: &str, key: &str) -> bool {
    SECRET_FIELDS.iter().any(|(s, k)| *s == section && *k == key)
}

/// A sealed field's value, opened: `None` when it is empty or cannot be opened.
pub(crate) async fn section_secret(state: &AppState, section: &str, key: &str) -> Result<Option<String>, ApiError> {
    let Some(stored) = state.store.setting(section).await? else { return Ok(None) };
    let Ok(stored) = serde_json::from_str::<Value>(&stored) else { return Ok(None) };
    let Some(sealed) = stored[key].as_str().filter(|sealed| !sealed.is_empty()) else { return Ok(None) };
    match state.secrets.open(sealed) {
        Ok(plain) => Ok(Some(plain).filter(|plain| !plain.trim().is_empty())),
        Err(error) => {
            tracing::warn!(%error, section, key, "a stored secret could not be opened");
            Ok(None)
        }
    }
}

pub(crate) async fn stored_section(state: &AppState, section: &str) -> Result<Map<String, Value>, ApiError> {
    let mut value = default_section(section).ok_or_else(ApiError::not_found)?;
    if let Some(stored) = state.store.setting(section).await?
        && let Ok(Value::Object(stored)) = serde_json::from_str::<Value>(&stored)
        && let Value::Object(fields) = &mut value
    {
        fields.extend(stored);
    }
    match value {
        Value::Object(fields) => Ok(fields),
        _ => Ok(Map::new()),
    }
}

pub(crate) async fn read_section(state: &AppState, section: &str) -> Result<Value, ApiError> {
    let mut fields = stored_section(state, section).await?;
    for (key, value) in fields.iter_mut() {
        if is_secret(section, key) && value.as_str().is_some_and(|sealed| !sealed.is_empty()) {
            *value = json!(crate::settings::MASK);
        }
    }
    let mut value = Value::Object(fields);
    value["id"] = json!(1);
    Ok(value)
}

pub async fn get_section(State(state): State<AppState>, Path(section): Path<String>) -> Result<Json<Value>, ApiError> {
    read_section(&state, &section).await.map(Json)
}

/// Saves the fields the section knows; anything else in the body is ignored.
pub async fn put_section(
    State(state): State<AppState>,
    Path(section): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let Some(Value::Object(defaults)) = default_section(&section) else { return Err(ApiError::not_found()) };
    let Value::Object(body) = body else { return Err(ApiError::bad_request("expected an object")) };
    let mut current = stored_section(&state, &section).await?;
    // Move and keep seeding is checked when chosen: the client has to see Shoko's folder.
    if section == "handoff"
        && body.get("torrentTransfer").and_then(Value::as_str) == Some(crate::handoff::SEED_IN_PLACE)
        && current.get("torrentTransfer").and_then(Value::as_str) != Some(crate::handoff::SEED_IN_PLACE)
        && let Some(problem) = crate::integrations::seed_in_place_problems(&state).await?.into_iter().next()
    {
        return Err(crate::integrations::validation_failure("torrentTransfer", problem));
    }
    let moved = ["dumpFolder", "duplicatesFolder", "wrongAudioFolder"]
        .iter()
        .any(|key| body.get(*key).is_some_and(|value| value.as_str() != Some(current.get(*key).and_then(Value::as_str).unwrap_or(""))));
    for (key, value) in body {
        if let Some(default) = defaults.get(&key) {
            let same_kind = std::mem::discriminant(default) == std::mem::discriminant(&value);
            if !same_kind {
                return Err(ApiError::bad_request(format!("{key} has the wrong type")));
            }
            if is_secret(&section, &key) {
                let given = value.as_str().unwrap_or_default().trim();
                if given == crate::settings::MASK {
                    continue;
                }
                current.insert(key, json!(state.secrets.seal_optional(given).unwrap_or_default()));
                continue;
            }
            current.insert(key, value);
        }
    }
    // Sonoko: the dump folder stands apart from every folder Shoko, the clients and the clean-up use.
    if section == "handoff" {
        let folder = |key: &str| {
            let path = current.get(key).and_then(Value::as_str).map(str::trim).filter(|path| !path.is_empty());
            path.map(std::path::PathBuf::from)
        };
        let settings = crate::cleanup::Settings {
            wrong_audio_folder: folder("wrongAudioFolder"),
            duplicates_folder: folder("duplicatesFolder"),
            ..Default::default()
        };
        if moved
            && let Some(dump) = folder("dumpFolder")
            && let Some(problem) = crate::dumpfolder::problem(&state, &dump, &settings).await?
        {
            return Err(crate::integrations::validation_failure("dumpFolder", problem));
        }
    }
    current.remove("id");
    state.store.set_setting(&section, &Value::Object(current).to_string()).await?;
    read_section(&state, &section).await.map(Json)
}

// ── Tags ────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct TagBody {
    label: String,
}

fn tag_label(body: &TagBody) -> Result<String, ApiError> {
    let label = body.label.trim().to_lowercase();
    if label.is_empty() || label.len() > 64 {
        return Err(ApiError::bad_request("a tag needs a label of 1 to 64 characters"));
    }
    Ok(label)
}

pub async fn tags(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!(state.store.tags().await?)))
}

pub async fn add_tag(State(state): State<AppState>, Json(body): Json<TagBody>) -> Result<Response, ApiError> {
    let tag = state.store.add_tag(&tag_label(&body)?).await?;
    Ok((StatusCode::CREATED, Json(json!(tag))).into_response())
}

pub async fn edit_tag(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<TagBody>) -> Result<Response, ApiError> {
    let label = tag_label(&body)?;
    if !state.store.rename_tag(id, &label).await? {
        return Err(ApiError::not_found());
    }
    Ok((StatusCode::ACCEPTED, Json(json!({ "id": id, "label": label }))).into_response())
}

pub async fn delete_tag(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_tag(id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

/// `GET /tag/detail`: each tag with what uses it: franchises, download clients, notifications, release profiles (as
/// `restrictionIds`, and `excludedReleaseProfileIds` for those excluding it) and delay profiles. Every list is always
/// present: the Tags page reads them all.
pub async fn tag_details(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    use sonoko_store::JsonTable;
    let by_franchise = state.store.franchise_tags().await?;
    let ids_in = |json: &Value| -> Vec<i64> { json.as_array().into_iter().flatten().filter_map(Value::as_i64).collect() };
    let parse = |text: &str| serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
    let clients: Vec<(i64, Vec<i64>)> =
        state.store.download_clients().await?.iter().map(|row| (row.id, ids_in(&parse(&row.tags_json)))).collect();
    let notifications: Vec<(i64, Vec<i64>)> =
        state.store.notifications().await?.iter().map(|row| (row.id, ids_in(&parse(&row.tags_json)))).collect();
    let release: Vec<(i64, Value)> =
        state.store.json_rows(JsonTable::ReleaseProfile).await?.into_iter().map(|(id, body)| (id, parse(&body))).collect();
    let delay: Vec<(i64, Value)> =
        state.store.json_rows(JsonTable::DelayProfile).await?.into_iter().map(|(id, body)| (id, parse(&body))).collect();
    let users = |tag: i64, rows: &[(i64, Vec<i64>)]| -> Vec<i64> {
        rows.iter().filter(|(_, tags)| tags.contains(&tag)).map(|(id, _)| *id).collect()
    };
    let users_by = |tag: i64, rows: &[(i64, Value)], key: &str| -> Vec<i64> {
        rows.iter().filter(|(_, body)| ids_in(&body[key]).contains(&tag)).map(|(id, _)| *id).collect()
    };
    let details: Vec<Value> = state
        .store
        .tags()
        .await?
        .into_iter()
        .map(|tag| {
            let mut series: Vec<i64> = by_franchise.iter().filter(|(_, tags)| tags.contains(&tag.id)).map(|(id, _)| *id).collect();
            series.sort_unstable();
            json!({
                "id": tag.id,
                "label": tag.label,
                "seriesIds": series,
                "delayProfileIds": users_by(tag.id, &delay, "tags"),
                "importListIds": [],
                "notificationIds": users(tag.id, &notifications),
                "restrictionIds": users_by(tag.id, &release, "tags"),
                "excludedReleaseProfileIds": users_by(tag.id, &release, "excludedTags"),
                "indexerIds": [],
                "downloadClientIds": users(tag.id, &clients),
                "autoTagIds": [],
            })
        })
        .collect();
    Ok(Json(json!(details)))
}

// ── Custom filters ──────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct FilterBody {
    #[serde(rename = "type")]
    kind: String,
    label: String,
    filters: Value,
}

fn filter_json(id: i64, kind: &str, label: &str, filters: &str) -> Value {
    json!({ "id": id, "type": kind, "label": label, "filters": serde_json::from_str::<Value>(filters).unwrap_or(json!([])) })
}

pub async fn custom_filters(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let filters: Vec<Value> =
        state.store.custom_filters().await?.iter().map(|row| filter_json(row.id, &row.kind, &row.label, &row.filters_json)).collect();
    Ok(Json(json!(filters)))
}

async fn save_filter(state: &AppState, id: Option<i64>, body: FilterBody) -> Result<Json<Value>, ApiError> {
    if body.label.trim().is_empty() || !body.filters.is_array() {
        return Err(ApiError::bad_request("a custom filter needs a label and a list of filters"));
    }
    let filters = body.filters.to_string();
    let id = state.store.save_custom_filter(id, &body.kind, body.label.trim(), &filters).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(filter_json(id, &body.kind, body.label.trim(), &filters)))
}

pub async fn add_custom_filter(State(state): State<AppState>, Json(body): Json<FilterBody>) -> Result<Json<Value>, ApiError> {
    save_filter(&state, None, body).await
}

pub async fn edit_custom_filter(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<FilterBody>,
) -> Result<Json<Value>, ApiError> {
    save_filter(&state, Some(id), body).await
}

pub async fn delete_custom_filter(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_custom_filter(id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

// ── Disk space ──────────────────────────────────────────────────────────────

/// `GET /diskspace`: the drives of Sonoko's config folder, Shoko's managed folders and the download folders, each once,
/// under the first of those on it. Folders Sonoko cannot see are left out.
pub async fn disk_space(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let maps = state.store.path_maps().await?;
    let mut places = vec![(std::path::PathBuf::from(&state.info.app_data), "Sonoko".to_string())];
    for folder in state.store.folders().await? {
        places.push((crate::handoff::to_local(&maps, "shoko", None, &folder.path), folder.name));
    }
    for map in maps.iter().filter(|map| map.service == "download_client") {
        places.push((std::path::PathBuf::from(&map.local_prefix), "Downloads".to_string()));
    }
    // A network drive that is away can hold this up, so not on the server's own threads.
    let found = tokio::task::spawn_blocking(move || drives(&places)).await.map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(Json(found))
}

fn drives(places: &[(std::path::PathBuf, String)]) -> Vec<Value> {
    use std::os::unix::fs::MetadataExt;
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for (path, label) in places {
        let (Ok(meta), Ok(drive)) = (std::fs::metadata(path), rustix::fs::statvfs(path)) else { continue };
        if drive.f_blocks > 0 && seen.insert(meta.dev()) {
            found.push(json!({
                "path": path.display().to_string(),
                "label": label,
                "freeSpace": drive.f_bavail * drive.f_frsize,
                "totalSpace": drive.f_blocks * drive.f_frsize,
            }));
        }
    }
    found
}

// ── Fixed until their milestones ────────────────────────────────────────────

pub async fn empty_list() -> Json<Value> {
    Json(json!([]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_drive_is_listed_once() {
        let here = std::env::temp_dir();
        let places = [(here.clone(), "Sonoko".to_string()), (here.clone(), "Anime".into()), (here.join("not-there"), "Gone".into())];
        let found = drives(&places);
        assert_eq!((found.len(), found[0]["label"].as_str()), (1, Some("Sonoko")));
        assert!(found[0]["totalSpace"].as_u64().unwrap() > 0);
    }
}

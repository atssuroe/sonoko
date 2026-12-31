//! Pictures of an item's own (`docs/artwork.md`, phase 3), and keeping them in place.
//!
//! Items sharing a Shoko entry can't have different preferred images there, so a different picture for one of them is
//! kept by Sonoko and set in Jellyfin only. Jellyfin loses it when it replaces its images, and a regrouping makes new
//! items without it. A check after each scan (and hourly, for what happens between scans) finds the items again by what
//! they are about (`Place`) and puts the pictures back.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use serde_json::{Value, json};
use sonoko_decision::artwork::{Facts, Item, ItemKind, Keep, Keys, Label, Library, OwnTarget, Place, keep, own_targets};
use sonoko_jellyfin::{JellyfinClient, JellyfinLibrary, field};
use sonoko_jobs::{FirstRun, JobContext, JobError, JobResult, Lane, TaskDef};
use sonoko_mirror::{HealthCheck, HealthLevel};
use sonoko_shoko::ShokoClient;
use sonoko_store::{ArtworkChange, ArtworkPut, now, parse_time};

use crate::artwork::{self, jellyfin_problem};
use crate::artwork_change::{self as change, Picture, Slot, Subject};
use crate::integrations::finding;
use crate::{ApiError, AppState};

pub const TASK: &str = "CheckArtwork";
const DAY: time::Duration = time::Duration::DAY;
/// How often to look when Jellyfin has not scanned since the last look.
const BETWEEN_SCANS: Duration = Duration::from_secs(60 * 60);

/// Sonoko's names for the Shoko numbers on Jellyfin's items. `films`: those whose episode has to be known.
pub(crate) async fn keys(state: &AppState, shoko: Option<&ShokoClient>, films: &[&Item]) -> Result<Keys, ApiError> {
    let mut keys = Keys { anime: state.store.anime_by_shoko_series().await?, ..Default::default() };
    for film in films {
        let Some(Label::Shoko(episode)) = film.label else { continue };
        let mut eid = state.store.episode_by_shoko_episode(episode).await?;
        if let (None, Some(shoko)) = (eid, shoko) {
            eid = shoko.episode_anidb_id(episode).await.map_err(change::shoko_problem)?;
        }
        keys.episodes.extend(eid.map(|eid| (episode, eid)));
    }
    Ok(keys)
}

/// The tag of the picture an item shows in a slot.
pub(crate) fn tag(raw: &Value, slot: Slot) -> Option<String> {
    let found = match slot {
        Slot::Backdrop => field(raw, "BackdropImageTags").and_then(|tags| tags.get(0)),
        slot => field(raw, "ImageTags").and_then(|tags| field(tags, slot.kind())),
    };
    found.and_then(Value::as_str).map(str::to_string)
}

fn lately(at: Option<&str>) -> bool {
    at.and_then(parse_time).is_some_and(|at| time::OffsetDateTime::now_utc() - at < DAY)
}

/// Writes on every item of a page which of its pictures are its own: `{slot: {change, state}}`, where the state is `kept`,
/// `lost` (put back at the next check) or `left` (lost twice in a day).
pub(crate) async fn mark(state: &AppState, page: &mut Value) -> Result<(), ApiError> {
    let changes = state.store.own_artwork().await?;
    let puts = state.store.artwork_puts().await?;
    let mut found: Vec<(String, Place, Value)> = Vec::new();
    for row in change::rows(page) {
        let text = |value: &Value| value.as_str().map(str::to_string);
        let place = &row["place"];
        let Some(kind) = ["show", "season", "specials", "movie", "collection"].into_iter().find(|kind| place["kind"] == *kind) else {
            continue;
        };
        let holds = place["holds"].as_array().into_iter().flatten().filter_map(text).collect();
        found.push((text(&row["id"]).unwrap_or_default(), Place { kind, main: text(&place["main"]), holds }, row["images"].clone()));
    }
    let places: Vec<(&str, &Place)> = found.iter().map(|(id, place, _)| (id.as_str(), place)).collect();
    let mut own: HashMap<String, Value> = found.iter().map(|(id, _, _)| (id.clone(), json!({}))).collect();
    for slot in Slot::ALL {
        let ours: Vec<&ArtworkChange> = changes.iter().filter(|change| change.slot == slot.name()).collect();
        let targets: Vec<OwnTarget> = ours.iter().map(|change| OwnTarget { name: &change.target, wide: change.wide }).collect();
        for (id, target) in own_targets(&places, &targets) {
            let Some(change) = ours.iter().find(|change| change.target == target) else { continue };
            let put = puts.iter().find(|put| put.change_id == change.id && put.jellyfin_id == id);
            let images = found.iter().find(|(known, _, _)| known == id).map(|(_, _, images)| images);
            let now = images.and_then(|images| images[slot.name()][0]["tag"].as_str());
            let state = match keep(put.map(|put| (put.tag.as_deref(), lately(put.lost_at.as_deref()))), now) {
                Keep::Fine => "kept",
                Keep::Put | Keep::PutBack => "lost",
                Keep::Leave => "left",
            };
            if let Some(slots) = own.get_mut(id) {
                slots[slot.name()] = json!({ "change": change.id, "state": state });
            }
        }
    }
    change::update(page, "own", &own);
    Ok(())
}

/// Puts a picture on an item and remembers how it was left. `lost`: it was found replaced just now.
async fn put(
    state: &AppState,
    client: &JellyfinClient,
    change: i64,
    id: &str,
    slot: Slot,
    picture: (&[u8], &str),
    lost_at: Option<String>,
) -> Result<(), String> {
    change::put(client, id, slot, picture.0, picture.1).await.map_err(|error| error.to_string())?;
    let items = client.items_by_id(&[id.to_string()]).await.map_err(|error| error.to_string())?;
    let put = ArtworkPut { change_id: change, jellyfin_id: id.into(), tag: items.first().and_then(|item| tag(item, slot)), lost_at };
    state.store.set_artwork_put(&put).await.map_err(|error| error.to_string())
}

/// Gives an item a picture of its own, in every library.
pub(crate) async fn apply(
    state: &AppState,
    franchise_id: i64,
    subject: Subject,
    slot: Slot,
    picture: Picture,
) -> Result<Json<Value>, ApiError> {
    let _one = state.artwork.changing.lock().await;
    let client = change::jellyfin(state).await?;
    let row = &subject.row;
    let target =
        own_target(row).ok_or_else(|| ApiError::bad_request("Sonoko doesn't know this item well enough to keep a picture for it alone"))?;
    let items: Vec<Value> = subject.places.into_iter().filter(|row| own_target(row).as_ref() == Some(&target)).collect();
    let went = change::remember(state, &client, &items, slot).await?;
    let made = ArtworkChange {
        franchise_id,
        aid: row["about"].as_i64(),
        own: true,
        wide: row["place"]["holds"].as_array().is_some_and(|holds| holds.len() > 1),
        target,
        slot: slot.name().into(),
        entry_kind: subject.kind,
        entry_id: subject.id,
        uid: picture.uid,
        source: picture.source,
        content_type: picture.content_type.clone(),
        data: Some(picture.bytes.clone()),
        items_json: serde_json::to_string(&went).expect("items serialize"),
        batch: picture.set.as_ref().map(|set| set.batch),
        remote_id: picture.set.map(|set| set.remote_id),
        ..Default::default()
    };
    let id = state.store.add_artwork_change(&made).await?;
    let mut failed = Vec::new();
    for item in &went {
        if let Err(error) = put(state, &client, id, &item.id, slot, (&picture.bytes, &picture.content_type), None).await {
            tracing::warn!(%error, item = item.id, "could not set a picture in Jellyfin");
            failed.push(json!({ "id": item.id, "name": item.name, "error": error }));
        }
    }
    state.store.set_artwork_change_state(id, "applied").await?;
    change::record(state, "artworkChanged", id, &made, &went, &failed).await?;
    change::answer(state, &client, franchise_id, &went, failed).await
}

fn own_target(row: &Value) -> Option<String> {
    Some(format!("{}:{}", row["place"]["kind"].as_str()?, row["place"]["main"].as_str()?))
}

/// `DELETE /api/v3/series/{id}/artwork/choice?itemId=&slot=`: gives an item the picture it shares again.
pub async fn share(
    State(state): State<AppState>,
    Path(franchise_id): Path<i64>,
    Query(place): Query<change::Place>,
) -> Result<Json<Value>, ApiError> {
    let page = change::page(&state, franchise_id).await?;
    let row = change::rows(&page).find(|row| row["id"] == place.item_id).ok_or_else(ApiError::not_found)?;
    let id = row["own"][place.slot.name()]["change"].as_i64();
    let id = id.ok_or_else(|| ApiError::bad_request("This item has no picture of its own"))?;
    let made = state.store.artwork_change(id).await?.ok_or_else(ApiError::not_found)?;
    let _one = state.artwork.changing.lock().await;
    end(&state, &made, true).await
}

/// Ends a picture of an item's own: the one chosen for it before stands again, or with `all` (or none before) the
/// shared one. Called under the lock.
pub(crate) async fn end(state: &AppState, made: &ArtworkChange, all: bool) -> Result<Json<Value>, ApiError> {
    let slot = Slot::parse(&made.slot).ok_or_else(|| ApiError::internal("unknown slot"))?;
    let client = change::jellyfin(state).await?;
    // The items it is on now, which may not be the ones it went to.
    let page = change::page(state, made.franchise_id).await?;
    let on: Vec<Value> = change::rows(&page).filter(|row| row["own"][slot.name()]["change"] == made.id).cloned().collect();
    let went = change::went(made);

    let earlier = if all { None } else { state.store.artwork_change_before(made).await? };
    let mut kept = None;
    if let Some(earlier) = &earlier {
        kept = state.store.artwork_data(earlier.id).await?.map(|bytes| (bytes, earlier.content_type.clone()));
    }
    // Read before anything changes, so a Jellyfin or Shoko that is away leaves all as it was.
    let mut back = Vec::new();
    for row in &on {
        let id = row["id"].as_str().unwrap_or_default().to_string();
        let picture = match &kept {
            Some(picture) => Some(picture.clone()),
            // Nothing else supplies these: taking the picture off leaves none.
            None if all && !slot.shared() => None,
            None => shared_picture(state, &client, &page, row, slot, &went).await?,
        };
        back.push((id, row["name"].as_str().map(str::to_string), row["kind"].as_str().unwrap_or_default().to_string(), picture));
    }
    if all {
        state.store.end_artwork_changes(&made.target, &made.slot).await?;
    } else {
        state.store.set_artwork_change_state(made.id, "undone").await?;
    }
    let mut failed = Vec::new();
    let mut changed = Vec::new();
    for (id, name, kind, picture) in back {
        let result = match (&picture, &earlier) {
            (Some((bytes, kind)), Some(earlier)) => put(state, &client, earlier.id, &id, slot, (bytes, kind), None).await,
            (Some((bytes, kind)), None) => change::put(&client, &id, slot, bytes, kind).await.map_err(|error| error.to_string()),
            (None, _) => client.delete_image(&id, slot.kind(), 0).await.map_err(|error| error.to_string()),
        };
        if let Err(error) = result {
            failed.push(json!({ "id": id, "name": name, "error": error }));
        }
        changed.push(change::Went { id, name, kind, before: None });
    }
    change::record(state, "artworkUndone", made.id, made, if changed.is_empty() { &went } else { &changed }, &failed).await?;
    change::answer(state, &client, made.franchise_id, &changed, failed).await
}

/// What an item would show without a picture of its own: what the items sharing its entry show, or Shoko's preferred
/// image, or else what it had before.
async fn shared_picture(
    state: &AppState,
    client: &JellyfinClient,
    page: &Value,
    row: &Value,
    slot: Slot,
    went: &[change::Went],
) -> Result<Option<(Vec<u8>, String)>, ApiError> {
    let same = change::rows(page).filter(|other| {
        slot.shared()
            && other["id"] != row["id"]
            && !row["entry"].is_null()
            && other["entry"] == row["entry"]
            && other["own"][slot.name()].is_null()
    });
    for other in same.filter(|other| other["images"][slot.name()].is_array()) {
        let id = other["id"].as_str().unwrap_or_default();
        if let Some(image) = client.image(id, slot.kind(), 0, None).await.map_err(jellyfin_problem)? {
            return Ok(Some((image.bytes, image.content_type)));
        }
    }
    let entry = &row["entry"];
    let id = entry["id"].as_str().map(str::to_string).or_else(|| entry["id"].as_i64().map(|id| id.to_string()));
    let entity = id.and_then(|id| change::entity(entry["kind"].as_str()?, &id));
    if let (Some(shoko), Some(entity), true) = (state.shoko.client(), entity, slot.shared() && row["preferred"] == "on") {
        let links = shoko.image_links(&entity, slot.kind()).await.map_err(change::shoko_problem)?;
        if let Some(link) = links.iter().find(|link| link.is_preferred)
            && let Some(bytes) = shoko.image_bytes(&link.image_id).await.map_err(change::shoko_problem)?
        {
            let kind = change::sniff(&bytes).unwrap_or("image/jpeg").to_string();
            return Ok(Some((bytes, kind)));
        }
    }
    let before = went.iter().find(|item| row["id"] == item.id.as_str()).or(went.first()).and_then(|item| item.before.as_ref());
    match before {
        Some(kept) => match tokio::fs::read(change::folder(state).join(&kept.hash)).await {
            Ok(bytes) => Ok(Some((bytes, kept.content_type.clone()))),
            Err(_) => Err(ApiError::bad_request("The previous picture is no longer kept. Choose another instead")),
        },
        None => Ok(None),
    }
}

// ── The check ───────────────────────────────────────────────────────────────

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(TASK, Lane::Housekeeping, move |context: JobContext| {
        let state = job_state.clone();
        async move { check(&state, context.trigger != "scheduled").await }
    });
}

pub fn task() -> TaskDef {
    TaskDef {
        name: TASK.into(),
        title: "Check Artwork".into(),
        interval: Duration::from_secs(5 * 60),
        first_run: FirstRun::After(Duration::from_secs(120)),
        enabled: true,
    }
}

fn warning(message: String) -> HealthCheck {
    finding("Artwork", HealthLevel::Warning, message)
}

/// Puts back the pictures of items' own that Jellyfin lost. Without `now` only after a scan, or once an hour.
async fn check(state: &AppState, now_please: bool) -> JobResult {
    let store = |error: sonoko_store::StoreError| JobError::Fail(error.to_string());
    let away = |error: sonoko_jellyfin::JellyfinError| JobError::Retry(format!("Jellyfin: {error}"));
    let changes = state.store.own_artwork().await.map_err(store)?;
    if changes.is_empty() && !state.store.has_shared_artwork().await.map_err(store)? {
        state.health.set("artwork", vec![]);
        return Ok("No artwork was chosen, so there is nothing to keep".into());
    }
    let Some(client) = crate::jellyfin::stored_client(state).await.map_err(JobError::Fail)? else {
        return Ok("Jellyfin is not set up".into());
    };
    let (scanning, ended) = client.last_scan().await.map_err(away)?;
    if scanning {
        return Ok("Jellyfin is scanning: checked once it is done".into());
    }
    {
        let checked = state.artwork.checked.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, scan)) = checked.as_ref()
            && !now_please
            && *scan == ended
            && at.elapsed() < BETWEEN_SCANS
        {
            return Ok("Jellyfin has not scanned since the last check".into());
        }
    }

    let _one = state.artwork.changing.lock().await;
    // Read again: a choice may have been made while waiting.
    let changes = state.store.own_artwork().await.map_err(store)?;
    let mut health = Vec::new();
    match client.shokofin_configuration().await {
        Ok(config) => {
            let off = artwork::image_settings(&config).off();
            if !off.is_empty() {
                health.push(warning(format!(
                    "Shokofin ignores Shoko's preferred images for {}, so artwork chosen for them won't last. Turn on Respect Preferred Image in Automatic Image Search in Shokofin's image settings",
                    off.join(", ")
                )));
            }
        }
        Err(error) => tracing::warn!(%error, "could not read Shokofin's settings"),
    }
    let libraries: Vec<JellyfinLibrary> =
        client.libraries().await.map_err(away)?.into_iter().filter(|library| library.shokofin && !library.id.is_empty()).collect();
    health.extend(libraries.iter().filter(|library| library.is_virtual() && library.saves_beside_media).map(|library| {
        warning(format!(
            "Save artwork into media folders is on for the Jellyfin library {}. Shokofin cleans the folders it builds, so artwork saved there can go. Turn it off",
            library.name
        ))
    }));
    let summary = put_back(state, &client, &libraries, &changes, &mut health).await?;
    state.health.set("artwork", health);
    *state.artwork.checked.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), ended));
    Ok(summary)
}

async fn put_back(
    state: &AppState,
    client: &JellyfinClient,
    libraries: &[JellyfinLibrary],
    changes: &[ArtworkChange],
    health: &mut Vec<HealthCheck>,
) -> JobResult {
    if changes.is_empty() {
        return Ok("Shoko keeps every choice".into());
    }
    let store = |error: sonoko_store::StoreError| JobError::Fail(error.to_string());
    let away = |error: sonoko_jellyfin::JellyfinError| JobError::Retry(format!("Jellyfin: {error}"));
    let retry = |error: ApiError| JobError::Retry(error.message());

    // Lists, never an item at a time.
    let mut raw: HashMap<String, Value> = HashMap::new();
    let mut library_of: HashMap<String, usize> = HashMap::new();
    let mut items: Vec<Item> = Vec::new();
    let mut add = |value: Value, library: Option<usize>| {
        if let Some(item) = artwork::item(&value).filter(|item| !raw.contains_key(&item.id)) {
            library_of.extend(library.map(|library| (item.id.clone(), library)));
            raw.insert(item.id.clone(), value);
            items.push(item);
        }
    };
    for (index, library) in libraries.iter().enumerate() {
        client.library_items(&library.id).await.map_err(away)?.into_iter().for_each(|value| add(value, Some(index)));
    }
    let about = |kind: &'static str| changes.iter().filter(move |change| change.target.starts_with(kind));
    if about("collection:").next().is_some() {
        client.collections().await.map_err(away)?.into_iter().for_each(|value| add(value, None));
    }

    // Only the films and groups some picture is kept for.
    let shoko = state.shoko.client();
    let shoko = shoko.as_deref();
    let series_of: HashMap<i64, i64> =
        state.store.anime_by_shoko_series().await.map_err(store)?.into_iter().map(|(series, aid)| (aid, series)).collect();
    let film_series: HashSet<i64> = about("movie:").filter_map(|change| series_of.get(&change.aid?).copied()).collect();
    let films: Vec<&Item> = items
        .iter()
        .filter(|item| item.kind == ItemKind::Movie && item.series.is_some_and(|series| film_series.contains(&series)))
        .collect();
    let mut keys = keys(state, shoko, &films).await.map_err(retry)?;
    let mut facts = Facts::default();
    if let Some(shoko) = shoko {
        for (aid, series) in about("collection:").filter_map(|change| Some((change.aid?, *series_of.get(&change.aid?)?))) {
            let groups =
                artwork::groups_above(shoko, series, &mut facts).await.map_err(|error| JobError::Retry(format!("Shoko: {error}")))?;
            groups.into_iter().for_each(|group| keys.group_anime.entry(group).or_default().push(aid));
        }
    }
    let library = Library::new(&items);
    let found: Vec<(&str, Place)> = items.iter().map(|item| (item.id.as_str(), library.place(item, &facts, &keys))).collect();
    let places: Vec<(&str, &Place)> = found.iter().map(|(id, place)| (*id, place)).collect();

    let mut puts: BTreeMap<(i64, String), ArtworkPut> = BTreeMap::new();
    for put in state.store.artwork_puts().await.map_err(store)? {
        puts.insert((put.change_id, put.jellyfin_id.clone()), put);
    }
    let (mut done, mut failed) = (Vec::new(), Vec::new());
    let mut left = 0;
    let mut on: HashSet<(i64, String)> = HashSet::new();
    for slot in Slot::ALL {
        let ours: Vec<&ArtworkChange> = changes.iter().filter(|change| change.slot == slot.name()).collect();
        let targets: Vec<OwnTarget> = ours.iter().map(|change| OwnTarget { name: &change.target, wide: change.wide }).collect();
        for (id, target) in own_targets(&places, &targets) {
            let Some(change) = ours.iter().find(|change| change.target == target) else { continue };
            let value = &raw[id];
            let library = library_of.get(id).map(|index| &libraries[*index]);
            let kind = field(value, "Type").and_then(Value::as_str).unwrap_or_default();
            // One Shokofin doesn't supply is set whether the library fetches such or not.
            if !slot.is_of(kind) || slot.shared() && library.is_some_and(|library| !library.fetches(kind, slot.kind())) {
                continue;
            }
            on.insert((change.id, id.to_string()));
            if !change.wide && found.iter().any(|(known, place)| *known == id && place.holds.len() > 1) {
                state.store.widen_artwork_change(change.id).await.map_err(store)?;
            }
            let put_there = puts.get(&(change.id, id.to_string()));
            let action = keep(put_there.map(|put| (put.tag.as_deref(), lately(put.lost_at.as_deref()))), tag(value, slot).as_deref());
            if action == Keep::Fine {
                continue;
            }
            let name = format!("the {} of {}", slot.label(), field(value, "Name").and_then(Value::as_str).unwrap_or(target));
            if let Some(library) = library.filter(|library| !library.is_virtual() && !library.saves_beside_media) {
                let files = client.image_files(id).await.map_err(away)?;
                if let Some((_, file)) = files.iter().find(|(kind, file)| kind == slot.kind() && library.holds_file(file)) {
                    health.push(warning(format!(
                        "{file} is in the way of the artwork chosen for {name}: Jellyfin uses a picture beside the videos first. Delete it, or turn on Save artwork into media folders for the Jellyfin library {}",
                        library.name
                    )));
                    left += 1;
                    continue;
                }
            }
            if action == Keep::Leave {
                health.push(warning(format!(
                    "Something replaced {name} in Jellyfin twice within a day, so Sonoko leaves it for a day. Another tool may be changing it. Choose the picture again to put it back now"
                )));
                left += 1;
                continue;
            }
            let Some(bytes) = state.store.artwork_data(change.id).await.map_err(store)? else { continue };
            let lost_at = (action == Keep::PutBack).then(now);
            match put(state, client, change.id, id, slot, (&bytes, &change.content_type), lost_at).await {
                Ok(()) => done.push(name),
                Err(error) => {
                    tracing::warn!(%error, item = id, "could not put a picture back in Jellyfin");
                    failed.push(name);
                }
            }
        }
    }
    // Items a regrouping took away, or that show another's now.
    for (change, id) in puts.into_keys().filter(|key| !on.contains(key)) {
        state.store.delete_artwork_put(change, &id).await.map_err(store)?;
    }
    if !failed.is_empty() {
        return Err(JobError::Retry(format!("Jellyfin did not take {}", failed.join(", "))));
    }
    let left = if left > 0 { format!("{left} left as they are: see System > Status") } else { String::new() };
    Ok(match (done.len(), left.is_empty()) {
        (0, true) => "All chosen artwork is in place".into(),
        (0, false) => left,
        (_, true) => format!("Put back {}", done.join(", ")),
        (_, false) => format!("Put back {}. {left}", done.join(", ")),
    })
}

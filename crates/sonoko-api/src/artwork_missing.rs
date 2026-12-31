//! Which pictures Jellyfin lacks, across every Shokofin library, and giving episodes theirs (`docs/artwork.md`).
//!
//! Jellyfin shows the season's or the show's poster for an episode without a picture, so a missing one is easily taken
//! for a wrong one. An episode gets the picture Shoko has for it; failing that TMDB's still, which is then made Shoko's
//! preferred image for the episode so it lasts. Nothing is put over a picture that is the episode's own.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};
use sonoko_artwork::{ArtworkClient, Source};
use sonoko_decision::artwork::{Entry, Facts, Item, Library};
use sonoko_jellyfin::{EpisodeImage, JellyfinClient, JellyfinError, JellyfinLibrary, episode_images, field};
use sonoko_jobs::{FirstRun, JobContext, JobError, JobResult, Lane, TaskDef};
use sonoko_shoko::models::ShokoImage;
use sonoko_shoko::{ShokoClient, ShokoError};
use sonoko_store::now;

use crate::artwork::{self, Listed};
use crate::artwork_change::{self as change, Slot};
use crate::{ApiError, AppState, artwork_sources};

pub const TASK: &str = "CheckMissingArtwork";
/// Where the last check's findings are kept.
const REPORT: &str = "artworkMissing";

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(TASK, Lane::Housekeeping, move |context: JobContext| {
        let state = job_state.clone();
        async move { run(&state, &context).await }
    });
}

pub fn task() -> TaskDef {
    TaskDef {
        name: TASK.into(),
        title: "Check Missing Artwork".into(),
        interval: Duration::from_secs(24 * 60 * 60),
        first_run: FirstRun::After(Duration::from_secs(30 * 60)),
        enabled: true,
    }
}

/// `GET /api/v3/artwork/missing`: what the last check found. `at` is null before the first.
pub async fn report(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let kept = state.store.setting(REPORT).await?.and_then(|text| serde_json::from_str(&text).ok());
    let mut report: Value = kept.unwrap_or_else(|| json!({ "at": null, "episodeCount": 0, "episodes": [], "items": [] }));
    let tried = crate::artwork_fill::tried(&state).await?;
    for item in report["items"].as_array_mut().into_iter().flatten() {
        let id = item["id"].as_str().unwrap_or_default();
        let known = item["missing"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|slot| tried.contains_key(&format!("{id}/{}", slot.as_str().unwrap_or_default())));
        item["tried"] = json!(known.collect::<Vec<_>>());
    }
    Ok(Json(report))
}

/// The kinds a type of item should have: those Jellyfin shows it by.
fn expected(item_type: &str) -> &'static [Slot] {
    match item_type {
        "Series" | "Movie" | "BoxSet" => &[Slot::Primary, Slot::Backdrop, Slot::Logo, Slot::Thumb, Slot::Banner],
        "Season" => &[Slot::Primary],
        _ => &[],
    }
}

fn text(value: &Value, name: &str) -> Option<String> {
    field(value, name).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

fn has(raw: &Value, slot: Slot) -> bool {
    match slot {
        Slot::Backdrop => field(raw, "BackdropImageTags").and_then(Value::as_array).is_some_and(|tags| !tags.is_empty()),
        slot => field(raw, "ImageTags").and_then(|tags| text(tags, slot.kind())).is_some(),
    }
}

/// Which franchise an item is of.
pub(crate) struct Franchises {
    /// Shoko series → anime.
    pub(crate) anime: HashMap<i64, i64>,
    pub(crate) of_anime: HashMap<i64, i64>,
    of_group: HashMap<i64, i64>,
}

impl Franchises {
    pub(crate) async fn read(state: &AppState) -> Result<Self, sonoko_store::StoreError> {
        let entries = state.store.all_entries().await?;
        Ok(Self {
            anime: state.store.anime_by_shoko_series().await?,
            of_anime: entries.into_iter().map(|entry| (entry.aid, entry.franchise_id)).collect(),
            of_group: state.store.shoko_group_links().await?.into_iter().map(|(franchise, group)| (group, franchise)).collect(),
        })
    }

    pub(crate) fn of(&self, item: &Item) -> Option<i64> {
        let by_series = item.series.and_then(|series| self.of_anime.get(self.anime.get(&series)?));
        by_series.or_else(|| self.of_group.get(&item.group?)).copied()
    }
}

/// The shows, seasons, films and collections without a picture they should have, and which.
pub(crate) fn lacking_items(listed: &Listed) -> Vec<(&Value, Item, Option<&JellyfinLibrary>, Vec<Slot>)> {
    let mut found = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (library, page) in &listed.pages {
        let library = library.map(|at| &listed.libraries[at]);
        for raw in page {
            // Other libraries' collections are theirs to look after.
            let ids = field(raw, "ProviderIds");
            if library.is_none() && !["ShokoGroup", "ShokoSeries"].iter().any(|name| ids.and_then(|ids| text(ids, name)).is_some()) {
                continue;
            }
            let Some(item) = artwork::item(raw).filter(|item| seen.insert(item.id.clone())) else { continue };
            let of = text(raw, "Type").unwrap_or_default();
            let kept = |slot: Slot| !slot.shared() || library.is_none_or(|library| library.fetches(&of, slot.kind()));
            let missing: Vec<Slot> = expected(&of).iter().copied().filter(|slot| kept(*slot) && !has(raw, *slot)).collect();
            if !missing.is_empty() {
                found.push((raw, item, library, missing));
            }
        }
    }
    found
}

/// An episode whose picture isn't its own.
struct Lacking {
    raw: Value,
    item: Item,
    library: String,
    franchise: Option<i64>,
    picture: EpisodeImage,
    /// Looked for, and there is none.
    tried: bool,
}

async fn run(state: &AppState, context: &JobContext) -> JobResult {
    let store = |error: sonoko_store::StoreError| JobError::Fail(error.to_string());
    let away = |error: JellyfinError| JobError::Retry(format!("Jellyfin: {error}"));
    let Some(client) = crate::jellyfin::stored_client(state).await.map_err(JobError::Fail)? else {
        return Ok("Jellyfin is not set up".into());
    };
    if client.last_scan().await.map_err(away)?.0 {
        return Err(JobError::Retry("Jellyfin is scanning. Trying again once it is done".into()));
    }
    let settings = crate::app::stored_section(state, "artwork").await.map_err(|error| JobError::Fail(error.message()))?;
    let fill = context.payload["fill"] == true || context.trigger == "scheduled" && settings["fillEpisodes"] == true;
    let only = context.payload["seriesId"].as_i64();

    let franchises = Franchises::read(state).await.map_err(store)?;
    let franchise = |item: &Item| franchises.of(item);

    let listed = artwork::list(state).await.map_err(|error| JobError::Retry(error.message()))?;
    let items: Vec<Value> = lacking_items(&listed)
        .into_iter()
        .map(|(raw, item, library, missing)| {
            json!({
                "id": item.id,
                "kind": item.kind,
                "name": text(raw, "Name"),
                "show": text(raw, "SeriesName"),
                "library": library.map(|library| &library.name),
                "url": client.web_url(&item.id),
                "seriesId": franchise(&item),
                "missing": missing,
            })
        })
        .collect();
    let mut lacking = Vec::new();
    let mut count = 0;
    let mut libraries_episodes = Vec::new();
    for library in &listed.libraries {
        libraries_episodes.push((library, client.library_episodes(&library.id).await.map_err(away)?));
    }
    let mut seen = HashSet::new();
    for (library, episodes) in libraries_episodes {
        // Nothing to say about pictures the library is set not to keep.
        if !library.fetches("Episode", "Primary") {
            continue;
        }
        let mut shows: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for raw in episodes {
            let present = text(&raw, "LocationType").as_deref() != Some("Virtual");
            if present && text(&raw, "Id").is_some_and(|id| seen.insert(id)) {
                shows.entry(text(&raw, "SeriesId").unwrap_or_default()).or_default().push(raw);
            }
        }
        for episodes in shows.into_values() {
            count += episodes.len();
            let pictures = episode_images(&episodes.iter().collect::<Vec<_>>());
            for (raw, picture) in episodes.into_iter().zip(pictures).filter(|(_, picture)| *picture != EpisodeImage::Still) {
                let Some(item) = artwork::item(&raw) else { continue };
                let franchise = franchise(&item);
                lacking.push(Lacking { raw, item, library: library.name.clone(), franchise, picture, tried: false });
            }
        }
    }

    let mut filled = 0;
    let mut problem = None;
    if fill {
        let mut filler = Filler::new(state, &client).await?;
        let mut left = Vec::new();
        let mut given: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        for mut episode in lacking {
            if filler.problem.is_some() || only.is_some() && episode.franchise != only {
                left.push(episode);
                continue;
            }
            match filler.give(&episode).await {
                Ok(Given::Put) => {
                    filled += 1;
                    if let Some(franchise) = episode.franchise {
                        given.entry(franchise).or_default().push(text(&episode.raw, "Name").unwrap_or_default());
                    }
                }
                // Someone chose it so.
                Ok(Given::AsChosen) => {}
                Ok(Given::Nothing) => {
                    // TMDB may still have one when it couldn't be asked.
                    episode.tried = filler.site_problem.is_none();
                    left.push(episode);
                }
                Err(error) => {
                    tracing::warn!(%error, item = episode.item.id, "could not give an episode its picture");
                    filler.problem = Some(error);
                    left.push(episode);
                }
            }
        }
        lacking = left;
        problem = filler.problem.or(filler.site_problem);
        for (franchise, names) in given {
            let title = format!("{} episode picture{}", names.len(), if names.len() == 1 { "" } else { "s" });
            let data = json!({ "releaseTitle": title, "slot": "still", "items": names.join(", "), "source": "Shoko, TMDB", "failed": 0 });
            state.store.record_history("artworkChanged", Some(franchise), None, &data.to_string()).await.map_err(store)?;
        }
        state.artwork.forget();
    }

    let lack = lacking.len();
    let episodes: Vec<Value> = lacking
        .iter()
        .map(|episode| {
            json!({
                "id": episode.item.id,
                "name": text(&episode.raw, "Name"),
                "number": episode.item.number,
                "season": field(&episode.raw, "ParentIndexNumber").and_then(Value::as_i64),
                "show": text(&episode.raw, "SeriesName"),
                "showId": episode.item.show_id,
                "library": episode.library,
                "url": client.web_url(&episode.item.id),
                "seriesId": episode.franchise,
                "state": artwork::picture_state(episode.picture),
                "tried": episode.tried,
            })
        })
        .collect();
    let report = json!({ "at": now(), "problem": problem, "filled": fill.then_some(filled), "episodeCount": count, "episodes": episodes,
                         "items": items });
    state.store.set_setting(REPORT, &report.to_string()).await.map_err(store)?;
    let gave = |count: i32| format!("Gave {count} episode{} a picture", if count == 1 { "" } else { "s" });
    if let Some(problem) = problem {
        return Err(JobError::Fail(format!("{}, then stopped: {problem}", gave(filled))));
    }
    let found = match lack {
        0 => format!("All {count} episodes have a picture of their own"),
        _ => format!("{lack} of {count} episodes have no picture of their own"),
    };
    Ok(if fill { format!("{}. {found}", gave(filled)) } else { found })
}

/// Takes what was filled off the last report, so the page needn't wait for the next check.
pub(crate) async fn found(state: &AppState, given: &HashSet<(String, Slot)>) -> Result<(), sonoko_store::StoreError> {
    let Some(mut report) = state.store.setting(REPORT).await?.and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
        return Ok(());
    };
    let Some(items) = report["items"].as_array_mut() else { return Ok(()) };
    for item in items.iter_mut() {
        let id = item["id"].as_str().unwrap_or_default().to_string();
        if let Some(missing) = item["missing"].as_array_mut() {
            missing.retain(|slot| !slot.as_str().and_then(Slot::parse).is_some_and(|slot| given.contains(&(id.clone(), slot))));
        }
    }
    items.retain(|item| item["missing"].as_array().is_some_and(|missing| !missing.is_empty()));
    state.store.set_setting(REPORT, &report.to_string()).await
}

enum Given {
    Put,
    AsChosen,
    Nothing,
}

struct Filler<'a> {
    state: &'a AppState,
    client: &'a JellyfinClient,
    shoko: std::sync::Arc<ShokoClient>,
    sites: ArtworkClient,
    /// What stopped it.
    problem: Option<String>,
    /// TMDB refused or asked for a pause: Shoko's pictures alone are still given.
    site_problem: Option<String>,
}

impl<'a> Filler<'a> {
    async fn new(state: &'a AppState, client: &'a JellyfinClient) -> Result<Self, JobError> {
        let fail = |error: ApiError| JobError::Fail(error.message());
        let shoko = change::shoko(state).map_err(fail)?;
        let sites = artwork_sources::client(state).await.map_err(fail)?;
        Ok(Self { state, client, shoko, sites, problem: None, site_problem: None })
    }

    async fn give(&mut self, episode: &Lacking) -> Result<Given, String> {
        let entry = Library::new(&[]).entry(&episode.item, &Facts::default());
        let (kind, id) = match entry {
            Some(Entry::ShokoEpisode(id)) => ("shokoEpisode", id.to_string()),
            Some(Entry::TmdbEpisode(id)) => ("tmdbEpisode", id.to_string()),
            Some(Entry::TmdbMovie(id)) => ("tmdbMovie", id.to_string()),
            _ => return Ok(Given::Nothing),
        };
        let entity = change::entity(kind, &id).ok_or("unknown kind of entry")?;
        let shoko_problem = |error: ShokoError| change::shoko_problem(error).message();
        let away = |error: JellyfinError| format!("Jellyfin: {error}");

        // One at a time with the choices made on the page.
        let _one = self.state.artwork.changing.lock().await;
        let images = self.shoko.entity_images(&entity).await.map_err(shoko_problem)?.unwrap_or_default();
        let picture = match pick(Slot::Still.of(images)) {
            // One Shoko lists but can't fetch is as good as none.
            Some(image) => change::held(&self.shoko, &image.uid).await.unwrap_or_else(|error| {
                tracing::warn!(%error, uid = image.uid, "Shoko could not fetch an episode's picture");
                None
            }),
            None => None,
        };
        let id = &episode.item.id;
        if let Some(bytes) = picture {
            let shown = self.client.image(id, "Primary", 0, None).await.map_err(away)?;
            if shown.is_some_and(|shown| shown.bytes == bytes) {
                return Ok(Given::AsChosen);
            }
            let content_type = change::sniff(&bytes).unwrap_or("image/jpeg");
            return match change::put(self.client, id, Slot::Still, &bytes, content_type).await {
                Ok(()) => Ok(Given::Put),
                Err(error) => Err(away(error)),
            };
        }

        if !self.sites.access().has(Source::Tmdb) || self.site_problem.is_some() || kind == "tmdbMovie" {
            return Ok(Given::Nothing);
        }
        let titles = artwork_sources::still_titles(&self.shoko, kind, &entity.id).await.map_err(shoko_problem)?;
        let found = match artwork_sources::offered(self.state, &self.sites, Source::Tmdb, &titles, Slot::Still).await {
            Ok(found) => match found.first() {
                Some(image) => self.sites.fetch(Source::Tmdb, &image.url).await.map(|(bytes, _)| Some(bytes)),
                None => Ok(None),
            },
            Err(error) => Err(error),
        };
        let bytes = match found {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return Ok(Given::Nothing),
            Err(error) => {
                tracing::warn!(%error, "could not get an episode's picture");
                self.site_problem = Some(error.to_string());
                return Ok(Given::Nothing);
            }
        };
        let Some(content_type) = change::sniff(&bytes) else { return Ok(Given::Nothing) };
        // Asked first: a key that isn't an administrator's leaves no stray image in Shoko.
        let kind = Slot::Still.shoko_kind();
        self.shoko.image_links(&entity, kind).await.map_err(shoko_problem)?;
        let stored = self.shoko.upload_image(bytes.clone(), content_type).await.map_err(shoko_problem)?;
        self.shoko.link_preferred_image(&entity, kind, &stored.uid).await.map_err(shoko_problem)?;
        change::put(self.client, id, Slot::Still, &bytes, content_type).await.map_err(away)?;
        Ok(Given::Put)
    }
}

/// The picture Shokofin would take: the preferred one, or else one Shoko already holds.
fn pick(images: Vec<ShokoImage>) -> Option<ShokoImage> {
    let best = images.iter().position(|image| image.preferred).or_else(|| images.iter().position(|image| image.available));
    images.into_iter().nth(best.unwrap_or(0))
}

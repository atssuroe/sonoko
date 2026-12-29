//! Whole MediUX sets (`docs/artwork.md`, phase 5): what sets there are for a franchise, which of a set's pictures would go
//! where, and applying or undoing them together.
//!
//! A set is made for a TMDB show, with a poster for the show and for each season and a title card for each episode. An
//! anime is the season most of its episodes are linked to in Shoko, and an episode the TMDB one it is linked to. Where
//! a show and its first season share an entry in Shoko but the set has a picture for each, the show gets one of its own.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonoko_artwork::{ArtworkClient, Image, Kind, Of, Set, SetKind, Source, SourceError, Title};
use sonoko_jobs::{JobContext, JobError, JobResult, Lane};
use sonoko_shoko::ShokoClient;

use crate::artwork_change::{self as change, Place, Slot, shoko_problem};
use crate::artwork_sources::{self, Shows, episodes_season};
use crate::{ApiError, AppState};

pub const APPLY: &str = "ApplyArtworkSet";
pub const UNDO: &str = "UndoArtworkSet";

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(APPLY, Lane::Housekeeping, move |context: JobContext| {
        let state = job_state.clone();
        async move { apply(&state, &context.payload).await }
    });
    let job_state = state.clone();
    state.jobs.register(UNDO, Lane::Housekeeping, move |context: JobContext| {
        let state = job_state.clone();
        async move { undo(&state, &context.payload).await }
    });
}

/// What an item is on TMDB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Where {
    show: Option<i64>,
    season: Option<i64>,
    movie: Option<i64>,
    collection: Option<i64>,
    /// Too few of the anime's episodes are in the season to be sure of it.
    unsure: bool,
}

/// Finds what items are on TMDB, asking Shoko for each thing once.
struct Finder<'a> {
    state: &'a AppState,
    shoko: &'a ShokoClient,
    shows: Shows,
    anime: HashMap<i64, Where>,
    /// The TMDB episode each AniDB episode is linked to.
    links: HashMap<i64, i64>,
}

impl<'a> Finder<'a> {
    fn new(state: &'a AppState, shoko: &'a ShokoClient) -> Self {
        Self { state, shoko, shows: Shows::new(), anime: HashMap::new(), links: HashMap::new() }
    }

    async fn anime(&mut self, aid: i64) -> Result<Where, ApiError> {
        if let Some(known) = self.anime.get(&aid) {
            return Ok(*known);
        }
        let mut place = Where::default();
        if let Some(series) = self.state.store.anime(aid).await?.and_then(|anime| anime.shoko_series_id) {
            let found = episodes_season(self.state, self.shoko, aid, series, &mut self.shows).await?;
            for link in self.shoko.series_tmdb_episode_links(series).await.map_err(shoko_problem)? {
                if link.episode > 0 {
                    self.links.entry(link.anidb_episode).or_insert(link.episode);
                }
            }
            let by_hand = self.state.store.anime_tmdb_season(aid).await?;
            let by_hand = by_hand.filter(|(show, _)| found.is_none_or(|found| found.show == *show));
            if let Some((show, season)) = by_hand.or(found.map(|found| (found.show, found.season))) {
                let unsure = by_hand.is_none() && !found.is_some_and(|found| found.is_certain());
                place = Where { show: Some(show), season: Some(season), unsure, ..place };
            } else if let [film] = self.shoko.series_tmdb_movies(series).await.map_err(shoko_problem)?.as_slice() {
                place.movie = Some(film.id);
            }
        }
        self.anime.insert(aid, place);
        Ok(place)
    }

    /// A show, season, film or collection of the page.
    async fn item(&mut self, row: &Value) -> Result<Where, ApiError> {
        let id = &row["entry"]["id"];
        let number = id.as_i64().or_else(|| id.as_str()?.parse().ok());
        let none = Where::default();
        Ok(match (row["entry"]["kind"].as_str(), number) {
            (Some("tmdbShow"), show) => Where { show, ..none },
            (Some("tmdbMovie"), movie) => Where { movie, ..none },
            (Some("tmdbCollection"), collection) => Where { collection, ..none },
            (Some("tmdbSeason"), _) => {
                let season = self.shoko.tmdb_season(id.as_str().unwrap_or_default()).await.map_err(shoko_problem)?;
                season.map_or(none, |season| Where { show: Some(season.show_id), season: Some(season.number), ..none })
            }
            (Some("shokoEpisode"), Some(id)) if row["kind"] == "movie" => {
                let films = self.shoko.episode_tmdb_movies(id).await.map_err(shoko_problem)?;
                Where { movie: films.first().map(|film| film.id), ..none }
            }
            _ => match row["about"].as_i64() {
                Some(aid) => self.anime(aid).await?,
                None => none,
            },
        })
    }

    /// An episode of the page, by its own link. Its anime was asked about before.
    async fn episode(&mut self, row: &Value) -> Result<Option<Of>, ApiError> {
        let Some(id) = row["entry"]["id"].as_i64() else { return Ok(None) };
        let tmdb = match row["entry"]["kind"].as_str() {
            Some("tmdbEpisode") => Some(id),
            Some("shokoEpisode") => {
                if let Some(aid) = row["about"].as_i64() {
                    self.anime(aid).await?;
                }
                let eid = match self.state.store.episode_by_shoko_episode(id).await? {
                    Some(eid) => Some(eid),
                    None => self.shoko.episode_anidb_id(id).await.map_err(shoko_problem)?,
                };
                eid.and_then(|eid| self.links.get(&eid).copied())
            }
            _ => None,
        };
        let Some(tmdb) = tmdb else { return Ok(None) };
        let known = |shows: &HashMap<i64, HashMap<i64, (i64, i64)>>| {
            shows.iter().find_map(|(show, episodes)| episodes.get(&tmdb).map(|(season, number)| (*show, *season, *number)))
        };
        let mut found = known(&self.shows);
        if found.is_none()
            && let Some(episode) = self.shoko.tmdb_episode(tmdb).await.map_err(shoko_problem)?
        {
            // Its whole show, as the rest of the season is asked for next.
            let listed = self.shoko.tmdb_show_episodes(episode.show_id).await.map_err(shoko_problem)?;
            let places = listed.into_iter().map(|episode| (episode.id, (episode.season_number, episode.episode_number))).collect();
            self.shows.insert(episode.show_id, places);
            found = known(&self.shows);
        }
        Ok(found.map(|(show, season, number)| Of::Episode { show, season, number }))
    }
}

fn list<'a>(value: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> + use<'a> {
    value[name].as_array().into_iter().flatten()
}

/// The numbered seasons of a show that are the franchise's.
fn seasons(show: &Value) -> impl Iterator<Item = &Value> {
    list(show, "seasons").filter(|season| season["number"].as_i64().is_some_and(|number| number > 0) && season["otherFranchise"] != true)
}

/// A picture that may go on an item: which of a set's fit, the best first.
struct Want<'a> {
    row: &'a Value,
    slot: Slot,
    of: Vec<Of>,
    unsure: bool,
}

/// What each item of the page could take from a set.
async fn wants<'a>(finder: &mut Finder<'_>, page: &'a Value) -> Result<Vec<Want<'a>>, ApiError> {
    let mut wants = Vec::new();
    // The TMDB show of each entry a show has, for the collection that shares it.
    let mut of_entry: Vec<(&Value, i64)> = Vec::new();
    for show in list(page, "shows") {
        let place = finder.item(show).await?;
        if let Some(id) = place.show {
            of_entry.push((&show["entry"], id));
            let whole = Of::Show(id);
            // A show that is one anime, and a later season on TMDB, is best shown by that season.
            let alone = seasons(show).count() == 1;
            let season = place.season.filter(|number| alone && *number > 1).map(|number| Of::Season { show: id, number });
            let of = |best: Option<Of>| best.into_iter().chain([whole]).collect::<Vec<_>>();
            for slot in [Slot::Primary, Slot::Backdrop] {
                wants.push(Want { row: show, slot, of: of(season), unsure: season.is_some() && place.unsure });
            }
            for slot in [Slot::Logo, Slot::Thumb] {
                wants.push(Want { row: show, slot, of: of(None), unsure: false });
            }
        }
        for season in list(show, "seasons").filter(|season| season["otherFranchise"] != true) {
            let special = season["number"] == 0;
            let at = if special { Where { season: Some(0), unsure: false, ..place } } else { finder.item(season).await? };
            if let (Some(show), Some(number)) = (at.show, at.season) {
                for slot in [Slot::Primary, Slot::Backdrop] {
                    wants.push(Want { row: season, slot, of: vec![Of::Season { show, number }], unsure: at.unsure });
                }
            }
            for episode in list(season, "stills") {
                if let Some(of) = finder.episode(episode).await? {
                    wants.push(Want { row: episode, slot: Slot::Still, of: vec![of], unsure: false });
                }
            }
        }
    }
    const FILM: [Slot; 4] = [Slot::Primary, Slot::Backdrop, Slot::Logo, Slot::Thumb];
    for film in list(page, "movies") {
        if let Some(id) = finder.item(film).await?.movie {
            wants.extend(FILM.map(|slot| Want { row: film, slot, of: vec![Of::Movie(id)], unsure: false }));
        }
    }
    for collection in list(page, "collections") {
        let of = match finder.item(collection).await?.collection {
            Some(id) => Of::Collection(id),
            None => match of_entry.iter().find(|(entry, _)| !entry.is_null() && **entry == collection["entry"]) {
                Some((_, show)) => Of::Show(*show),
                None => continue,
            },
        };
        wants.extend(FILM.map(|slot| Want { row: collection, slot, of: vec![of], unsure: false }));
    }
    Ok(wants)
}

fn fits(slot: Slot, kind: Kind) -> bool {
    matches!(
        (slot, kind),
        (Slot::Primary, Kind::Poster)
            | (Slot::Backdrop, Kind::Backdrop)
            | (Slot::Logo, Kind::Logo)
            | (Slot::Thumb, Kind::Thumb)
            | (Slot::Still, Kind::Still)
    )
}

/// A picture of a set and the item it goes on.
struct Pick<'a> {
    row: &'a Value,
    slot: Slot,
    image: &'a Image,
    /// For this item alone: others share its entry and get another, or none can share it.
    own: bool,
    unsure: bool,
    /// Every item it shows on.
    on: Vec<&'a str>,
}

fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap_or_default()
}

/// Which of the set's pictures go where. One picture for each entry, and pictures of their own for the items that would
/// otherwise get another's.
fn plan<'a>(page: &'a Value, wants: &[Want<'a>], set: &'a Set) -> Vec<Pick<'a>> {
    let image = |want: &Want| {
        let of = |of: &Of| set.pictures.iter().find(|(known, image)| known == of && fits(want.slot, image.kind));
        want.of.iter().find_map(of).map(|(_, image)| image)
    };
    let same = |a: &Value, b: &Value| a["place"]["kind"] == b["place"]["kind"] && a["place"]["main"] == b["place"]["main"];
    let mut picks: Vec<Pick> = Vec::new();
    // The picture each entry gets, and the item it is chosen on.
    let mut shared: HashMap<(String, Slot), usize> = HashMap::new();
    let has_slot = |row: &Value, slot: Slot| list(row, "slots").any(|name| name == slot.name());
    let mut found: Vec<(&Want, &Image)> = wants
        .iter()
        .filter(|want| has_slot(want.row, want.slot) && !want.row["entry"].is_null())
        .filter_map(|want| Some((want, image(want)?)))
        .collect();
    // A season's picture is the one its entry should keep; the show over it can have its own.
    found.sort_by_key(|(want, _)| !(want.row["kind"] == "season" && want.row["number"] != 0));
    for (want, image) in found {
        let (row, slot) = (want.row, want.slot);
        let mut own = !slot.shared() || !row["own"][slot.name()].is_null();
        let entry = (row["entry"].to_string(), slot);
        if !own {
            match shared.get(&entry) {
                Some(at) if picks[*at].image.id == image.id => continue,
                Some(_) => own = true,
                None => {
                    shared.insert(entry, picks.len());
                }
            }
        }
        if own && row["place"]["main"].is_null() {
            continue;
        }
        // The same thing in another library has the same picture of its own.
        if own && picks.iter().any(|pick| pick.own && pick.slot == slot && same(pick.row, row)) {
            continue;
        }
        picks.push(Pick { row, slot, image, own, unsure: want.unsure, on: vec![] });
    }
    let owners: Vec<(&Value, Slot)> = picks.iter().filter(|pick| pick.own).map(|pick| (pick.row, pick.slot)).collect();
    for pick in &mut picks {
        let slot = pick.slot;
        let gets_own = |row: &Value| owners.iter().any(|(owner, of)| *of == slot && same(owner, row));
        let on = change::rows(page).filter(|row| has_slot(row, slot)).filter(|row| match pick.own {
            true => same(row, pick.row),
            false => row["entry"] == pick.row["entry"] && row["own"][slot.name()].is_null() && !gets_own(row),
        });
        pick.on = on.map(id).collect();
    }
    // Own ones first: choosing the shared one then leaves them alone.
    picks.sort_by_key(|pick| !pick.own);
    picks
}

async fn mediux(state: &AppState) -> Result<ArtworkClient, ApiError> {
    let client = artwork_sources::client(state).await?;
    match client.access().has(Source::Mediux) {
        true => Ok(client),
        false => Err(ApiError::bad_request("MediUX is off. Turn it on in Settings > General > Artwork")),
    }
}

fn site_problem(error: SourceError) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, error.to_string())
}

/// `GET /api/v3/series/{id}/artwork/sets`: MediUX's sets with a picture for something of the franchise. The sites' lists of
/// a title's pictures name each one's set, so what a set holds is known without asking for every set.
pub async fn sets(State(state): State<AppState>, Path(franchise_id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let client = mediux(&state).await?;
    let shoko = change::shoko(&state)?;
    let page = change::page(&state, franchise_id).await?;
    let mut finder = Finder::new(&state, &shoko);
    let wants = wants(&mut finder, &page).await?;
    let wanted: HashSet<Of> = wants.iter().flat_map(|want| want.of.iter().copied()).collect();
    let mut titles: Vec<Title> = Vec::new();
    let mut lists: BTreeSet<(SetKind, i64)> = BTreeSet::new();
    let shows: BTreeSet<i64> = wanted
        .iter()
        .filter_map(|of| match of {
            Of::Show(show) | Of::Season { show, .. } | Of::Episode { show, .. } => Some(*show),
            _ => None,
        })
        .collect();
    for show in shows {
        titles.push(Title::Show { tmdb: show, tvdb: None });
        lists.insert((SetKind::Show, show));
        let ours: BTreeSet<i64> = wanted
            .iter()
            .filter_map(|of| match of {
                Of::Season { show: of, number } | Of::Episode { show: of, season: number, .. } if *of == show => Some(*number),
                _ => None,
            })
            .collect();
        for season in shoko.tmdb_show_seasons(show).await.map_err(shoko_problem)? {
            if let Some(id) = season.id.parse().ok().filter(|_| ours.contains(&season.number)) {
                titles.push(Title::Season { show, number: season.number, id });
            }
        }
    }
    for of in wanted.iter().collect::<Vec<_>>() {
        match of {
            Of::Movie(id) => {
                titles.push(Title::Movie(*id));
                lists.insert((SetKind::Movie, *id));
            }
            Of::Collection(id) => {
                titles.push(Title::Collection(*id));
                lists.insert((SetKind::Collection, *id));
            }
            _ => {}
        }
    }

    // What of ours each set has.
    #[derive(Default)]
    struct Holds {
        posters: usize,
        cards: usize,
        backdrops: usize,
        logos: usize,
        thumbs: usize,
        cover: Option<Image>,
        creator: Option<String>,
    }
    let mut holds: BTreeMap<(SetKind, i64), Holds> = BTreeMap::new();
    for title in &titles {
        for image in state.artwork_sources.images(&client, Source::Mediux, title).await.map_err(site_problem)?.iter() {
            let of = match title {
                Title::Show { tmdb, .. } => Of::Show(*tmdb),
                Title::Season { show, number, .. } => match image.episode {
                    Some(episode) => Of::Episode { show: *show, season: *number, number: episode },
                    None => Of::Season { show: *show, number: *number },
                },
                Title::Movie(id) => Of::Movie(*id),
                Title::Collection(id) => Of::Collection(*id),
                Title::Episode { .. } => continue,
            };
            let Some(set) = image.set.filter(|_| wanted.contains(&of)) else { continue };
            let holds = holds.entry(set).or_default();
            match image.kind {
                Kind::Poster => holds.posters += 1,
                Kind::Still => holds.cards += 1,
                Kind::Backdrop => holds.backdrops += 1,
                Kind::Logo => holds.logos += 1,
                Kind::Thumb => holds.thumbs += 1,
                _ => continue,
            }
            let better = holds.cover.as_ref().is_none_or(|cover| cover.kind != Kind::Poster && image.kind == Kind::Poster);
            if better {
                holds.cover = Some(image.clone());
            }
            holds.creator = holds.creator.take().or_else(|| image.creator.clone());
        }
    }
    let mut infos = HashMap::new();
    for (kind, title) in lists {
        for info in state.artwork_sources.set_list(&client, kind, title).await.map_err(site_problem)?.iter() {
            infos.insert((kind, info.id), info.clone());
        }
    }
    let mut found: Vec<Value> = holds
        .into_iter()
        .map(|((kind, id), holds)| {
            let info = infos.get(&(kind, id));
            json!({
                "kind": kind.name(),
                "id": id,
                "title": info.map(|info| &info.title),
                "creator": info.map(|info| &info.creator).or(holds.creator.as_ref()),
                "language": info.and_then(|info| info.language.as_ref()),
                "downloads": info.map(|info| info.downloads),
                "updated": info.map(|info| &info.updated),
                "posters": holds.posters,
                "titleCards": holds.cards,
                "backdrops": holds.backdrops,
                "logos": holds.logos,
                "thumbs": holds.thumbs,
                "cover": holds.cover.map(|image| json!({ "url": preview(&image), "wide": image.kind != Kind::Poster })),
            })
        })
        .collect();
    found.sort_by_key(|set| std::cmp::Reverse(set["downloads"].as_i64()));
    let episodes = wants.iter().filter(|want| want.slot == Slot::Still).flat_map(|want| &want.of).collect::<HashSet<_>>().len();
    Ok(Json(json!({ "sets": found, "matched": !wanted.is_empty(), "episodes": episodes })))
}

fn preview(image: &Image) -> String {
    format!("/MediaCover/source/{}/{}", Source::Mediux.key(), image.id)
}

/// Reads a set, and a franchise's page to put it on.
async fn read_set(state: &AppState, kind: &str, id: i64) -> Result<std::sync::Arc<Option<Set>>, ApiError> {
    let kind = SetKind::parse(kind).ok_or_else(ApiError::not_found)?;
    let client = mediux(state).await?;
    let set = state.artwork_sources.set(&client, kind, id).await.map_err(site_problem)?;
    if set.is_none() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "MediUX no longer has this set"));
    }
    Ok(set)
}

/// `GET /api/v3/series/{id}/artwork/sets/{kind}/{set}`: where each of a set's pictures would go, beside what is there now.
/// `picked`: the picture there was chosen by itself, so the set's starts unticked.
pub async fn preview_set(
    State(state): State<AppState>,
    Path((franchise_id, kind, set_id)): Path<(i64, String, i64)>,
) -> Result<Json<Value>, ApiError> {
    let set = read_set(&state, &kind, set_id).await?;
    let set = set.as_ref().as_ref().ok_or_else(ApiError::not_found)?;
    let shoko = change::shoko(&state)?;
    let page = change::page(&state, franchise_id).await?;
    let wants = wants(&mut Finder::new(&state, &shoko), &page).await?;
    let single: HashSet<i64> = state.store.own_artwork().await?.iter().filter(|own| own.batch.is_none()).map(|own| own.id).collect();
    let by_entry: HashSet<(String, String, String)> = state.store.picked_artwork().await?.into_iter().collect();
    let picks: Vec<Value> = plan(&page, &wants, set)
        .iter()
        .map(|pick| {
            let slot = pick.slot.name();
            let entry = &pick.row["entry"];
            let entry_id = entry["id"].as_str().map_or_else(|| entry["id"].to_string(), str::to_string);
            let picked = pick.row["own"][slot]["change"].as_i64().is_some_and(|id| single.contains(&id))
                || !pick.own && by_entry.contains(&(entry["kind"].as_str().unwrap_or_default().into(), entry_id, slot.into()));
            json!({
                "itemId": id(pick.row),
                "slot": slot,
                "own": pick.own,
                "url": preview(pick.image),
                "width": pick.image.width,
                "height": pick.image.height,
                "picked": picked,
                "unsure": pick.unsure,
                "on": pick.on,
            })
        })
        .collect();
    Ok(Json(json!({
        "title": set.info.title,
        "creator": set.info.creator,
        "description": set.description,
        "language": set.info.language,
        "pictures": set.pictures.len(),
        "picks": picks,
    })))
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
struct Ticked {
    item_id: String,
    slot: Slot,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Order {
    series_id: i64,
    set_kind: String,
    set_id: i64,
    picks: HashSet<Ticked>,
}

fn plural(count: usize) -> String {
    format!("{count} picture{}", if count == 1 { "" } else { "s" })
}

async fn apply(state: &AppState, payload: &Value) -> JobResult {
    let fail = |error: ApiError| JobError::Fail(error.message());
    let store = |error: sonoko_store::StoreError| JobError::Fail(error.to_string());
    let order: Order = serde_json::from_value(payload.clone()).map_err(|error| JobError::Fail(error.to_string()))?;
    let set = read_set(state, &order.set_kind, order.set_id).await.map_err(fail)?;
    let Some(set) = set.as_ref() else { return Err(JobError::Fail("MediUX no longer has this set".into())) };
    let shoko = change::shoko(state).map_err(fail)?;
    let client = mediux(state).await.map_err(fail)?;
    let page = change::page(state, order.series_id).await.map_err(fail)?;
    let wants = wants(&mut Finder::new(state, &shoko), &page).await.map_err(fail)?;
    let mut picks = plan(&page, &wants, set);
    picks.retain(|pick| order.picks.contains(&Ticked { item_id: id(pick.row).into(), slot: pick.slot }));
    if picks.is_empty() {
        return Err(JobError::Fail("None of the ticked pictures can be placed any more. Open the set again".into()));
    }

    let label = format!("{} by {}", set.info.title, set.info.creator);
    let source = format!("MediUX ({})", set.info.creator);
    let batch = state.store.add_artwork_batch(&label, &source, &order.set_kind, order.set_id).await.map_err(store)?;
    let (total, mut done, mut failed) = (picks.len(), 0, Vec::new());
    let mut stopped = None;
    for pick in &picks {
        let name = pick.row["name"].as_str().unwrap_or_default();
        let result = match client.fetch(Source::Mediux, &pick.image.url).await {
            Ok((bytes, _)) => {
                let place = Place { item_id: id(pick.row).into(), slot: pick.slot, own: pick.own };
                // Read again: the ones before may have given items pictures of their own.
                match change::page(state, order.series_id).await.and_then(|page| change::subject(&page, &place.item_id, place.slot)) {
                    Ok(subject) => change::bring(state, order.series_id, subject, &place, bytes, source.clone(), Some(batch)).await,
                    Err(error) => Err(error),
                }
            }
            Err(error) => {
                if matches!(error, SourceError::Slower { .. } | SourceError::Transport { .. }) {
                    stopped = Some(error.to_string());
                    break;
                }
                Err(site_problem(error))
            }
        };
        match result {
            Ok(_) => done += 1,
            Err(error) => {
                tracing::warn!(error = error.message(), item = id(pick.row), "could not apply a set's picture");
                failed.push(format!("the {} of {name}", pick.slot.label()));
                // The first refusal is the key's or the server's: the rest would go the same way.
                if done == 0 {
                    stopped = Some(error.message());
                    break;
                }
            }
        }
    }
    state.artwork.forget();
    if done == 0 {
        state.store.delete_artwork_batch(batch).await.map_err(store)?;
        return Err(JobError::Fail(stopped.unwrap_or_else(|| "None of the pictures could be applied".into())));
    }
    let data = json!({ "releaseTitle": label, "items": plural(done), "source": "MediUX", "failed": total - done });
    state.store.record_history("artworkChanged", Some(order.series_id), None, &data.to_string()).await.map_err(store)?;
    if let Some(stopped) = stopped {
        return Err(JobError::Fail(format!("Applied {done} of {}, then stopped: {stopped}", plural(total))));
    }
    if !failed.is_empty() {
        return Err(JobError::Fail(format!("Applied {done} of {}. Not {}", plural(total), failed.join(", "))));
    }
    Ok(format!("Applied {} from {label}", plural(done)))
}

/// Puts back what a set replaced, but for the pictures something newer replaced since.
async fn undo(state: &AppState, payload: &Value) -> JobResult {
    let store = |error: sonoko_store::StoreError| JobError::Fail(error.to_string());
    let batch = payload["batchId"].as_i64().ok_or_else(|| JobError::Fail("UndoArtworkSet needs batchId".into()))?;
    let label = state.store.artwork_batch_label(batch).await.map_err(store)?;
    let label = label.ok_or_else(|| JobError::Fail("Sonoko no longer knows that set".into()))?;
    let (mut done, mut left, mut franchise) = (0, Vec::new(), None);
    for id in state.store.artwork_batch_standing(batch).await.map_err(store)? {
        if franchise.is_none() {
            franchise = state.store.artwork_change(id).await.map_err(store)?.map(|change| change.franchise_id);
        }
        match change::undo(State(state.clone()), Path(id)).await {
            Ok(_) => done += 1,
            Err(error) => left.push(error.message()),
        }
    }
    state.artwork.forget();
    if done > 0 {
        let data = json!({ "releaseTitle": label, "items": plural(done), "source": "MediUX", "failed": left.len() });
        let franchise = franchise.filter(|id| *id > 0);
        state.store.record_history("artworkUndone", franchise, None, &data.to_string()).await.map_err(store)?;
    }
    match left.first() {
        None => Ok(format!("Put back {} from before {label}", plural(done))),
        Some(why) => Err(JobError::Fail(format!("Put back {}. {} left as they are: {why}", plural(done), left.len()))),
    }
}

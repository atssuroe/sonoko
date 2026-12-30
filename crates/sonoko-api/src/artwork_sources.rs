//! Pictures from other sites for the Artwork page (`docs/artwork.md`, phase 4): TMDB, fanart.tv, MediUX and TheTVDB.
//!
//! They know shows, seasons and films by TMDB's (or TVDB's) IDs, which Shoko supplies. An anime is the TMDB season most of
//! its episodes are linked to; where fewer than 60% agree the match is uncertain, which the page says, and it can be set
//! by hand. Nothing here chooses a picture: that takes someone pressing one.
//!
//! Each site is asked one thing at a time, its answers are kept for six hours, and a site that asks for a pause gets it.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_artwork::{Access, Answer, ArtworkClient, Image, Kind, Set, SetInfo, SetKind, Sites, Source, SourceError, Title, TvdbSession};
use sonoko_decision::artwork::{SeasonMatch, match_season};
use sonoko_shoko::{ShokoClient, ShokoError};

use crate::artwork_change::{self as change, Place, Slot, Subject, shoko_problem};
use crate::{ApiError, AppState};

const KEEP: Duration = Duration::from_secs(6 * 60 * 60);

struct Known<T> {
    at: Instant,
    etag: Option<String>,
    found: Arc<T>,
}

type Kept<K, T> = Mutex<HashMap<K, Known<T>>>;

#[derive(Default)]
struct Site {
    /// Held while the site is asked, so it is asked one thing at a time.
    asking: tokio::sync::Mutex<()>,
    known: Kept<Title, Vec<Image>>,
    paused_until: Mutex<Option<Instant>>,
}

/// Where the sites are, and what they answered.
#[derive(Clone, Default)]
pub struct SourcesState {
    sites: Sites,
    kept: Arc<[Site; 4]>,
    /// MediUX's sets of each title, and the sets looked at.
    set_lists: Arc<Kept<(SetKind, i64), Vec<SetInfo>>>,
    sets: Arc<Kept<(SetKind, i64), Option<Set>>>,
    tvdb: TvdbSession,
    /// The TVDB ID TMDB has for a show Shoko knows none of.
    tvdb_ids: Arc<Kept<i64, Option<i64>>>,
}

impl SourcesState {
    /// The sites at other addresses (tests point them at a stand-in).
    pub fn new(sites: Sites) -> Self {
        Self { sites, ..Default::default() }
    }

    fn site(&self, source: Source) -> &Site {
        &self.kept[source as usize]
    }

    /// Forgets what was answered, for changed keys.
    fn forget(&self) {
        self.tvdb_ids.lock().unwrap_or_else(PoisonError::into_inner).clear();
        for site in self.kept.iter() {
            site.known.lock().unwrap_or_else(PoisonError::into_inner).clear();
            *site.paused_until.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// Forgets the sets looked at, to ask MediUX for them again.
    pub(crate) fn forget_sets(&self) {
        self.sets.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// Asks a site for something, unless its answer is recent or it asked for a pause.
    async fn ask<K: Eq + Hash + Clone, T>(
        &self,
        source: Source,
        kept: &Kept<K, T>,
        key: &K,
        ask: impl AsyncFnOnce(Option<&str>) -> Result<Answer<T>, SourceError>,
    ) -> Result<Arc<T>, SourceError> {
        let site = self.site(source);
        let _one = site.asking.lock().await;
        let etag = {
            let known = kept.lock().unwrap_or_else(PoisonError::into_inner);
            match known.get(key) {
                Some(known) if known.at.elapsed() < KEEP => return Ok(known.found.clone()),
                known => known.and_then(|known| known.etag.clone()),
            }
        };
        let left =
            site.paused_until.lock().unwrap_or_else(PoisonError::into_inner).and_then(|until| until.checked_duration_since(Instant::now()));
        if let Some(wait) = left {
            return Err(SourceError::Slower { site: source.name(), wait });
        }
        let answer = ask(etag.as_deref()).await;
        if let Err(SourceError::Slower { wait, .. }) = &answer {
            *site.paused_until.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + *wait);
        }
        let mut known = kept.lock().unwrap_or_else(PoisonError::into_inner);
        match answer? {
            Answer::Found { found, etag } => {
                let found = Arc::new(found);
                known.insert(key.clone(), Known { at: Instant::now(), etag, found: found.clone() });
                Ok(found)
            }
            Answer::Unchanged => {
                let known = known.get_mut(key).ok_or(SourceError::Status { site: source.name(), status: 304 })?;
                known.at = Instant::now();
                Ok(known.found.clone())
            }
        }
    }

    pub(crate) async fn images(&self, client: &ArtworkClient, source: Source, title: &Title) -> Result<Arc<Vec<Image>>, SourceError> {
        self.ask(source, &self.site(source).known, title, async |etag| client.images(source, title, etag).await).await
    }

    async fn tvdb_id(&self, client: &ArtworkClient, tmdb: i64) -> Result<Option<i64>, SourceError> {
        let ask = async |etag: Option<&str>| client.tvdb_id(tmdb, etag).await;
        self.ask(Source::Tmdb, &self.tvdb_ids, &tmdb, ask).await.map(|id| *id)
    }

    pub(crate) async fn set_list(&self, client: &ArtworkClient, kind: SetKind, tmdb: i64) -> Result<Arc<Vec<SetInfo>>, SourceError> {
        self.ask(Source::Mediux, &self.set_lists, &(kind, tmdb), async |etag| client.sets(kind, tmdb, etag).await).await
    }

    pub(crate) async fn set(&self, client: &ArtworkClient, kind: SetKind, id: i64) -> Result<Arc<Option<Set>>, SourceError> {
        self.ask(Source::Mediux, &self.sets, &(kind, id), async |etag| client.set(kind, id, etag).await).await
    }

    /// An image a site answered with, by its ID.
    fn known_image(&self, source: Source, id: &str) -> Option<Image> {
        let known = self.site(source).known.lock().unwrap_or_else(PoisonError::into_inner);
        let listed = known.values().find_map(|known| known.found.iter().find(|image| image.id == id).cloned());
        let in_sets = || {
            let sets = self.sets.lock().unwrap_or_else(PoisonError::into_inner);
            let mut pictures = sets.values().filter_map(|known| known.found.as_ref().as_ref()).flat_map(|set| &set.pictures);
            pictures.find(|(_, image)| image.id == id).map(|(_, image)| image.clone())
        };
        listed.or_else(|| if source == Source::Mediux { in_sets() } else { None })
    }
}

pub(crate) async fn client(state: &AppState) -> Result<ArtworkClient, ApiError> {
    let secret = |key: &'static str| crate::app::section_secret(state, "artwork", key);
    let access = Access {
        tmdb_token: secret("tmdbToken").await?,
        fanart_key: secret("fanartKey").await?,
        fanart_personal_key: secret("fanartPersonalKey").await?,
        mediux: crate::app::stored_section(state, "artwork").await?["mediux"] == true,
        tvdb_key: secret("tvdbKey").await?,
        tvdb_pin: secret("tvdbPin").await?,
    };
    Ok(ArtworkClient::new(state.artwork_sources.sites.clone(), access, state.artwork_sources.tvdb.clone()))
}

/// What the sites are asked for, for an item, and how sure the season is.
#[derive(Default)]
pub(crate) struct Wanted {
    pub(crate) titles: Vec<Title>,
    /// For the page: the anime, its season, and the seasons it could be.
    pub(crate) season: Option<Value>,
}

/// The season and number of each episode of the TMDB shows read so far: a franchise's anime are mostly of one.
pub(crate) type Shows = HashMap<i64, HashMap<i64, (i64, i64)>>;

pub(crate) async fn wanted(state: &AppState, shoko: &ShokoClient, subject: &Subject, slot: Slot) -> Result<Wanted, ApiError> {
    let number = || subject.id.parse::<i64>().ok();
    let only = |titles: Vec<Title>| Ok(Wanted { titles, season: None });
    if slot == Slot::Still && subject.kind != "tmdbMovie" {
        return only(still_titles(shoko, &subject.kind, &subject.id).await.map_err(shoko_problem)?);
    }
    match subject.kind.as_str() {
        "tmdbMovie" => return only(number().map(Title::Movie).into_iter().collect()),
        "tmdbCollection" => return only(number().map(Title::Collection).into_iter().collect()),
        "tmdbShow" => {
            let show = match number() {
                Some(id) => shoko.tmdb_show(id).await.map_err(shoko_problem)?,
                None => None,
            };
            return only(show.map(|show| Title::Show { tmdb: show.id, tvdb: show.tvdb_id }).into_iter().collect());
        }
        "tmdbSeason" => {
            // A season of another ordering than TMDB's own has a longer ID, which the sites don't know.
            let Some((id, season)) = number().zip(shoko.tmdb_season(&subject.id).await.map_err(shoko_problem)?) else {
                return only(vec![]);
            };
            let show = shoko.tmdb_show(season.show_id).await.map_err(shoko_problem)?;
            let mut titles = vec![Title::Season { show: season.show_id, number: season.number, id }];
            titles.extend(show.map(|show| Title::Show { tmdb: show.id, tvdb: show.tvdb_id }));
            return only(titles);
        }
        "shokoEpisode" => {
            let films = match number() {
                Some(id) => shoko.episode_tmdb_movies(id).await.map_err(shoko_problem)?,
                None => vec![],
            };
            if !films.is_empty() {
                return only(films.into_iter().map(|film| Title::Movie(film.id)).collect());
            }
        }
        _ => {}
    }

    // A Shoko series, by its anime.
    let Some(aid) = subject.row["about"].as_i64() else { return Ok(Wanted::default()) };
    let Some(series) = state.store.anime(aid).await?.and_then(|anime| anime.shoko_series_id) else { return Ok(Wanted::default()) };
    let mut shows = Shows::new();
    let by_hand = state.store.anime_tmdb_season(aid).await?;
    let found = episodes_season(state, shoko, aid, series, &mut shows).await?;
    // A show linked anew since the season was set makes that worthless.
    let by_hand = by_hand.filter(|(show, _)| found.is_none_or(|found| found.show == *show));
    let place = by_hand.or(found.map(|found| (found.show, found.season)));
    let Some((show, season)) = place else {
        let films = shoko.series_tmdb_movies(series).await.map_err(shoko_problem)?;
        return only(films.into_iter().map(|film| Title::Movie(film.id)).collect());
    };
    let Some(show) = shoko.tmdb_show(show).await.map_err(shoko_problem)? else { return Ok(Wanted::default()) };
    let seasons = shoko.tmdb_show_seasons(show.id).await.map_err(shoko_problem)?;
    let mut titles = Vec::new();
    if let Some(id) = seasons.iter().find(|known| known.number == season).and_then(|known| known.id.parse().ok()) {
        titles.push(Title::Season { show: show.id, number: season, id });
    }
    titles.push(Title::Show { tmdb: show.id, tvdb: show.tvdb_id });
    let info = json!({
        "aid": aid,
        "show": show.title,
        "number": season,
        "byHand": by_hand.is_some(),
        "certain": by_hand.is_some() || found.is_some_and(|found| found.is_certain()),
        "agreement": found.filter(|found| found.season == season).map(|found| (found.agreement * 100.0).round()),
        "seasons": seasons.iter().map(|season| json!({ "number": season.number, "title": season.title })).collect::<Vec<_>>(),
        "others": others_in(state, shoko, aid, (show.id, season), &mut shows).await?,
    });
    Ok(Wanted { titles, season: Some(info) })
}

/// What the sites know an episode by: itself on TMDB, its season on MediUX. A Shoko or a TMDB episode.
pub(crate) async fn still_titles(shoko: &ShokoClient, kind: &str, id: &str) -> Result<Vec<Title>, ShokoError> {
    let Ok(id) = id.parse::<i64>() else { return Ok(vec![]) };
    let linked = match kind {
        "shokoEpisode" => shoko.episode_tmdb_episodes(id).await?.into_iter().map(|episode| episode.id).collect(),
        _ => vec![id],
    };
    let mut titles = Vec::new();
    for id in linked {
        // Asked for by itself, as the list goes by the order preferred in Shoko.
        let Some(episode) = shoko.tmdb_episode(id).await? else { continue };
        let (show, season, number) = (episode.show_id, episode.season_number, episode.episode_number);
        titles.push(Title::Episode { show, season, number });
        titles.extend(episode.season_id.parse().ok().map(|id| Title::Season { show, number: season, id }));
    }
    if titles.is_empty() && kind == "shokoEpisode" {
        titles.extend(shoko.episode_tmdb_movies(id).await?.into_iter().map(|film| Title::Movie(film.id)));
    }
    Ok(titles)
}

/// The TMDB season most of an anime's regular episodes are linked to.
pub(crate) async fn episodes_season(
    state: &AppState,
    shoko: &ShokoClient,
    aid: i64,
    series: i64,
    shows: &mut Shows,
) -> Result<Option<SeasonMatch>, ApiError> {
    let links = shoko.series_tmdb_episode_links(series).await.map_err(shoko_problem)?;
    let linked: HashSet<i64> = links.iter().filter(|link| link.episode > 0 && link.show > 0).map(|link| link.show).collect();
    for show in linked.into_iter().filter(|show| !shows.contains_key(show)).collect::<Vec<_>>() {
        let episodes = shoko.tmdb_show_episodes(show).await.map_err(shoko_problem)?;
        shows.insert(show, episodes.into_iter().map(|episode| (episode.id, (episode.season_number, episode.episode_number))).collect());
    }
    let regular: HashSet<i64> =
        state.store.episodes_of(aid).await?.into_iter().filter(|episode| episode.ep_type == 1).map(|episode| episode.eid).collect();
    let mut places: HashMap<i64, Option<(i64, i64)>> = HashMap::new();
    for link in links.iter().filter(|link| regular.is_empty() || regular.contains(&link.anidb_episode)) {
        let place = places.entry(link.anidb_episode).or_default();
        *place = place.or_else(|| Some((link.show, shows.get(&link.show)?.get(&link.episode)?.0)));
    }
    Ok(match_season(&places.into_values().collect::<Vec<_>>()))
}

/// The franchise's other anime in the same TMDB season: its poster is offered to each of them.
async fn others_in(
    state: &AppState,
    shoko: &ShokoClient,
    aid: i64,
    season: (i64, i64),
    shows: &mut Shows,
) -> Result<Vec<String>, ApiError> {
    let mut others = Vec::new();
    let franchise = state.store.all_entries().await?;
    let Some(own) = franchise.iter().find(|entry| entry.aid == aid).map(|entry| entry.franchise_id) else { return Ok(others) };
    for entry in franchise.iter().filter(|entry| entry.franchise_id == own && entry.aid != aid) {
        let Some(anime) = state.store.anime(entry.aid).await? else { continue };
        let Some(series) = anime.shoko_series_id else { continue };
        let place = match state.store.anime_tmdb_season(entry.aid).await? {
            Some(place) => Some(place),
            None => episodes_season(state, shoko, entry.aid, series, shows).await?.map(|found| (found.show, found.season)),
        };
        if place == Some(season) {
            others.push(anime.main_title);
        }
    }
    Ok(others)
}

/// A site's images for some titles: a season's own first.
pub(crate) async fn offered(
    state: &AppState,
    client: &ArtworkClient,
    source: Source,
    titles: &[Title],
    slot: Slot,
) -> Result<Vec<Image>, SourceError> {
    let fits = |title: &Title, image: &Image| match slot {
        Slot::Primary => image.kind == Kind::Poster,
        Slot::Backdrop => image.kind == Kind::Backdrop,
        Slot::Logo => image.kind == Kind::Logo,
        // TMDB has no thumbs, but backdrops with the title on them, which is what a thumb is.
        Slot::Thumb => image.kind == Kind::Thumb || source == Source::Tmdb && image.kind == Kind::Backdrop && image.language.is_some(),
        Slot::Banner => image.kind == Kind::Banner,
        Slot::Art => image.kind == Kind::ClearArt,
        Slot::Disc => image.kind == Kind::Disc,
        // A film among the episodes has no stills.
        Slot::Still => image.kind == Kind::Still || matches!(title, Title::Movie(_)) && image.kind == Kind::Backdrop,
    };
    // (Season, episode) of the ones asked for.
    let episodes: Vec<(i64, i64)> = titles
        .iter()
        .filter_map(|title| match title {
            Title::Episode { season, number, .. } => Some((*season, *number)),
            _ => None,
        })
        .collect();
    let number = titles.iter().find_map(|title| match title {
        Title::Season { number, .. } => Some(*number),
        _ => None,
    });
    let mut all: Vec<Image> = Vec::new();
    for title in titles {
        // TMDB's list for a season has none of its episodes'.
        if slot == Slot::Still && source == Source::Tmdb && matches!(title, Title::Season { .. }) {
            continue;
        }
        let mut asked = title.clone();
        if let (Title::Show { tmdb, tvdb: tvdb @ None }, Source::Fanart | Source::Tvdb) = (&mut asked, source)
            && client.access().has(Source::Tmdb)
        {
            *tvdb = state.artwork_sources.tvdb_id(client, *tmdb).await?;
        }
        for image in state.artwork_sources.images(client, source, &asked).await?.iter() {
            let other_episode = |number: i64| match title {
                Title::Season { number: season, .. } => !episodes.contains(&(*season, number)),
                _ => true,
            };
            if !fits(title, image)
                || image.episode.is_some_and(other_episode)
                || image.season.is_some() && image.season != number
                || all.iter().any(|known| known.id == image.id)
            {
                continue;
            }
            let mut image = image.clone();
            if let Title::Season { number, .. } = title {
                image.season = Some(*number);
            }
            all.push(image);
        }
    }
    all.sort_by_key(|image| image.season.is_none());
    Ok(all)
}

/// `GET /api/v3/series/{id}/artwork/sources?itemId=&slot=`: what each site has for an item's slot, and the TMDB season the
/// anime was taken for.
pub async fn sources(
    State(state): State<AppState>,
    Path(franchise_id): Path<i64>,
    Query(place): Query<Place>,
) -> Result<Json<Value>, ApiError> {
    let client = client(&state).await?;
    let off = |source: Source| json!({ "source": source.key(), "name": source.name(), "state": "off", "images": [] });
    if !Source::ALL.into_iter().any(|source| client.access().has(source)) {
        return Ok(Json(json!({ "season": null, "matched": true, "sources": Source::ALL.map(off) })));
    }
    let subject = change::subject(&change::page(&state, franchise_id).await?, &place.item_id, place.slot)?;
    let wanted = wanted(&state, &*change::shoko(&state)?, &subject, place.slot).await?;
    let ask = async |source: Source| {
        if !client.access().has(source) {
            return off(source);
        }
        let (status, message, images) = match offered(&state, &client, source, &wanted.titles, place.slot).await {
            Ok(images) => ("ok", None, images),
            Err(error) => {
                tracing::warn!(%error, "could not read artwork");
                ("failed", Some(error.to_string()), vec![])
            }
        };
        let images = images.iter().map(|image| {
            json!({
                "id": image.id,
                "language": image.language,
                "width": image.width,
                "height": image.height,
                "creator": image.creator,
                "season": image.season,
                "url": format!("/MediaCover/source/{}/{}", source.key(), image.id),
            })
        });
        json!({ "source": source.key(), "name": source.name(), "state": status, "message": message, "images": images.collect::<Vec<_>>() })
    };
    // A slow site doesn't hold the others up.
    let (tmdb, fanart, mediux, tvdb) = tokio::join!(ask(Source::Tmdb), ask(Source::Fanart), ask(Source::Mediux), ask(Source::Tvdb));
    Ok(Json(json!({ "season": wanted.season, "matched": !wanted.titles.is_empty(), "sources": [tmdb, fanart, mediux, tvdb] })))
}

/// A picture on another site.
#[derive(Deserialize)]
pub struct Remote {
    source: String,
    id: String,
}

/// Fetches a picture chosen for an item, and says where it is from. Only one that site offers for the item now.
pub(crate) async fn take(state: &AppState, subject: &Subject, slot: Slot, remote: &Remote) -> Result<(Vec<u8>, String), ApiError> {
    let source = Source::parse(&remote.source).ok_or_else(|| ApiError::bad_request("Unknown source"))?;
    let client = client(state).await?;
    if !client.access().has(source) {
        return Err(ApiError::bad_request(format!("{} is off. Turn it on in Settings > General > Artwork", source.name())));
    }
    let problem = |error: SourceError| ApiError::new(StatusCode::BAD_GATEWAY, error.to_string());
    let wanted = wanted(state, &*change::shoko(state)?, subject, slot).await?;
    let offered = offered(state, &client, source, &wanted.titles, slot).await.map_err(problem)?;
    let image = offered.into_iter().find(|image| image.id == remote.id);
    let image =
        image.ok_or_else(|| ApiError::bad_request(format!("{} no longer offers that picture. Open the list again", source.name())))?;
    let (bytes, _) = client.fetch(source, &image.url).await.map_err(problem)?;
    let name = match &image.creator {
        Some(creator) => format!("{} ({creator})", source.name()),
        None => source.name().to_string(),
    };
    Ok((bytes, name))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetSeason {
    /// None to leave it to the episodes again.
    number: Option<i64>,
}

/// `PUT /api/v3/artwork/season/{aid}`: sets the TMDB season an anime is.
pub async fn set_season(State(state): State<AppState>, Path(aid): Path<i64>, Json(body): Json<SetSeason>) -> Result<Json<Value>, ApiError> {
    let series = state.store.anime(aid).await?.ok_or_else(ApiError::not_found)?.shoko_series_id;
    let Some(number) = body.number else {
        state.store.set_anime_tmdb_season(aid, None).await?;
        return Ok(Json(json!({})));
    };
    let shoko = change::shoko(&state)?;
    let found = match series {
        Some(series) => episodes_season(&state, &shoko, aid, series, &mut Shows::new()).await?,
        None => None,
    };
    let show = found.ok_or_else(|| ApiError::bad_request("Shoko links none of this anime's episodes to TMDB. Link it there first"))?.show;
    if !shoko.tmdb_show_seasons(show).await.map_err(shoko_problem)?.iter().any(|season| season.number == number) {
        return Err(ApiError::bad_request("TMDB has no such season of the show"));
    }
    state.store.set_anime_tmdb_season(aid, Some((show, number))).await?;
    Ok(Json(json!({})))
}

/// `POST /api/v3/artwork/sources/test`: whether each site that is on answers, with the stored keys.
pub async fn test(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    state.artwork_sources.forget();
    let client = client(&state).await?;
    let mut results = Vec::new();
    for source in Source::ALL.into_iter().filter(|source| client.access().has(*source)) {
        let error = client.test(source).await.err().map(|error| error.to_string());
        results.push(json!({ "name": source.name(), "error": error }));
    }
    Ok(Json(json!(results)))
}

/// `GET /MediaCover/source/{source}/{id}`: a smaller copy of a picture a site offered, through Sonoko.
pub async fn preview(State(state): State<AppState>, Path((source, id)): Path<(String, String)>, request: Request) -> Response {
    if !crate::ui::may_load_images(&state, request.uri().query(), request.headers(), crate::auth::peer(&request)).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some((source, image)) = Source::parse(&source).and_then(|source| Some((source, state.artwork_sources.known_image(source, &id)?)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let client = ArtworkClient::new(state.artwork_sources.sites.clone(), Access::default(), TvdbSession::default());
    let mut found = client.fetch(source, &image.preview).await;
    if matches!(found, Err(SourceError::Status { status: 404, .. })) {
        // A small picture has no smaller copy.
        found = client.fetch(source, &image.url).await;
    }
    match found {
        Ok((bytes, kind)) if kind.starts_with("image/") => crate::artwork::picture_response(kind, Body::from(bytes)),
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::warn!(%error, "could not fetch a picture's preview");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

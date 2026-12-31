//! The Artwork page (`docs/artwork.md`): the pictures Jellyfin shows for a franchise, and the Shoko or TMDB entry behind
//! each. Reads only; `artwork_change` makes the choices.
//!
//! The rules (which entry supplies what) are `sonoko_decision::artwork`; this gathers what they need.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sonoko_decision::artwork::{Entry, Facts, ImageSettings, Item, ItemKind, Keys, Label, Library, Preferred, shared};
use sonoko_jellyfin::{EpisodeImage, IMAGE_KINDS, JellyfinClient, JellyfinError, JellyfinLibrary, episode_images, field};
use sonoko_shoko::{ShokoClient, ShokoError};

use crate::{ApiError, AppState};

fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    field(value, name).and_then(Value::as_str).filter(|text| !text.is_empty())
}

fn provider<'a>(item: &'a Value, name: &str) -> Option<&'a str> {
    field(item, "ProviderIds").and_then(|ids| text(ids, name))
}

fn number(value: Option<&str>) -> Option<i64> {
    value.and_then(|text| text.parse().ok())
}

/// A Jellyfin item in the rules' terms. `None` for one that isn't of a kind with artwork here.
pub(crate) fn item(raw: &Value) -> Option<Item> {
    let kind = match text(raw, "Type")? {
        "Series" => ItemKind::Show,
        "Season" => ItemKind::Season,
        "Episode" => ItemKind::Episode,
        "Movie" => ItemKind::Movie,
        "BoxSet" => ItemKind::Collection,
        _ => return None,
    };
    let label = match kind {
        ItemKind::Show | ItemKind::Season => provider(raw, "Custom"),
        ItemKind::Movie | ItemKind::Episode => provider(raw, "Shoko Episode"),
        ItemKind::Collection => provider(raw, "ShokoSeries"),
    };
    Some(Item {
        id: text(raw, "Id")?.to_string(),
        kind,
        number: field(raw, "IndexNumber").and_then(Value::as_i64),
        show_id: text(raw, "SeriesId").map(str::to_string),
        label: label.and_then(Label::parse),
        series: number(provider(raw, "Shoko Series")),
        group: (kind == ItemKind::Collection).then(|| number(provider(raw, "ShokoGroup"))).flatten(),
    })
}

/// The pictures Jellyfin has of an item: each kind's image tag (every one of the backdrops'), and where to load it.
pub(crate) fn images(raw: &Value) -> Value {
    let Some(id) = text(raw, "Id") else { return json!({}) };
    let picture = |kind: &str, index: usize, tag: &str| {
        // The tag names the image file, so a changed picture has a new address and none is shown from a stale cache.
        let query: String = url::form_urlencoded::Serializer::new(String::new()).append_pair("tag", tag).finish();
        json!({ "tag": tag, "url": format!("/MediaCover/jellyfin/{id}/{kind}/{index}?{query}") })
    };
    if text(raw, "Type") == Some("Episode") {
        let tag = field(raw, "ImageTags").and_then(|tags| text(tags, "Primary"));
        return tag.map_or(json!({}), |tag| json!({ "still": [picture("Primary", 0, tag)] }));
    }
    let mut found = serde_json::Map::new();
    for kind in IMAGE_KINDS.into_iter().filter(|kind| *kind != "Backdrop") {
        if let Some(tag) = field(raw, "ImageTags").and_then(|tags| text(tags, kind)) {
            found.insert(kind.to_ascii_lowercase(), json!([picture(kind, 0, tag)]));
        }
    }
    let backdrops: Vec<Value> = field(raw, "BackdropImageTags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .enumerate()
        .map(|(index, tag)| picture("Backdrop", index, tag))
        .collect();
    if !backdrops.is_empty() {
        found.insert("backdrop".into(), Value::Array(backdrops));
    }
    Value::Object(found)
}

/// What is wrong with an episode's picture, if anything.
pub(crate) fn picture_state(picture: EpisodeImage) -> Option<&'static str> {
    match picture {
        EpisodeImage::Still => None,
        EpisodeImage::None => Some("none"),
        EpisodeImage::ShowPoster => Some("showPoster"),
        EpisodeImage::PosterShaped => Some("poster"),
        EpisodeImage::Repeated => Some("repeated"),
    }
}

/// Shokofin's "Use preferred" settings, from its configuration.
pub(crate) fn image_settings(config: &Value) -> ImageSettings {
    let image = field(config, "Image");
    let on = |settings: &Value, name: &str| field(settings, name).and_then(Value::as_bool);
    ImageSettings {
        default_preferred: image.and_then(|image| field(image, "Default")).and_then(|default| on(default, "UsePreferred")).unwrap_or(true),
        enabled: image
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(_, settings)| on(settings, "Enabled") == Some(true))
            .map(|(name, settings)| (name.clone(), on(settings, "UsePreferred").unwrap_or(false)))
            .collect(),
    }
}

/// The items of a franchise among everything Jellyfin has.
#[derive(Default)]
struct Found {
    shows: Vec<String>,
    movies: Vec<String>,
    collections: Vec<String>,
    /// The Shoko series each season's present episodes are from.
    season_series: HashMap<String, BTreeSet<i64>>,
    season_episodes: HashMap<String, usize>,
    /// Each season's present episodes, and what each one's picture is.
    episodes: HashMap<String, Vec<(Value, EpisodeImage)>>,
}

/// The groups holding a series, from the one directly holding it up to the top.
pub(crate) async fn groups_above(shoko: &ShokoClient, series: i64, facts: &mut Facts) -> Result<Vec<i64>, ShokoError> {
    let mut above = Vec::new();
    let Some(found) = shoko.series(series).await? else { return Ok(above) };
    let mut next = Some(found.ids.parent_group).filter(|id| *id > 0);
    if let Some(group) = next {
        facts.series_group.insert(series, group);
    }
    while let Some(id) = next.filter(|id| !above.contains(id)) {
        let Some(group) = shoko.group(id).await? else { break };
        facts.group_main.insert(id, group.ids.main_series);
        above.push(id);
        next = group.ids.parent_group.filter(|parent| *parent > 0);
    }
    Ok(above)
}

/// Finds a franchise's items. An item is matched by the Shoko series Shokofin names on it; in the TheMovieDb structure
/// a season names only one of the anime in it, so for an anime still not found, by the TMDB seasons and films Shoko
/// links it to.
async fn find(
    client: &JellyfinClient,
    shoko: Option<&ShokoClient>,
    items: &[Item],
    raw: &HashMap<String, Value>,
    series: &HashSet<i64>,
    groups: &HashSet<i64>,
) -> Result<Found, ApiError> {
    let ours = |item: &Item| {
        item.series.is_some_and(|id| series.contains(&id))
            || item.kind != ItemKind::Movie && matches!(item.label, Some(Label::Shoko(id)) if series.contains(&id))
    };
    let mut labels: HashSet<Label> = HashSet::new();
    let has_tmdb = items.iter().any(|item| matches!(item.label, Some(Label::Tmdb(_) | Label::TmdbMovie(_) | Label::TmdbCollection(_))));
    if let Some(shoko) = shoko.filter(|_| has_tmdb) {
        for id in series.iter().filter(|id| !items.iter().any(|item| item.series == Some(**id))) {
            labels.extend(shoko.series_tmdb_seasons(*id).await.map_err(shoko_problem)?.into_iter().map(|season| Label::Tmdb(season.id)));
            labels.extend(shoko.series_tmdb_movies(*id).await.map_err(shoko_problem)?.into_iter().map(|movie| Label::TmdbMovie(movie.id)));
        }
    }
    let matches = |item: &Item| ours(item) || item.label.as_ref().is_some_and(|label| labels.contains(label));

    let mut found = Found::default();
    let mut shows: Vec<&str> = Vec::new();
    // A show in one of the franchise's groups may hold its anime merged into another's season: its episodes tell.
    let mut maybe: Vec<&str> = Vec::new();
    for item in items {
        let show = match item.kind {
            ItemKind::Show => Some(item.id.as_str()),
            ItemKind::Season => item.show_id.as_deref(),
            _ => None,
        };
        if let Some(show) = show {
            if matches(item) {
                shows.push(show);
            } else if item.kind == ItemKind::Show
                && number(raw.get(show).and_then(|raw| provider(raw, "Shoko Group"))).is_some_and(|group| groups.contains(&group))
            {
                maybe.push(show);
            }
        }
        if item.kind == ItemKind::Movie && matches(item) {
            found.movies.push(item.id.clone());
        }
    }
    let sure: HashSet<&str> = shows.iter().copied().collect();
    // In the order Jellyfin lists the shows.
    for show in items.iter().filter(|item| item.kind == ItemKind::Show).map(|show| show.id.as_str()) {
        if !sure.contains(show) && !maybe.contains(&show) {
            continue;
        }
        let mut has_ours = sure.contains(show);
        let mut listed = client.episode_labels(show).await.map_err(jellyfin_problem)?;
        listed.retain(|episode| text(episode, "LocationType") != Some("Virtual"));
        let pictures = episode_images(&listed.iter().collect::<Vec<_>>());
        for (episode, picture) in listed.into_iter().zip(pictures) {
            let Some(season) = text(&episode, "SeasonId").map(str::to_string) else { continue };
            *found.season_episodes.entry(season.clone()).or_default() += 1;
            if let Some(id) = number(provider(&episode, "Shoko Series")) {
                has_ours |= series.contains(&id);
                found.season_series.entry(season.clone()).or_default().insert(id);
            }
            found.episodes.entry(season).or_default().push((episode, picture));
        }
        if has_ours {
            found.shows.push(show.to_string());
        }
    }
    let movie_labels: HashSet<&Label> =
        items.iter().filter(|item| found.movies.contains(&item.id)).filter_map(|item| item.label.as_ref()).collect();
    let mut movie_collections = HashSet::new();
    if let Some(shoko) = shoko.filter(|_| items.iter().any(|item| matches!(item.label, Some(Label::TmdbCollection(_))))) {
        for label in &movie_labels {
            if let Label::TmdbMovie(id) = label {
                let movie = shoko.tmdb_movie(*id).await.map_err(shoko_problem)?;
                movie_collections.extend(movie.and_then(|movie| movie.collection_id).map(Label::TmdbCollection));
            }
        }
    }
    found.collections = items
        .iter()
        .filter(|item| item.kind == ItemKind::Collection)
        .filter(|item| {
            matches(item)
                || item.group.is_some_and(|group| groups.contains(&group))
                || item.label.as_ref().is_some_and(|label| movie_labels.contains(label) || movie_collections.contains(label))
        })
        .map(|item| item.id.clone())
        .collect();
    Ok(found)
}

pub(crate) fn jellyfin_problem(error: JellyfinError) -> ApiError {
    ApiError::bad_request(format!("Jellyfin: {error}"))
}

fn shoko_problem(error: ShokoError) -> ApiError {
    ApiError::bad_request(format!("Shoko: {error}"))
}

/// Asks Shoko what is still missing to follow these items' pictures to their entries.
async fn complete(shoko: &ShokoClient, wanted: &[&Item], items: &[Item], facts: &mut Facts) -> Result<(), ShokoError> {
    // A group's collection has its main series' show's pictures, which may be outside the franchise.
    let mains: HashSet<i64> = wanted.iter().filter_map(|item| facts.group_main.get(&item.group?).copied()).collect();
    let main_shows: HashSet<&str> = items
        .iter()
        .filter(|item| item.kind == ItemKind::Season && item.series.is_some_and(|id| mains.contains(&id)))
        .filter_map(|item| item.show_id.as_deref())
        .collect();
    let through = items.iter().filter(|item| match item.kind {
        ItemKind::Show => main_shows.contains(item.id.as_str()),
        ItemKind::Movie => item.series.is_some_and(|id| mains.contains(&id)),
        _ => false,
    });
    for item in wanted.iter().copied().chain(through) {
        match (&item.label, item.kind) {
            (Some(Label::Tmdb(season)), ItemKind::Show) if !facts.season_show.contains_key(season) => {
                if let Some(found) = shoko.tmdb_season(season).await? {
                    facts.season_show.insert(season.clone(), found.show_id);
                }
            }
            (Some(Label::TmdbMovie(id)), ItemKind::Show | ItemKind::Movie) if !facts.movie_collection.contains_key(id) => {
                if let Some(movie) = shoko.tmdb_movie(*id).await? {
                    facts.movie_collection.insert(*id, movie.collection_id);
                }
            }
            (Some(Label::Shoko(id)), ItemKind::Movie) if !facts.episode_poster.contains_key(id) => {
                if let Some(images) = shoko.episode_images(*id).await? {
                    facts.episode_poster.insert(*id, !images.posters.is_empty());
                }
            }
            _ => {}
        }
        if facts.tmdb_uses_shoko
            && item.kind == ItemKind::Show
            && let Some(series) = item.series.filter(|id| !facts.series_group.contains_key(id))
        {
            groups_above(shoko, series, facts).await?;
        }
    }
    Ok(())
}

/// `GET /api/v3/series/{id}/artwork`: the shows, films and collections Jellyfin has for a franchise, with the pictures
/// it shows for each, the entry each picture is kept on, the items sharing an entry, and whether Shokofin puts Shoko's
/// preferred image first.
pub async fn franchise(State(state): State<AppState>, Path(franchise_id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let mut page = read(&state, franchise_id).await?;
    crate::artwork_keep::mark(&state, &mut page).await?;
    page["changes"] = crate::artwork_change::changes(&state, franchise_id).await?;
    Ok(Json(page))
}

/// What Jellyfin has in every library Shokofin fills. One reading serves a job that goes through many franchises.
pub(crate) struct Listed {
    client: JellyfinClient,
    version: String,
    config: Result<Value, String>,
    pub(crate) libraries: Vec<JellyfinLibrary>,
    /// Shows, seasons and films by their library's place in `libraries`; none: collections.
    pub(crate) pages: Vec<(Option<usize>, Vec<Value>)>,
}

impl Listed {
    /// Shokofin's settings, if Jellyfin gave them.
    pub(crate) fn shokofin(&self) -> Option<&Value> {
        self.config.as_ref().ok()
    }
}

pub(crate) async fn list(state: &AppState) -> Result<Listed, ApiError> {
    let client = crate::jellyfin::stored_client(state)
        .await
        .map_err(ApiError::bad_request)?
        .ok_or_else(|| ApiError::bad_request("Add Jellyfin in Settings > Connect first"))?;
    let (_, version) = client.system_info().await.map_err(jellyfin_problem)?;
    let config = match client.shokofin_configuration().await {
        Ok(config) => Ok(config),
        Err(JellyfinError::Status { status: 404, .. }) => {
            return Err(ApiError::bad_request("Shokofin isn't installed in Jellyfin"));
        }
        Err(error) => Err(error.to_string()),
    };
    let libraries: Vec<JellyfinLibrary> = client
        .libraries()
        .await
        .map_err(jellyfin_problem)?
        .into_iter()
        .filter(|library| library.shokofin && !library.id.is_empty())
        .collect();
    let mut pages = Vec::new();
    for (at, library) in libraries.iter().enumerate() {
        pages.push((Some(at), client.library_items(&library.id).await.map_err(jellyfin_problem)?));
    }
    pages.push((None, client.collections().await.map_err(jellyfin_problem)?));
    Ok(Listed { client, version, config, libraries, pages })
}

/// Reads a franchise's page from Jellyfin and Shoko, and keeps it for the choices made on it.
pub(crate) async fn read(state: &AppState, franchise_id: i64) -> Result<Value, ApiError> {
    state.store.franchise(franchise_id).await?.ok_or_else(ApiError::not_found)?;
    read_from(state, franchise_id, &list(state).await?).await
}

/// The same from what was listed before.
pub(crate) async fn read_from(state: &AppState, franchise_id: i64, listed: &Listed) -> Result<Value, ApiError> {
    let Listed { client, version, config, libraries, pages } = listed;
    let shoko = state.shoko.client();
    let shoko = shoko.as_deref();
    let mut warnings: Vec<Value> = Vec::new();
    let mut warn = |kind: &str, detail: Value| warnings.push(json!({ "kind": kind, "detail": detail }));

    // The franchise's anime.
    let mut anime: Vec<(i64, String, Option<i64>)> = Vec::new();
    for entry in state.store.entries(franchise_id).await? {
        if let Some(row) = state.store.anime(entry.aid).await? {
            anime.push((row.aid, row.main_title, row.shoko_series_id));
        }
    }
    let series: HashSet<i64> = anime.iter().filter_map(|(_, _, id)| *id).collect();
    let by_series: HashMap<i64, i64> = anime.iter().filter_map(|(aid, _, id)| Some(((*id)?, *aid))).collect();

    // Jellyfin, and Shokofin's settings.
    if version.split('.').next().and_then(|major| major.parse::<u32>().ok()).is_some_and(|major| major < 12) {
        warn("oldJellyfin", json!(version));
    }
    let config = match config {
        Ok(config) => Some(config),
        Err(error) => {
            warn("noSettings", json!(error));
            None
        }
    };
    let settings = config.map(image_settings);
    let mut facts = Facts {
        tmdb_uses_shoko: config.and_then(|config| field(config, "TmdbStructureUseShokoMetadata")).and_then(Value::as_bool) == Some(true),
        ..Default::default()
    };

    // Everything in Shokofin's libraries.
    let mut raw: HashMap<String, Value> = HashMap::new();
    let mut library_of: HashMap<String, String> = HashMap::new();
    let mut items: Vec<Item> = Vec::new();
    if libraries.is_empty() {
        warn("noLibrary", Value::Null);
    }
    for (library, page) in pages {
        let library = library.map(|at| libraries[at].name.clone()).unwrap_or_default();
        for value in page {
            let Some(item) = item(value).filter(|item| !raw.contains_key(&item.id)) else { continue };
            library_of.insert(item.id.clone(), library.clone());
            raw.insert(item.id.clone(), value.clone());
            items.push(item);
        }
    }

    // The franchise's among them, and what their pictures come from.
    let mut groups: HashSet<i64> = HashSet::new();
    let mut group_anime: HashMap<i64, Vec<i64>> = HashMap::new();
    match shoko {
        Some(shoko) => {
            for id in &series {
                for group in groups_above(shoko, *id, &mut facts).await.map_err(shoko_problem)? {
                    group_anime.entry(group).or_default().extend(by_series.get(id));
                    groups.insert(group);
                }
            }
        }
        None => warn("noShoko", Value::Null),
    }
    let mut found = find(client, shoko, &items, &raw, &series, &groups).await?;
    // The episodes of the shows found, taken for items like the rest.
    let mut episodes: HashMap<String, Vec<(Item, EpisodeImage)>> = HashMap::new();
    for (season, listed) in std::mem::take(&mut found.episodes) {
        for (mut value, picture) in listed {
            let show = text(&value, "SeriesId").and_then(|show| library_of.get(show)).cloned();
            value["Type"] = json!("Episode");
            let Some(item) = item(&value) else { continue };
            library_of.extend(show.map(|library| (item.id.clone(), library)));
            raw.insert(item.id.clone(), value);
            episodes.entry(season.clone()).or_default().push((item, picture));
        }
    }
    let known: HashSet<&str> = found.shows.iter().chain(&found.movies).chain(&found.collections).map(String::as_str).collect();
    let wanted: Vec<&Item> = items
        .iter()
        .filter(|item| {
            known.contains(item.id.as_str())
                || item.kind == ItemKind::Season && item.show_id.as_deref().is_some_and(|show| known.contains(show))
        })
        .collect();
    if let Some(shoko) = shoko {
        complete(shoko, &wanted, &items, &mut facts).await.map_err(shoko_problem)?;
    }
    let library = Library::new(&items);
    let of_shows =
        episodes.values().flatten().map(|(item, _)| item).filter(|item| item.show_id.as_deref().is_some_and(|show| known.contains(show)));
    let entries: BTreeMap<&str, Entry> =
        wanted.iter().copied().chain(of_shows).filter_map(|item| Some((item.id.as_str(), library.entry(item, &facts)?))).collect();
    // A film among the episodes has the film's entry, as its show may, but it takes the backdrop for its picture where the
    // show takes the poster: the two share nothing.
    let stills: HashSet<&str> = episodes.values().flatten().map(|(item, _)| item.id.as_str()).collect();
    let of = |still: bool| shared(entries.iter().filter(|(id, _)| stills.contains(*id) == still).map(|(id, entry)| (*id, entry)));
    let (sharing, stills_sharing) = (of(false), of(true));

    // What a picture of an item's own is kept under.
    let films: Vec<&Item> = wanted.iter().copied().filter(|item| item.kind == ItemKind::Movie).collect();
    let keys = Keys { group_anime, ..crate::artwork_keep::keys(state, shoko, &films).await? };

    // A picture beside the videos wins over any chosen. Only libraries on the real folders have them.
    let library_named = |id: &str| library_of.get(id).and_then(|name| libraries.iter().find(|library| &library.name == name));
    let mut in_the_way: HashMap<&str, serde_json::Map<String, Value>> = HashMap::new();
    for item in &wanted {
        let Some(library) = library_named(&item.id).filter(|library| !library.is_virtual() && !library.saves_beside_media) else {
            continue;
        };
        for (kind, file) in client.image_files(&item.id).await.map_err(jellyfin_problem)? {
            if library.holds_file(&file) {
                in_the_way.entry(&item.id).or_default().insert(kind.to_ascii_lowercase(), json!(file));
            }
        }
    }
    let cleaned: Vec<&str> = libraries
        .iter()
        .filter(|library| library.is_virtual() && library.saves_beside_media)
        .map(|library| library.name.as_str())
        .collect();
    if !cleaned.is_empty() {
        warn("savesArtwork", json!(cleaned));
    }

    let mut off: BTreeSet<String> = BTreeSet::new();
    let mut resource = |item: &Item| {
        let value = &raw[&item.id];
        let entry = entries.get(item.id.as_str());
        let (preferred, names) = match &settings {
            Some(settings) => settings.preferred(&library.image_settings(item, &facts)),
            None => (Preferred::Unsure, Vec::new()),
        };
        off.extend(names);
        json!({
            "id": item.id,
            "kind": item.kind,
            "name": field(value, "Name"),
            "number": item.number,
            "library": library_of.get(&item.id).filter(|name| !name.is_empty()),
            "url": client.web_url(&item.id),
            "images": images(value),
            // The kinds that can be chosen. One of Shokofin's the library doesn't fetch would go at the next refresh.
            "slots": crate::artwork_change::Slot::ALL
                .into_iter()
                .filter(|slot| {
                    let of = text(value, "Type").unwrap_or_default();
                    let fetched = || library_named(&item.id).is_none_or(|library| library.fetches(of, slot.kind()));
                    slot.is_of(of) && (!slot.shared() || fetched())
                })
                .collect::<Vec<_>>(),
            "entry": entry,
            // The anime an entry is, when it is one of the franchise's.
            "aid": match entry { Some(Entry::ShokoSeries(id)) => by_series.get(id), _ => None },
            "sharedWith": entry
                .and_then(|entry| if stills.contains(item.id.as_str()) { stills_sharing.get(entry) } else { sharing.get(entry) })
                .map(|ids| ids.iter().filter(|id| **id != item.id).collect::<Vec<_>>())
                .unwrap_or_default(),
            "preferred": preferred,
            "place": library.place(item, &facts, &keys),
            // The anime a choice for it is about.
            "about": item.series.or(item.group.and_then(|group| facts.group_main.get(&group).copied())).and_then(|id| keys.anime.get(&id)),
            "inTheWay": in_the_way.get(item.id.as_str()),
        })
    };

    // Which anime each season holds. One with none of the franchise's belongs to another franchise.
    let mut present: BTreeSet<i64> = BTreeSet::new();
    let mut shows = Vec::new();
    for show in items.iter().filter(|item| found.shows.contains(&item.id)) {
        let mut seasons: Vec<&Item> =
            items.iter().filter(|item| item.kind == ItemKind::Season && item.show_id.as_deref() == Some(show.id.as_str())).collect();
        seasons.sort_by_key(|season| season.number.unwrap_or(i64::MAX));
        let mut rows = Vec::new();
        for season in seasons {
            let mut holds: BTreeSet<i64> = found.season_series.get(&season.id).cloned().unwrap_or_default();
            if season.number != Some(0) {
                holds.extend(season.series);
            }
            let ours: Vec<i64> = holds.iter().filter_map(|id| by_series.get(id).copied()).collect();
            if season.number != Some(0) {
                present.extend(&ours);
            }
            let mut row = resource(season);
            row["episodes"] = json!(found.season_episodes.get(&season.id).copied().unwrap_or(0));
            let other = !holds.is_empty() && ours.is_empty();
            row["otherFranchise"] = json!(other);
            let mut stills = Vec::new();
            for (item, picture) in episodes.get(&season.id).into_iter().flatten().filter(|_| !other) {
                let mut row = resource(item);
                // Why a picture isn't the episode's own. A chosen one is written over it without this.
                if let (Some(state), Some(shown)) =
                    (picture_state(*picture), row["images"].pointer_mut("/still/0").and_then(Value::as_object_mut))
                {
                    shown.insert("state".into(), json!(state));
                }
                stills.push(row);
            }
            row["stills"] = json!(stills);
            // Every anime in the season besides the one whose pictures it has: merged into it.
            row["anime"] = json!(ours);
            rows.push(row);
        }
        let mut row = resource(show);
        row["seasons"] = json!(rows);
        shows.push(row);
    }
    let mut listed = |ids: &[String]| -> Vec<Value> { items.iter().filter(|item| ids.contains(&item.id)).map(&mut resource).collect() };
    let mut movies = listed(&found.movies);
    let collections = listed(&found.collections);
    for movie in &mut movies {
        let item = items.iter().find(|item| Some(item.id.as_str()) == movie["id"].as_str());
        let aid = item.and_then(|item| item.series).and_then(|id| by_series.get(&id).copied());
        present.extend(aid);
        movie["anime"] = json!(aid.into_iter().collect::<Vec<_>>());
    }
    if !off.is_empty() {
        warn("preferredOff", json!(off));
    }
    let page = json!({
        "jellyfinVersion": version,
        "structure": config.and_then(|config| field(config, "DefaultLibraryStructure")).map(crate::services::structure_name),
        "libraries": libraries.iter().map(|library| library.name.as_str()).collect::<Vec<_>>(),
        "warnings": warnings,
        "anime": anime
            .iter()
            .map(|(aid, title, id)| json!({ "aid": aid, "title": title, "shokoSeriesId": id, "inJellyfin": present.contains(aid) }))
            .collect::<Vec<_>>(),
        "shows": shows,
        "movies": movies,
        "collections": collections,
    });
    state.artwork.keep(franchise_id, &page);
    Ok(page)
}

/// `GET /MediaCover/jellyfin/{item}/{kind}/{index}`: a picture Jellyfin shows, through Sonoko, so Jellyfin's address and
/// key stay out of the browser. Scaled to at most 1000 pixels wide.
pub async fn image(State(state): State<AppState>, Path((item, kind, index)): Path<(String, String, u32)>, request: Request) -> Response {
    if !crate::ui::may_load_images(&state, request.uri().query(), request.headers(), crate::auth::peer(&request)).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(Some(client)) = crate::jellyfin::stored_client(&state).await else { return StatusCode::NOT_FOUND.into_response() };
    match client.image(&item, &kind, index, Some(1000)).await {
        Ok(Some(image)) if image.content_type.starts_with("image/") => picture_response(image.content_type, Body::from(image.bytes)),
        Ok(_) | Err(JellyfinError::BadId(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::warn!(%error, "could not fetch a picture from Jellyfin");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

/// A picture, to be kept by the browser: its address names its content (an image tag, or an image's ID).
pub(crate) fn picture_response(content_type: String, body: Body) -> Response {
    (
        [(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "private, max-age=86400".to_string())],
        // An SVG logo must not run anything if opened by itself.
        [(header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
        body,
    )
        .into_response()
}

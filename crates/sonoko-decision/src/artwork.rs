//! Which Shoko or TMDB entry supplies the pictures of each Jellyfin item Shokofin made (`docs/artwork.md`), and which
//! items share one.
//!
//! The rules are Shokofin 6.1.1's (`Providers/ImageProvider.cs`, `Utils/ImageUtility.cs`, `API/Info/*.GetImages`).
//! Shokofin writes on every item the "season" it was made from; the pictures of a show, a film or a collection then
//! come from an entry reached from that season, not always from the season itself. What has to be asked of Shoko to get
//! there comes in as [`Facts`]; an entry that can't be worked out without a missing fact is `None`, never a guess.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

/// The entry a picture is kept on.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "camelCase")]
pub enum Entry {
    ShokoSeries(i64),
    ShokoEpisode(i64),
    TmdbShow(i64),
    /// A TMDB season's ID is a number, or 24 hexadecimal digits for a season of an alternate ordering.
    TmdbSeason(String),
    TmdbEpisode(i64),
    TmdbMovie(i64),
    TmdbCollection(i64),
}

/// The ID Shokofin gives a "season" or an episode: its first character names what it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Label {
    /// A Shoko series or episode (no prefix).
    Shoko(i64),
    /// `t`: a TMDB season (on shows and seasons) or episode.
    Tmdb(String),
    /// `T`: a TMDB film.
    TmdbMovie(i64),
    /// `Ʇ`: a TMDB film collection.
    TmdbCollection(i64),
}

impl Label {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix("shoko://series/").unwrap_or(text).trim();
        let id = |rest: &str| rest.parse::<i64>().ok().filter(|id| *id > 0);
        if let Some(rest) = text.strip_prefix('t') {
            return (!rest.is_empty() && rest.chars().all(|c| c.is_ascii_hexdigit())).then(|| Self::Tmdb(rest.to_string()));
        }
        if let Some(rest) = text.strip_prefix('T') {
            return id(rest).map(Self::TmdbMovie);
        }
        if let Some(rest) = text.strip_prefix('Ʇ') {
            return id(rest).map(Self::TmdbCollection);
        }
        id(text).map(Self::Shoko)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    Show,
    Season,
    Episode,
    Movie,
    Collection,
}

/// A Jellyfin item, as far as these rules read it.
#[derive(Debug, Clone)]
pub struct Item {
    pub id: String,
    pub kind: ItemKind,
    /// A season's number (0: specials), or an episode's in its season.
    pub number: Option<i64>,
    /// The show of a season or an episode.
    pub show_id: Option<String>,
    /// `Custom` on shows and seasons, `Shoko Episode` on films and episodes, `ShokoSeries` on collections made from a series.
    pub label: Option<Label>,
    /// `Shoko Series`: the main Shoko series behind it.
    pub series: Option<i64>,
    /// `ShokoGroup` on collections made from a group.
    pub group: Option<i64>,
}

/// What Shoko and Shokofin's settings answer.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// Shokofin's "use Shoko metadata" for the TheMovieDb structure: shows there take the main Shoko series' pictures.
    pub tmdb_uses_shoko: bool,
    /// The TMDB show of each TMDB season.
    pub season_show: HashMap<String, i64>,
    /// The TMDB collection of each TMDB film (`None`: in no collection).
    pub movie_collection: HashMap<i64, Option<i64>>,
    /// The main series of each Shoko group.
    pub group_main: HashMap<i64, i64>,
    /// The group directly holding each Shoko series.
    pub series_group: HashMap<i64, i64>,
    /// Whether a Shoko episode has a poster of its own. Without one Shokofin gives a film its series' pictures.
    pub episode_poster: HashMap<i64, bool>,
}

/// Every item of the Shokofin libraries, so an item's pictures can be followed through others (a specials season to
/// its show's first season, a group's collection to the group's main show).
pub struct Library<'a> {
    seasons: HashMap<&'a str, Vec<&'a Item>>,
    shows: HashMap<&'a str, &'a Item>,
    /// The show holding each Shoko series as a season.
    show_of_series: HashMap<i64, &'a Item>,
    movie_of_series: HashMap<i64, &'a Item>,
}

impl<'a> Library<'a> {
    pub fn new(items: &'a [Item]) -> Self {
        let shows: HashMap<&str, &Item> =
            items.iter().filter(|item| item.kind == ItemKind::Show).map(|show| (show.id.as_str(), show)).collect();
        let mut seasons: HashMap<&str, Vec<&Item>> = HashMap::new();
        let mut show_of_series = HashMap::new();
        let mut movie_of_series = HashMap::new();
        for item in items {
            match item.kind {
                ItemKind::Season => {
                    let Some(show_id) = item.show_id.as_deref() else { continue };
                    seasons.entry(show_id).or_default().push(item);
                    if let (Some(series), Some(show)) = (item.series, shows.get(show_id)) {
                        show_of_series.entry(series).or_insert(*show);
                    }
                }
                ItemKind::Movie => {
                    if let Some(series) = item.series {
                        movie_of_series.entry(series).or_insert(item);
                    }
                }
                ItemKind::Show | ItemKind::Episode | ItemKind::Collection => {}
            }
        }
        Self { seasons, shows, show_of_series, movie_of_series }
    }

    fn seasons_of(&self, show_id: &str) -> &[&'a Item] {
        self.seasons.get(show_id).map(Vec::as_slice).unwrap_or_default()
    }

    /// The entry an item's poster, logo and backdrop come from.
    pub fn entry(&self, item: &Item, facts: &Facts) -> Option<Entry> {
        match item.kind {
            ItemKind::Show => {
                let label = item.label.as_ref()?;
                if facts.tmdb_uses_shoko && !matches!(label, Label::Shoko(_)) {
                    let series = item.series?;
                    let group = facts.series_group.get(&series)?;
                    return Some(Entry::ShokoSeries(facts.group_main.get(group).copied().filter(|id| *id > 0).unwrap_or(series)));
                }
                show_entry(label, facts)
            }
            // Shokofin leaves the specials season unlabelled and gives it the first season's pictures.
            ItemKind::Season if item.number == Some(0) => {
                let show = item.show_id.as_deref()?;
                season_entry(self.seasons_of(show).iter().find(|season| season.number == Some(1))?.label.as_ref()?)
            }
            ItemKind::Season => season_entry(item.label.as_ref()?),
            // An episode's picture is a backdrop of its entry.
            ItemKind::Episode => match item.label.as_ref()? {
                Label::Shoko(id) => Some(Entry::ShokoEpisode(*id)),
                Label::Tmdb(id) => id.parse().ok().map(Entry::TmdbEpisode),
                Label::TmdbMovie(id) => Some(Entry::TmdbMovie(*id)),
                Label::TmdbCollection(_) => None,
            },
            ItemKind::Movie => match item.label.as_ref()? {
                Label::TmdbMovie(id) => Some(Entry::TmdbMovie(*id)),
                Label::Shoko(episode) => match facts.episode_poster.get(episode)? {
                    true => Some(Entry::ShokoEpisode(*episode)),
                    false => item.series.map(Entry::ShokoSeries),
                },
                Label::Tmdb(_) | Label::TmdbCollection(_) => None,
            },
            ItemKind::Collection => {
                if let Some(label) = &item.label {
                    return season_entry(label);
                }
                // A group's collection has the pictures of the show its main series is in.
                let main = *facts.group_main.get(&item.group?)?;
                if let Some(show) = self.show_of_series.get(&main) {
                    return show_entry(show.label.as_ref()?, facts);
                }
                match self.movie_of_series.get(&main)?.label.as_ref()? {
                    Label::Shoko(_) => Some(Entry::ShokoSeries(main)),
                    label => show_entry(label, facts),
                }
            }
        }
    }

    /// The Shokofin image settings that may decide an item's pictures (`Image.*` in its configuration). A label tells
    /// TMDB's from Shoko's, but a lone season looks the same in the AniDB Anime and the Shoko Group structure, and
    /// each anime can override the library's structure: then it is both.
    pub fn image_settings(&self, item: &Item, facts: &Facts) -> Vec<&'static str> {
        let [anidb, shoko, tmdb] = match item.kind {
            ItemKind::Show => ["AnidbAnime", "ShokoSeries", "TmdbShow"],
            ItemKind::Season => ["AnidbSeason", "ShokoSeason", "TmdbSeason"],
            ItemKind::Episode => ["AnidbEpisode", "ShokoEpisode", "TmdbEpisode"],
            ItemKind::Movie => ["AnidbMovie", "ShokoMovie", "TmdbMovie"],
            ItemKind::Collection => ["ShokoCollection", "ShokoCollection", "TmdbCollection"],
        };
        let show_id = match item.kind {
            ItemKind::Show => Some(item.id.as_str()),
            ItemKind::Season | ItemKind::Episode => item.show_id.as_deref(),
            _ => None,
        };
        let label = match (&item.label, show_id) {
            (Some(label), _) => Some(label),
            // The specials season: its show's.
            (None, Some(show)) => self.shows.get(show).and_then(|show| show.label.as_ref()),
            (None, None) => None,
        };
        if item.kind == ItemKind::Collection {
            return vec![if matches!(label, None | Some(Label::Shoko(_))) { shoko } else { tmdb }];
        }
        if !matches!(label, None | Some(Label::Shoko(_))) {
            // With "use Shoko metadata" the show is swapped for a Shoko series' whose own structure decides.
            return if item.kind == ItemKind::Show && facts.tmdb_uses_shoko { vec![anidb, shoko, tmdb] } else { vec![tmdb] };
        }
        let entries: HashSet<&Label> =
            show_id.map(|show| self.seasons_of(show).iter().filter_map(|season| season.label.as_ref()).collect()).unwrap_or_default();
        // Only Shoko's groups put several anime in one show.
        if entries.len() > 1 { vec![shoko] } else { vec![anidb, shoko] }
    }
}

/// Where a "season"'s own pictures come from (seasons, and collections made from a series).
fn season_entry(label: &Label) -> Option<Entry> {
    Some(match label {
        Label::Shoko(id) => Entry::ShokoSeries(*id),
        Label::Tmdb(id) => Entry::TmdbSeason(id.clone()),
        Label::TmdbMovie(id) => Entry::TmdbMovie(*id),
        Label::TmdbCollection(id) => Entry::TmdbCollection(*id),
    })
}

/// Where the pictures of the show made of a "season" come from. A show carries its first season's label, so in the
/// TheMovieDb structure the show has to be reached from it.
fn show_entry(label: &Label, facts: &Facts) -> Option<Entry> {
    match label {
        Label::Shoko(id) => Some(Entry::ShokoSeries(*id)),
        Label::Tmdb(season) => facts.season_show.get(season).map(|show| Entry::TmdbShow(*show)),
        Label::TmdbMovie(id) => facts.movie_collection.get(id).map(|collection| match collection {
            Some(collection) => Entry::TmdbCollection(*collection),
            None => Entry::TmdbMovie(*id),
        }),
        Label::TmdbCollection(id) => Some(Entry::TmdbCollection(*id)),
    }
}

/// The items sharing each entry, for entries behind more than one: a picture chosen for one shows on all.
pub fn shared<'a>(entries: impl IntoIterator<Item = (&'a str, &'a Entry)>) -> BTreeMap<&'a Entry, Vec<&'a str>> {
    let mut by_entry: BTreeMap<&Entry, Vec<&str>> = BTreeMap::new();
    for (id, entry) in entries {
        by_entry.entry(entry).or_default().push(id);
    }
    by_entry.retain(|_, items| items.len() > 1);
    by_entry
}

/// Whether Shokofin puts Shoko's preferred image first for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Preferred {
    On,
    Off,
    /// Two settings may apply and they differ.
    Unsure,
}

/// Shokofin's `Image` settings: whether "Use preferred" is on by default, and in each per-kind setting that is enabled.
#[derive(Debug, Clone, Default)]
pub struct ImageSettings {
    pub default_preferred: bool,
    pub enabled: HashMap<String, bool>,
}

impl ImageSettings {
    /// Every setting in use that has it off.
    pub fn off(&self) -> Vec<String> {
        let mut off: Vec<String> = self.enabled.iter().filter(|(_, on)| !**on).map(|(name, _)| name.clone()).collect();
        off.extend((!self.default_preferred).then(|| "Default".to_string()));
        off.sort();
        off
    }

    /// Whether it is on for the settings that may apply, and the names of those where it is off.
    pub fn preferred(&self, candidates: &[&'static str]) -> (Preferred, Vec<String>) {
        let mut off = Vec::new();
        for name in candidates {
            let (name, on) = match self.enabled.get(*name) {
                Some(on) => (*name, *on),
                None => ("Default", self.default_preferred),
            };
            if !on && !off.iter().any(|known| known == name) {
                off.push(name.to_string());
            }
        }
        let offs = candidates.iter().filter(|name| !self.enabled.get(**name).copied().unwrap_or(self.default_preferred)).count();
        let state = match offs {
            0 => Preferred::On,
            count if count == candidates.len() => Preferred::Off,
            _ => Preferred::Unsure,
        };
        (state, off)
    }
}

/// AniDB's numbers for Shoko's, which change with a new Shoko.
#[derive(Debug, Clone, Default)]
pub struct Keys {
    /// The anime of each Shoko series.
    pub anime: HashMap<i64, i64>,
    /// The AniDB episode of each Shoko episode.
    pub episodes: HashMap<i64, i64>,
    /// The anime in each Shoko group, and in the groups inside it.
    pub group_anime: HashMap<i64, Vec<i64>>,
}

/// What an item is, in words that outlive it. A regrouping gives Jellyfin new items with new IDs; a picture of an item's
/// own finds its item again by this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// show, season, specials, episode, movie, collection
    pub kind: &'static str,
    /// The anime, episode or TMDB entry it is chiefly about.
    pub main: Option<String>,
    /// Every anime in a show or a collection.
    pub holds: Vec<String>,
}

impl Place {
    /// What a picture of its own is kept under.
    pub fn target(&self) -> Option<String> {
        self.main.as_ref().map(|main| format!("{}:{main}", self.kind))
    }
}

impl Library<'_> {
    pub fn place(&self, item: &Item, facts: &Facts, keys: &Keys) -> Place {
        let anime = |series: i64| keys.anime.get(&series).map(|aid| format!("anidb:{aid}"));
        let of_label = |label: &Label| match label {
            Label::Shoko(series) => anime(*series),
            Label::Tmdb(season) => Some(format!("tmdb:season:{season}")),
            Label::TmdbMovie(id) => Some(format!("tmdb:movie:{id}")),
            Label::TmdbCollection(id) => Some(format!("tmdb:collection:{id}")),
        };
        // A show or collection is about an anime in every structure, so a changed structure loses nothing.
        let of_item = |item: &Item| item.series.and_then(anime).or_else(|| of_label(item.label.as_ref()?));
        let (kind, main, mut holds) = match item.kind {
            ItemKind::Show => ("show", of_item(item), self.seasons_of(&item.id).iter().filter_map(|season| of_item(season)).collect()),
            ItemKind::Season if item.number == Some(0) => {
                let seasons = item.show_id.as_deref().map(|show| self.seasons_of(show)).unwrap_or_default();
                let first = seasons.iter().find(|season| season.number == Some(1));
                ("specials", first.and_then(|season| of_label(season.label.as_ref()?)), vec![])
            }
            ItemKind::Season => ("season", item.label.as_ref().and_then(of_label), vec![]),
            // Shoko has an entry for each, so none needs a picture kept for it alone.
            ItemKind::Episode => ("episode", None, vec![]),
            ItemKind::Movie => {
                let main = item.label.as_ref().and_then(|label| match label {
                    Label::Shoko(episode) => keys.episodes.get(episode).map(|eid| format!("anidb-ep:{eid}")),
                    label => of_label(label),
                });
                ("movie", main, vec![])
            }
            ItemKind::Collection => {
                let group = item.group.and_then(|group| facts.group_main.get(&group)).and_then(|series| anime(*series));
                let held = item.group.and_then(|group| keys.group_anime.get(&group));
                (
                    "collection",
                    item.label.as_ref().and_then(of_label).or(group),
                    held.into_iter().flatten().map(|aid| format!("anidb:{aid}")).collect(),
                )
            }
        };
        let mut seen = HashSet::new();
        holds.retain(|key: &String| seen.insert(key.clone()));
        Place { kind, main, holds }
    }
}

/// What a picture of an item's own is kept for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnTarget<'a> {
    pub name: &'a str,
    /// Chosen for a show or collection of several anime.
    pub wide: bool,
}

/// Which of the targets (newest first) each item has its own picture from. An item takes the one kept for what it is chiefly
/// about. Failing that, a `wide` one kept for an anime it holds that leads no item any more: the same show, with a prequel
/// now before it. One kept for an anime's own show isn't passed on: that show joined another, and its poster isn't the other's.
pub fn own_targets<'a, 'b>(places: &[(&'a str, &Place)], targets: &[OwnTarget<'b>]) -> BTreeMap<&'a str, &'b str> {
    let whole: HashSet<String> = places.iter().filter_map(|(_, place)| place.target()).collect();
    let mut found = BTreeMap::new();
    for (id, place) in places {
        let main = place.target();
        let exact = targets.iter().find(|target| main.as_deref() == Some(target.name));
        let held: HashSet<String> = place.holds.iter().map(|key| format!("{}:{key}", place.kind)).collect();
        let passed_on = || targets.iter().find(|target| target.wide && held.contains(target.name) && !whole.contains(target.name));
        if let Some(target) = exact.or_else(passed_on) {
            found.insert(*id, target.name);
        }
    }
    found
}

/// What to do about a picture of an item's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// It is there.
    Fine,
    /// A new item, made by a regrouping or a new library.
    Put,
    /// Something replaced it, for the first time in a day.
    PutBack,
    /// Something replaced it again within the day: another tool may be at it, so leave it.
    Leave,
}

/// `put`: the image tag Sonoko left the item with, and whether it was lost within the last day; none for an item it never
/// put the picture on.
pub fn keep(put: Option<(Option<&str>, bool)>, now: Option<&str>) -> Keep {
    match put {
        None => Keep::Put,
        Some((tag, _)) if tag.is_some() && tag == now => Keep::Fine,
        Some((_, false)) => Keep::PutBack,
        Some((_, true)) => Keep::Leave,
    }
}

/// How much of an anime has to be in one TMDB season for that to be its season without anyone looking.
const CERTAIN: f64 = 0.6;

/// The TMDB season an anime is, by most of its episodes. MediUX and fanart.tv count seasons TMDB's way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeasonMatch {
    pub show: i64,
    pub season: i64,
    /// The part of the anime's episodes that are in it, 0 to 1.
    pub agreement: f64,
}

impl SeasonMatch {
    /// An uncertain match is shown as such, and nothing is ever chosen by it unasked.
    pub fn is_certain(&self) -> bool {
        self.agreement >= CERTAIN
    }
}

/// `episodes`: the TMDB show and season of each of an anime's regular episodes, none for one linked to nothing.
pub fn match_season(episodes: &[Option<(i64, i64)>]) -> Option<SeasonMatch> {
    let mut counts: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for place in episodes.iter().flatten() {
        *counts.entry(*place).or_default() += 1;
    }
    let most = *counts.values().max()?;
    // Of two alike the first season.
    let ((show, season), count) = counts.into_iter().find(|(_, count)| *count == most)?;
    Some(SeasonMatch { show, season, agreement: count as f64 / episodes.len() as f64 })
}

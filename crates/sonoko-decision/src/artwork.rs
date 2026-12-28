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
    Movie,
    Collection,
}

/// A Jellyfin item, as far as these rules read it.
#[derive(Debug, Clone)]
pub struct Item {
    pub id: String,
    pub kind: ItemKind,
    /// A season's number (0: specials).
    pub number: Option<i64>,
    /// A season's show.
    pub show_id: Option<String>,
    /// `Custom` on shows and seasons, `Shoko Episode` on films, `ShokoSeries` on collections made from a series.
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
                ItemKind::Show | ItemKind::Collection => {}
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
            ItemKind::Movie => ["AnidbMovie", "ShokoMovie", "TmdbMovie"],
            ItemKind::Collection => ["ShokoCollection", "ShokoCollection", "TmdbCollection"],
        };
        let show_id = match item.kind {
            ItemKind::Show => Some(item.id.as_str()),
            ItemKind::Season => item.show_id.as_deref(),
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

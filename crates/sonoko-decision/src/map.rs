//! Map a parsed release to AniDB episodes (bible, "Map to AniDB episodes"): title → franchise and entry candidates,
//! entry choice by entry title or season hint, numbers resolved natively, by season or as absolute numbers across
//! the main line, the group-and-CRC shortcut for files Shoko already has, and a 0–1 confidence.
//!
//! Pure: the caller loads a [`Catalog`] from the store.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use sonoko_parser::anime::{AnimeRelease, SpecialKind, strip_season_suffix};

/// AniDB episode types.
pub const REGULAR: i32 = 1;
pub const SPECIAL: i32 = 2;
pub const CREDITS: i32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeInfo {
    pub eid: i64,
    pub ep_type: i32,
    pub number: i32,
    /// Absolute number across the franchise's main line (regular episodes of numbered seasons).
    pub absolute: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntryInfo {
    pub aid: i64,
    /// `tv`, `web`, `ova`, `tv_special`, `movie`, ...
    pub kind: String,
    /// Set for main-line seasons.
    pub season_number: Option<i32>,
    /// The entry's own AniDB titles.
    pub titles: Vec<String>,
    pub episodes: Vec<EpisodeInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FranchiseInfo {
    pub franchise_id: i64,
    /// The franchise title, its override, search aliases and learned aliases.
    pub titles: Vec<String>,
    pub entries: Vec<EntryInfo>,
}

/// A file Shoko has already identified.
#[derive(Debug, Clone, PartialEq)]
pub struct KnownFile {
    pub group: String,
    pub crc32: String,
    pub aid: i64,
    pub eids: Vec<i64>,
}

/// Everything mapping looks at, indexed by normalised title.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    franchises: Vec<FranchiseInfo>,
    known_files: Vec<KnownFile>,
    /// normalised title → (franchise index, entry index or None for a franchise-level title).
    titles: HashMap<String, Vec<(usize, Option<usize>)>>,
}

impl Catalog {
    /// The same catalog without the files known by checksum, for judging whether such a file's own link is right.
    #[must_use]
    pub fn without_files(mut self) -> Self {
        self.known_files.clear();
        self
    }

    pub fn new(franchises: Vec<FranchiseInfo>, known_files: Vec<KnownFile>) -> Self {
        let mut titles: HashMap<String, Vec<(usize, Option<usize>)>> = HashMap::new();
        for (f, franchise) in franchises.iter().enumerate() {
            for title in &franchise.titles {
                push_unique(titles.entry(normalize_title(title)).or_default(), (f, None));
            }
            for (e, entry) in franchise.entries.iter().enumerate() {
                for title in &entry.titles {
                    push_unique(titles.entry(normalize_title(title)).or_default(), (f, Some(e)));
                }
            }
        }
        titles.remove("");
        Self { franchises, known_files, titles }
    }

    pub fn franchises(&self) -> &[FranchiseInfo] {
        &self.franchises
    }
}

fn push_unique<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Lower case, accents folded, punctuation to spaces, season words dropped (`Title: 2nd Season!` → `title`).
pub fn normalize_title(title: &str) -> String {
    let stripped = strip_season_suffix(title);
    let folded: String = stripped.chars().flat_map(char::to_lowercase).map(fold_accent).collect();
    let spaced: String = folded.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn fold_accent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
        'ý' | 'ÿ' => 'y',
        '×' => 'x',
        other => other,
    }
}

/// How the numbers were resolved, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Resolved {
    /// Group and CRC match a file Shoko has.
    KnownFile,
    /// The indexer tagged it with AniDB IDs (Anime Tosho).
    AniDbId,
    /// The title named the entry, the number fits it.
    Native,
    /// The franchise title plus a season token or season words.
    SeasonHint,
    /// The franchise title with a number past the first season: counted across the main line.
    Absolute,
    /// No episode numbers: the whole entry.
    Batch,
    /// A special, OVA, movie or credits release.
    Special,
    /// Could not be placed; needs manual mapping.
    Unplaced,
}

impl Resolved {
    fn weight(self) -> f64 {
        match self {
            Resolved::KnownFile | Resolved::AniDbId | Resolved::Native => 1.0,
            Resolved::SeasonHint => 0.95,
            Resolved::Absolute | Resolved::Batch => 0.9,
            Resolved::Special => 0.85,
            Resolved::Unplaced => 0.3,
        }
    }
}

/// One place a release may belong.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mapping {
    pub franchise_id: i64,
    pub aid: i64,
    pub eids: Vec<i64>,
    pub resolved: Resolved,
    pub title_score: f64,
    pub confidence: f64,
    /// Why it could not be placed, for [`Resolved::Unplaced`].
    pub note: Option<String>,
}

/// Where a release belongs, best first. Empty when its title matches nothing.
pub fn map_release(catalog: &Catalog, release: &AnimeRelease) -> Vec<Mapping> {
    if let (Some(group), Some(crc)) = (&release.group, &release.crc32)
        && let Some(file) =
            catalog.known_files.iter().find(|file| file.group.eq_ignore_ascii_case(group) && file.crc32.eq_ignore_ascii_case(crc))
        && let Some(franchise) = catalog.franchises.iter().find(|franchise| franchise.entries.iter().any(|entry| entry.aid == file.aid))
    {
        return vec![Mapping {
            franchise_id: franchise.franchise_id,
            aid: file.aid,
            eids: file.eids.clone(),
            resolved: Resolved::KnownFile,
            title_score: 1.0,
            confidence: 1.0,
            note: None,
        }];
    }

    let mut out: Vec<Mapping> = Vec::new();
    for (f, entry, score) in candidates(catalog, &release.title_raw) {
        let franchise = &catalog.franchises[f];
        if let Some(mut mapping) = resolve(franchise, entry, release) {
            mapping.title_score = score;
            mapping.confidence = (score * mapping.resolved.weight() * 1000.0).round() / 1000.0;
            if mapping.resolved == Resolved::Batch && mapping.note.is_some() {
                mapping.confidence = mapping.confidence.min(NOT_THE_MOVIE);
            }
            if !out.iter().any(|have| have.franchise_id == mapping.franchise_id && have.aid == mapping.aid && have.eids == mapping.eids) {
                out.push(mapping);
            }
        }
    }
    out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    out
}

/// How sure a season's batch is to be a movie's: shown, never grabbed automatically.
const NOT_THE_MOVIE: f64 = 0.6;
/// How sure a mapping from AniDB tags is when the title's own numbers cannot be read inside the tagged entry.
const TAG_ONLY: f64 = 0.9;
/// How sure it is when the title points elsewhere: shown, never grabbed automatically.
const TAG_DISAGREES: f64 = 0.6;

/// Where a release belongs by the AniDB IDs its indexer tagged it with (Anime Tosho's `anidb_aid` and `anidb_eid`).
/// The tags are guessed by the indexer, so the title's numbers are read inside the tagged entry as a check: agreeing,
/// the mapping is certain; with no numbers to read (or none that fit), the tagged episode is taken a little less
/// surely; disagreeing, the tag wins but the release is marked uncertain. `None` when the tagged anime is not in the
/// library, or nothing places it.
pub fn map_by_ids(catalog: &Catalog, release: &AnimeRelease, aid: i64, eid: Option<i64>) -> Option<Mapping> {
    let (f, e) = catalog
        .franchises
        .iter()
        .enumerate()
        .find_map(|(f, franchise)| franchise.entries.iter().position(|entry| entry.aid == aid).map(|e| (f, e)))?;
    let franchise = &catalog.franchises[f];
    let entry = &franchise.entries[e];
    let tagged = eid.filter(|eid| entry.episodes.iter().any(|episode| episode.eid == *eid));
    let by_title = resolve(franchise, Some(e), release).filter(|mapping| mapping.aid == aid && !mapping.eids.is_empty());
    let (eids, confidence, note) = match (tagged, by_title) {
        (None, Some(by_title)) if by_title.note.is_some() => (by_title.eids, NOT_THE_MOVIE, by_title.note),
        (None, Some(by_title)) => (by_title.eids, 1.0, None),
        (Some(eid), Some(by_title)) if by_title.eids.contains(&eid) => (by_title.eids, 1.0, None),
        (Some(eid), Some(by_title)) => (
            vec![eid],
            TAG_DISAGREES,
            Some(format!("tagged as AniDB episode {eid}, but the title reads as {} other episode(s)", by_title.eids.len())),
        ),
        (Some(eid), None) => (vec![eid], TAG_ONLY, None),
        (None, None) => return None,
    };
    Some(Mapping { franchise_id: franchise.franchise_id, aid, eids, resolved: Resolved::AniDbId, title_score: 1.0, confidence, note })
}

/// Title matches: (franchise index, entry index when an entry's own title matched, score).
fn candidates(catalog: &Catalog, title_raw: &str) -> Vec<(usize, Option<usize>, f64)> {
    let wanted = normalize_title(title_raw);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(usize, Option<usize>, f64)> = Vec::new();
    if let Some(hits) = catalog.titles.get(&wanted) {
        found.extend(hits.iter().map(|(f, e)| (*f, *e, 1.0)));
    }
    if found.is_empty() {
        // Close titles: most words shared (`Frieren Beyond Journeys End` vs `Frieren Beyond Journey's End`).
        let words: BTreeSet<&str> = wanted.split(' ').collect();
        for (title, hits) in &catalog.titles {
            let theirs: BTreeSet<&str> = title.split(' ').collect();
            let shared = words.intersection(&theirs).count();
            #[allow(clippy::cast_precision_loss)]
            let jaccard = shared as f64 / words.union(&theirs).count().max(1) as f64;
            if jaccard >= 0.75 {
                let score = 0.6 + 0.3 * jaccard;
                found.extend(hits.iter().map(|(f, e)| (*f, *e, score)));
            }
        }
    }
    // An entry-level hit beats a franchise-level hit for the same franchise.
    found.sort_by(|a, b| b.2.total_cmp(&a.2).then(b.1.is_some().cmp(&a.1.is_some())));
    found
}

fn mapping(franchise: &FranchiseInfo, entry: &EntryInfo, eids: Vec<i64>, resolved: Resolved) -> Mapping {
    Mapping { franchise_id: franchise.franchise_id, aid: entry.aid, eids, resolved, title_score: 0.0, confidence: 0.0, note: None }
}

fn unplaced(franchise: &FranchiseInfo, entry: &EntryInfo, note: &str) -> Mapping {
    Mapping { note: Some(note.to_string()), ..mapping(franchise, entry, Vec::new(), Resolved::Unplaced) }
}

fn main_line(franchise: &FranchiseInfo) -> Vec<&EntryInfo> {
    let mut seasons: Vec<&EntryInfo> = franchise.entries.iter().filter(|entry| entry.season_number.is_some()).collect();
    seasons.sort_by_key(|entry| entry.season_number);
    seasons
}

fn regular(entry: &EntryInfo, number: i32) -> Option<i64> {
    entry.episodes.iter().find(|episode| episode.ep_type == REGULAR && episode.number == number).map(|episode| episode.eid)
}

fn resolve(franchise: &FranchiseInfo, entry_index: Option<usize>, release: &AnimeRelease) -> Option<Mapping> {
    let seasons = main_line(franchise);
    let season = release.season.or(release.season_hint);
    let season_entry = season.and_then(|season| seasons.iter().copied().find(|entry| entry.season_number == Some(season)));
    // An entry named by a title its season shares with the franchise (`Title` is S1 and the franchise) yields to a
    // season the release names (`Title S2`).
    let named_entry = entry_index
        .map(|e| &franchise.entries[e])
        .filter(|entry| !matches!((entry.season_number, season), (Some(own), Some(named)) if own != named));
    // The entry: the one the title named, else the season the release names, else the first season.
    let (entry, by_hint) = match (named_entry, season_entry) {
        (Some(entry), _) => (entry, false),
        (None, Some(entry)) => (entry, true),
        (None, None) if season.is_some() && season != Some(1) => return None,
        (None, None) => (seasons.first().copied().or(franchise.entries.first())?, false),
    };

    if let Some(kind) = release.special {
        return Some(resolve_special(franchise, entry, release, kind));
    }

    if release.episodes.is_empty() {
        let eids: Vec<i64> = entry.episodes.iter().filter(|episode| episode.ep_type == REGULAR).map(|episode| episode.eid).collect();
        // `Title S01 (01-03)` under a movie's title is the series beside it (shorts, a prologue), which AniDB may list among
        // the movie's extras.
        let note = (entry.kind == "movie" && release.season.is_some())
            .then(|| "named as a season, but this is a movie: it may hold the movie's extra episodes".to_string());
        return (!eids.is_empty()).then(|| Mapping { note, ..mapping(franchise, entry, eids, Resolved::Batch) });
    }

    // Native (or by season hint): every number inside the entry's regular range.
    let native: Option<Vec<i64>> = release.episodes.iter().map(|number| regular(entry, *number)).collect();
    if let Some(eids) = native {
        let resolved = if by_hint { Resolved::SeasonHint } else { Resolved::Native };
        return Some(mapping(franchise, entry, eids, resolved));
    }

    // Absolute across the main line, when nothing named a season.
    if named_entry.is_none() && !by_hint && season.is_none_or(|season| season == 1) {
        let mut eids = Vec::new();
        let mut aid = None;
        for number in &release.episodes {
            let found = seasons
                .iter()
                .flat_map(|entry| entry.episodes.iter().map(move |episode| (entry.aid, episode)))
                .find(|(_, episode)| episode.ep_type == REGULAR && episode.absolute == Some(*number));
            let (entry_aid, episode) = found?;
            aid.get_or_insert(entry_aid);
            eids.push(episode.eid);
        }
        let aid = aid?;
        let entry = franchise.entries.iter().find(|entry| entry.aid == aid)?;
        return Some(mapping(franchise, entry, eids, Resolved::Absolute));
    }
    None
}

fn resolve_special(franchise: &FranchiseInfo, entry: &EntryInfo, release: &AnimeRelease, kind: SpecialKind) -> Mapping {
    if kind == SpecialKind::Decimal {
        return unplaced(franchise, entry, "a fractional episode number: its special's placement is not known, map it by hand");
    }
    if kind.is_credits() {
        let eids: Vec<i64> = entry.episodes.iter().filter(|episode| episode.ep_type == CREDITS).map(|episode| episode.eid).collect();
        return if eids.is_empty() {
            unplaced(franchise, entry, "credits (NCOP/NCED) the entry does not list")
        } else {
            mapping(franchise, entry, eids, Resolved::Special)
        };
    }
    // A movie or OVA entry named by its own title: its regular episodes.
    let own_kind = matches!((kind, entry.kind.as_str()), (SpecialKind::Movie, "movie") | (SpecialKind::Ova | SpecialKind::Oad, "ova"));
    if own_kind || entry.season_number.is_none() {
        let numbers: Vec<i32> = if release.episodes.is_empty() { vec![1] } else { release.episodes.clone() };
        if let Some(eids) = numbers.iter().map(|number| regular(entry, *number)).collect::<Option<Vec<_>>>() {
            return mapping(franchise, entry, eids, Resolved::Special);
        }
    }
    // Otherwise the entry's specials (type 2), by number.
    let numbers: Vec<i32> = if release.episodes.is_empty() { vec![1] } else { release.episodes.clone() };
    let eids: Option<Vec<i64>> = numbers
        .iter()
        .map(|number| {
            entry.episodes.iter().find(|episode| episode.ep_type == SPECIAL && episode.number == *number).map(|episode| episode.eid)
        })
        .collect();
    match eids {
        Some(eids) => mapping(franchise, entry, eids, Resolved::Special),
        None => unplaced(franchise, entry, "a special the entry does not list under that number"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonoko_parser::parse_release;

    /// A franchise of three seasons: 12 + 13 + 12 episodes, with titles for the franchise and each season.
    fn fixture() -> Catalog {
        let mut next_eid = 1000;
        let mut absolute = 0;
        let mut entries = Vec::new();
        for (index, (aid, count, title)) in
            [(1, 12, "Kaiju Gakuen"), (2, 13, "Kaiju Gakuen Ni"), (3, 12, "Kaiju Gakuen: Final Chapter")].into_iter().enumerate()
        {
            let mut episodes = Vec::new();
            for number in 1..=count {
                absolute += 1;
                next_eid += 1;
                episodes.push(EpisodeInfo { eid: next_eid, ep_type: REGULAR, number, absolute: Some(absolute) });
            }
            next_eid += 1;
            episodes.push(EpisodeInfo { eid: next_eid, ep_type: SPECIAL, number: 1, absolute: None });
            next_eid += 1;
            episodes.push(EpisodeInfo { eid: next_eid, ep_type: CREDITS, number: 1, absolute: None });
            entries.push(EntryInfo {
                aid,
                kind: "tv".into(),
                season_number: Some(i32::try_from(index).unwrap() + 1),
                titles: vec![title.to_string()],
                episodes,
            });
        }
        entries.push(EntryInfo {
            aid: 4,
            kind: "movie".into(),
            season_number: None,
            titles: vec!["Kaiju Gakuen the Movie".into(), "GROTESKAIJU".into()],
            episodes: vec![EpisodeInfo { eid: 5000, ep_type: REGULAR, number: 1, absolute: None }],
        });
        let franchise = FranchiseInfo { franchise_id: 7, titles: vec!["Kaiju Gakuen".into(), "Monster School".into()], entries };
        let known = vec![KnownFile { group: "Known".into(), crc32: "DEADBEEF".into(), aid: 2, eids: vec![1015] }];
        Catalog::new(vec![franchise], known)
    }

    fn eid(catalog: &Catalog, aid: i64, number: i32) -> i64 {
        let entry = catalog.franchises()[0].entries.iter().find(|entry| entry.aid == aid).unwrap();
        regular(entry, number).unwrap()
    }

    fn best(catalog: &Catalog, title: &str) -> Mapping {
        let release = parse_release(title).unwrap_or_else(|| panic!("{title} parses"));
        map_release(catalog, &release).into_iter().next().unwrap_or_else(|| panic!("{title} maps ({release:?})"))
    }

    #[test]
    fn absolute_numbers_walk_the_main_line() {
        let c = fixture();
        for (title, aid, number) in [
            ("[Group] Kaiju Gakuen - 05 [1080p]", 1, 5),
            ("[Group] Kaiju Gakuen - 12 [1080p]", 1, 12),
            ("[Group] Kaiju Gakuen - 13 [1080p]", 2, 1),
            ("[Group] Kaiju Gakuen - 17 [1080p]", 2, 5),
            ("[Group] Kaiju Gakuen - 25 [1080p]", 2, 13),
            ("[Group] Kaiju Gakuen - 26 [1080p]", 3, 1),
            ("[Group] Kaiju Gakuen - 37 [1080p]", 3, 12),
            ("[Group] Monster School - 30 [1080p]", 3, 5),
        ] {
            let m = best(&c, title);
            assert_eq!((m.aid, m.eids.clone()), (aid, vec![eid(&c, aid, number)]), "{title}");
            let expected = if aid == 1 { Resolved::Native } else { Resolved::Absolute };
            assert_eq!(m.resolved, expected, "{title}");
        }
        assert!(map_release(&c, &parse_release("[Group] Kaiju Gakuen - 38 [1080p]").unwrap()).is_empty());
    }

    #[test]
    fn season_hints_pick_the_entry() {
        let c = fixture();
        for (title, aid, number, resolved) in [
            ("[Group] Kaiju Gakuen S2 - 05 [1080p]", 2, 5, Resolved::SeasonHint),
            ("[Group] Kaiju Gakuen 2nd Season - 05 [1080p]", 2, 5, Resolved::SeasonHint),
            ("Kaiju Gakuen S03E04 1080p WEB H264-GRP", 3, 4, Resolved::SeasonHint),
            ("[Group] Kaiju Gakuen Ni - 05 [1080p]", 2, 5, Resolved::Native),
            ("[Group] Kaiju Gakuen - Final Chapter - 07 [1080p]", 3, 7, Resolved::Native),
        ] {
            let m = best(&c, title);
            assert_eq!((m.aid, m.eids.clone(), m.resolved), (aid, vec![eid(&c, aid, number)], resolved), "{title}");
        }
        // A season the franchise does not have.
        assert!(map_release(&c, &parse_release("[Group] Kaiju Gakuen S5 - 05 [1080p]").unwrap()).is_empty());
    }

    #[test]
    fn batches_specials_and_known_files() {
        let c = fixture();
        let batch = best(&c, "[Group] Kaiju Gakuen Ni (BD 1080p) [Batch]");
        assert_eq!((batch.aid, batch.eids.len(), batch.resolved), (2, 13, Resolved::Batch));
        let movie = best(&c, "[Group] Kaiju Gakuen the Movie [BD 1080p]");
        assert_eq!((movie.aid, movie.eids.clone()), (4, vec![5000]));
        // A season under the movie's name isn't the movie for sure.
        let shorts = best(&c, "[Trix] GROTESKAIJU S01 (01-03 Batch) 1080p NF WEB-DL AV1 (Dual-Audio)");
        assert_eq!((shorts.eids.clone(), shorts.confidence, shorts.note.is_some()), (vec![5000], 0.6, true));
        let tagged = map_by_ids(&c, &parse_release("[Trix] GROTESKAIJU S01 (01-03 Batch) 1080p").unwrap(), 4, None).unwrap();
        assert_eq!((tagged.eids, tagged.confidence), (vec![5000], 0.6));
        let ova = best(&c, "[Group] Kaiju Gakuen Ni - OVA [1080p]");
        assert_eq!((ova.aid, ova.resolved), (2, Resolved::Special));
        let recap = best(&c, "[Group] Kaiju Gakuen - 12.5 [1080p] [AAAABBBB]");
        assert_eq!(recap.resolved, Resolved::Unplaced);
        assert!(recap.confidence < 0.85);
        let known = best(&c, "[Known] Something Else - 99 [1080p] [DEADBEEF]");
        assert_eq!((known.eids.clone(), known.confidence, known.resolved), (vec![1015], 1.0, Resolved::KnownFile));
    }

    #[test]
    fn close_titles_score_lower() {
        let c = fixture();
        let m = best(&c, "[Group] Kaiju Gakuen Ni Extra - 05 [1080p]");
        assert!(m.confidence < 1.0 && m.confidence > 0.6, "{m:?}");
        assert_eq!(normalize_title("Frieren: Beyond Journey’s End 2nd Season"), "frieren beyond journey s end");
    }
}

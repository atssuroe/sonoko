//! Whether Shoko linked a file to the right AniDB episode, judged from the file's name and its neighbours' names.
//!
//! Numbers in names are never compared with AniDB directly: a second season numbered `S02E13`–`S02E24` is right on
//! episodes 1–12. What counts is whether a file follows the files around it, and what episode its name titles.
//!
//! - **Title.** The episode title in the name equals the title of one episode, and of no other.
//! - **Offset.** Filename number minus AniDB number, as most of the nearest files numbered the same way have it.
//! - **Gap.** The episode the evidence points to has no whole file.
//!
//! Pure, like the rest of this crate: callers bring the files and episodes, and decide what to do about a verdict.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde::Serialize;

use crate::map::fold_accent;

/// AniDB's type of a regular episode. Only these are judged; credits, trailers and specials are numbered apart.
pub const REGULAR: i64 = 1;
const SPECIAL: i64 = 2;
/// How many of the nearest files are asked for the offset.
const NEAREST: usize = 10;
/// The offset counts as known when this many of them agree…
const AGREE: usize = 3;
/// …and they are this share of those asked, in percent.
const SHARE: usize = 80;

/// A file Shoko has, as the detection needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkFile {
    pub id: i64,
    /// The file's name now, without its folder.
    pub name: String,
    /// The name it was released under, when Shoko knows it.
    pub original_name: Option<String>,
    pub folder: String,
    /// The episodes Shoko links it to, and how much of each it holds (percent).
    pub episodes: Vec<(i64, i64)>,
}

/// One episode of the anime.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkEpisode {
    pub eid: i64,
    /// AniDB's type: 1 regular, 2 special, 3 credits, …
    pub kind: i64,
    pub number: i64,
    pub titles: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Linked to the wrong episode; the right one has no file.
    Mislink,
    /// Linked to the wrong episode; the right one has a file already, so this is a duplicate of it.
    MislinkSpare,
    /// Shares its episode, and the evidence disagrees or says nothing.
    Review,
    /// The evidence confirms the link.
    Fits,
    /// Nothing to go by. Not a finding.
    Unknown,
}

impl Outcome {
    pub fn is_mislink(self) -> bool {
        matches!(self, Self::Mislink | Self::MislinkSpare)
    }

    /// Whether no file of the episode may move while this stands.
    pub fn is_suspect(self) -> bool {
        self.is_mislink() || self == Self::Review
    }
}

/// What the nearest files say about the numbering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offset {
    pub value: i64,
    pub agree: usize,
    pub compared: usize,
}

/// What a verdict rests on.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    /// The number in the name.
    pub number: Option<i64>,
    /// The episode title found in the name.
    pub title: Option<String>,
    /// The episode that title names.
    pub title_eid: Option<i64>,
    pub offset: Option<Offset>,
    /// The episode the offset points to, when AniDB has it.
    pub offset_eid: Option<i64>,
    /// The number equals the linked episode's own, used only when no offset is known.
    pub same_number: bool,
    /// The proposed episode has no whole file.
    pub gap: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub file_id: i64,
    /// The episode Shoko links the file to.
    pub eid: i64,
    pub outcome: Outcome,
    /// The episode it seems to be.
    pub proposed: Option<i64>,
    /// Another file holds the whole of the same episode.
    pub shared: bool,
    pub evidence: Evidence,
    /// Why, in words.
    pub reason: String,
}

// ── Reading names ───────────────────────────────────────────────────────────

/// How a name is numbered. Only files numbered alike are compared.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Style {
    season: Option<i32>,
    special: bool,
}

#[derive(Debug, Clone)]
struct Name {
    style: Style,
    number: Option<i64>,
    /// Holds several episodes, by its name.
    several: bool,
    /// What may be the episode's title, each way it can be cut.
    titles: Vec<String>,
}

struct Rules {
    tokens: [Regex; 4],
    junk: Regex,
    generic: Regex,
    version: Regex,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let rule = |text: &str| Regex::new(text).expect("the rule compiles");
    Rules {
        // The episode token, surest first. The title follows it.
        tokens: [
            rule(r"(?i)(?<![0-9a-z])S\d{1,2}[ .]?E\d{1,4}(?:[ .]?v\d+)?(?![0-9a-z])"),
            rule(r"(?i)(?<![0-9a-z])\d{1,2}x\d{1,4}(?:v\d+)?(?![0-9a-z])"),
            rule(r"(?i)(?<![0-9a-z])(?:E|Ep|Episode|#)[ .]?\d{1,4}(?:v\d+)?(?![0-9a-z])"),
            rule(r"(?i)(?<= - )\d{1,4}(?:v\d+)?(?![0-9a-z])"),
        ],
        junk: rule(
            r"(?i)[\[\](){}]| - |(?<![0-9a-z])(?:2160p|1080[pi]|720p|576p|540p|480[pi]|4k|uhd|web|web-?dl|web-?rip|blu-?ray|bd|bdrip|brrip|dvd|dvd-?rip|hdtv|tvrip|sdtv|[xh][ .]?26[45]|hevc|avc|xvid|divx|av1|10-?bits?|8-?bits?|aac|flac|ac3|opus|dts|dual[ .-]audio|multi|repack|proper|remux|amzn|cr|nf|dsnp|hulu|hidive|uncensored|uncut|dubbed|subbed|v\d)(?![0-9a-z])",
        ),
        generic: rule(r"^(?:(?:episode|ep|part|chapter|act|volume|vol|story|dai) )?(?:\d+|[ivx]+|tba|tbd|unknown|untitled)?(?: wa| kai)?$"),
        version: rule(r"(?i)(?<=[0-9])v\d+(?![0-9a-z])"),
    }
});

/// A title for comparing: case, accents and punctuation gone. Unlike [`crate::map::normalize_title`] it keeps words such as
/// `Part 2`, which tell two episodes apart.
pub fn normalize(title: &str) -> String {
    let folded: String = title.replace('&', " and ").chars().flat_map(char::to_lowercase).map(fold_accent).collect();
    let spaced: String =
        folded.chars().filter(|c| !matches!(c, '\'' | '’' | '‘' | '`' | 'ʼ')).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A title that names no episode in particular: `Episode 12`, `12`, `TBA`.
fn is_generic(normal: &str) -> bool {
    normal.chars().count() < 3 || RULES.generic.is_match(normal).unwrap_or(false)
}

/// The name without its extension, dots and underscores as spaces when it uses them for that.
fn words(name: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, extension)) if (2..=4).contains(&extension.len()) && extension.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => name,
    };
    let stem = stem.replace('_', " ");
    if stem.contains(' ') { stem } else { stem.replace('.', " ") }
}

fn read(name: &str) -> Name {
    let text = words(name);
    let parsed = sonoko_parser::parse_release(name);
    let number = parsed.as_ref().filter(|parsed| parsed.episodes.len() == 1).map(|parsed| i64::from(parsed.episodes[0]));
    let rest = RULES.tokens.iter().find_map(|token| token.find_iter(&text).filter_map(Result::ok).last()).map(|found| &text[found.end()..]);
    let mut titles = Vec::new();
    if let Some(rest) = rest {
        let rest = rest.trim_start_matches([' ', '-', '.', ':']);
        let cuts = RULES.junk.find_iter(rest).filter_map(Result::ok).map(|found| found.start()).chain([rest.len()]);
        for cut in cuts {
            let title = normalize(&rest[..cut]);
            if !is_generic(&title) && !titles.contains(&title) {
                titles.push(title);
            }
        }
    }
    Name {
        style: Style {
            season: parsed.as_ref().and_then(|parsed| parsed.season),
            special: parsed.as_ref().is_some_and(|parsed| parsed.special.is_some()),
        },
        number,
        several: parsed.as_ref().is_some_and(|parsed| parsed.episodes.len() > 1),
        titles,
    }
}

/// The version a name gives: `v2` after the number, or 2 for a REPACK or PROPER. 1 when it gives none.
pub fn name_version(name: &str) -> i64 {
    let parsed = sonoko_parser::parse_release(name);
    let parsed = parsed.map_or(1, |parsed| i64::from(parsed.version.max(parsed.quality.revision.version)));
    let text = words(name);
    let written = RULES.version.find_iter(&text).filter_map(Result::ok).filter_map(|found| found.as_str()[1..].parse::<i64>().ok());
    parsed.max(written.filter(|version| *version < 10).max().unwrap_or(1))
}

// ── Evidence ────────────────────────────────────────────────────────────────

/// A library file that can tell the numbering: one whole regular episode, one number in its name.
struct Neighbour {
    file: i64,
    folder: String,
    style: Style,
    number: i64,
    offset: i64,
}

/// What an anime's episodes and files say, ready to be asked about one name at a time.
struct Anime<'a> {
    episodes: HashMap<i64, &'a LinkEpisode>,
    regular: HashMap<i64, i64>,
    /// Normalised title → the one regular episode it names.
    titles: HashMap<String, i64>,
    neighbours: Vec<Neighbour>,
}

/// What the evidence points at: nothing, one episode, or several that disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Points {
    Nowhere,
    At(i64),
    Apart,
}

impl Points {
    fn of(found: impl Iterator<Item = i64>) -> Self {
        let found: HashSet<i64> = found.collect();
        match found.len() {
            0 => Self::Nowhere,
            1 => Self::At(found.into_iter().next().unwrap_or_default()),
            _ => Self::Apart,
        }
    }

    fn eid(self) -> Option<i64> {
        if let Self::At(eid) = self { Some(eid) } else { None }
    }
}

/// The episode a file holds whole, when that is the one regular episode it holds at all.
fn whole_episode(file: &LinkFile, episodes: &HashMap<i64, &LinkEpisode>) -> Option<i64> {
    let [(eid, percent)] = file.episodes[..] else { return None };
    (percent >= 100 && episodes.get(&eid).is_some_and(|episode| episode.kind == REGULAR)).then_some(eid)
}

fn names(name: &str, original: Option<&str>) -> Vec<Name> {
    let original = original.filter(|original| *original != name && !original.trim().is_empty());
    [Some(name), original].into_iter().flatten().map(read).collect()
}

impl<'a> Anime<'a> {
    fn new(files: &[LinkFile], episodes: &'a [LinkEpisode]) -> Self {
        let by_eid: HashMap<i64, &LinkEpisode> = episodes.iter().map(|episode| (episode.eid, episode)).collect();
        let regular = episodes.iter().filter(|episode| episode.kind == REGULAR).map(|episode| (episode.number, episode.eid)).collect();
        let mut named: HashMap<String, HashSet<i64>> = HashMap::new();
        for episode in episodes.iter().filter(|episode| episode.kind == REGULAR || episode.kind == SPECIAL) {
            for title in episode.titles.iter().map(|title| normalize(title)).filter(|title| !is_generic(title)) {
                named.entry(title).or_default().insert(episode.eid);
            }
        }
        let titles = named
            .into_iter()
            .filter(|(_, eids)| eids.len() == 1)
            .filter_map(|(title, eids)| Some((title, eids.into_iter().next()?)))
            .filter(|(_, eid)| by_eid[eid].kind == REGULAR)
            .collect();
        let mut neighbours = Vec::new();
        for file in files {
            let Some(eid) = whole_episode(file, &by_eid) else { continue };
            // A file counts once for each way of numbering, so its two names never outvote others.
            let mut seen: Vec<Style> = Vec::new();
            for name in names(&file.name, file.original_name.as_deref()) {
                let Some(number) = name.number.filter(|_| !seen.contains(&name.style)) else { continue };
                seen.push(name.style.clone());
                let offset = number - by_eid[&eid].number;
                neighbours.push(Neighbour { file: file.id, folder: file.folder.clone(), style: name.style, number, offset });
            }
        }
        Self { episodes: by_eid, regular, titles, neighbours }
    }

    /// The offset of the files nearest `number`, when enough of them agree. Files in the same folder are asked first; when
    /// it holds too few (each download in a folder of its own), all of the anime's files are.
    fn offset(&self, judged: Option<i64>, folder: Option<&str>, style: &Style, number: i64) -> Option<Offset> {
        let alike: Vec<&Neighbour> = self.neighbours.iter().filter(|other| Some(other.file) != judged && other.style == *style).collect();
        let mut asked: Vec<&Neighbour> = alike.iter().copied().filter(|other| folder == Some(other.folder.as_str())).collect();
        if asked.len() < AGREE {
            asked = alike;
        }
        asked.sort_by_key(|other| ((other.number - number).abs(), other.number, other.file));
        asked.truncate(NEAREST);
        let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
        for other in &asked {
            *counts.entry(other.offset).or_default() += 1;
        }
        let (value, agree) = counts.into_iter().max_by_key(|(_, count)| *count)?;
        (agree >= AGREE && agree * 100 >= asked.len() * SHARE).then_some(Offset { value, agree, compared: asked.len() })
    }

    /// Everything the names say: what the title and the offset point at, and the details.
    fn ask(&self, names: &[Name], judged: Option<i64>, folder: Option<&str>) -> (Points, Points, Evidence) {
        let mut evidence = Evidence { number: names.iter().find_map(|name| name.number), ..Evidence::default() };
        let mut titled = Vec::new();
        let mut placed = Vec::new();
        for name in names {
            if let Some((title, eid)) = name.titles.iter().find_map(|title| Some((title, *self.titles.get(title)?))) {
                if evidence.title.is_none() {
                    evidence.title = self.episodes[&eid].titles.iter().find(|own| normalize(own) == *title).cloned();
                }
                titled.push(eid);
            }
            if let Some(number) = name.number
                && let Some(offset) = self.offset(judged, folder, &name.style, number)
            {
                let eid = self.regular.get(&(number - offset.value)).copied();
                if evidence.offset.is_none() {
                    evidence.offset = Some(offset);
                    evidence.number = Some(number);
                }
                placed.extend(eid);
            }
        }
        let (title, offset) = (Points::of(titled.into_iter()), Points::of(placed.into_iter()));
        evidence.title_eid = title.eid();
        evidence.offset_eid = offset.eid();
        (title, offset, evidence)
    }

    fn number_of(&self, eid: i64) -> i64 {
        self.episodes.get(&eid).map_or(0, |episode| episode.number)
    }

    fn because(&self, evidence: &Evidence) -> String {
        let mut parts = Vec::new();
        if let (Some(title), Some(eid)) = (&evidence.title, evidence.title_eid) {
            parts.push(format!("the name has the title of episode {} (\"{title}\")", self.number_of(eid)));
        }
        if let (Some(offset), Some(eid), Some(number)) = (evidence.offset, evidence.offset_eid, evidence.number) {
            let (agree, compared) = (offset.agree, offset.compared);
            parts.push(format!(
                "numbered {number} like its neighbours, it is episode {} ({agree} of {compared} agree)",
                self.number_of(eid)
            ));
        }
        let text = parts.join(", and ");
        let mut chars = text.chars();
        chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
    }
}

// ── Verdicts ────────────────────────────────────────────────────────────────

/// Judges every file of one anime that holds one whole regular episode. `confirmed` are the links (file, episode) the user
/// says are right.
pub fn judge(files: &[LinkFile], episodes: &[LinkEpisode], confirmed: &HashSet<(i64, i64)>) -> Vec<Verdict> {
    let anime = Anime::new(files, episodes);
    let mut holders: HashMap<i64, HashSet<i64>> = HashMap::new();
    for file in files {
        for (eid, _) in file.episodes.iter().filter(|(_, percent)| *percent >= 100) {
            holders.entry(*eid).or_default().insert(file.id);
        }
    }
    let mut out = Vec::new();
    for file in files {
        let Some(eid) = whole_episode(file, &anime.episodes) else { continue };
        let names = names(&file.name, file.original_name.as_deref());
        if names.iter().any(|name| name.several) {
            continue;
        }
        let shared = holders.get(&eid).is_some_and(|files| files.len() > 1);
        let (title, offset, mut evidence) = anime.ask(&names, Some(file.id), Some(&file.folder));
        let own = anime.number_of(eid);
        // No neighbours to ask, as in a two-episode OVA: the number being the episode's own is enough to confirm a link, never to
        // doubt one.
        evidence.same_number = evidence.offset.is_none()
            && names.iter().any(|name| name.number == Some(own) && name.style.season != Some(0))
            && names.iter().filter_map(|name| name.number).all(|number| number == own);

        let free = |proposed: i64| holders.get(&proposed).is_none_or(HashSet::is_empty);
        let mislink = |proposed: i64| if free(proposed) { Outcome::Mislink } else { Outcome::MislinkSpare };
        let (mut outcome, mut proposed) = match (title, offset) {
            (Points::At(title), Points::At(offset)) if title == offset && title != eid => (mislink(title), Some(title)),
            (Points::At(title), Points::Nowhere) if title != eid && evidence.offset.is_none() => (mislink(title), Some(title)),
            (Points::Nowhere, Points::At(offset)) if offset != eid => (mislink(offset), Some(offset)),
            (Points::At(title), Points::At(offset)) if title == offset => (Outcome::Fits, None),
            (Points::At(one), Points::Nowhere) | (Points::Nowhere, Points::At(one)) if one == eid => (Outcome::Fits, None),
            (Points::Nowhere, Points::Nowhere) if evidence.same_number => (Outcome::Fits, None),
            (Points::Nowhere, Points::Nowhere) if names.iter().all(|name| name.number.is_none()) => (Outcome::Unknown, None),
            // They disagree, or the number leads nowhere. The title is the better guess.
            _ => (Outcome::Review, title.eid().or(offset.eid()).filter(|guess| *guess != eid)),
        };
        if outcome == Outcome::Review && !shared {
            outcome = Outcome::Unknown;
        }
        if confirmed.contains(&(file.id, eid)) {
            (outcome, proposed) = (Outcome::Fits, None);
        }
        evidence.gap = proposed.is_some_and(free);
        let because = anime.because(&evidence);
        let reason = match outcome {
            Outcome::Mislink => format!("{because}; episode {} has no file", anime.number_of(proposed.unwrap_or_default())),
            Outcome::MislinkSpare => format!("{because}; episode {} has a file already", anime.number_of(proposed.unwrap_or_default())),
            Outcome::Review if title == Points::Apart || offset == Points::Apart => {
                "The file's name and its original name point to different episodes".into()
            }
            Outcome::Review if because.is_empty() => {
                format!("Shares episode {own}, and its number {} cannot be placed", evidence.number.unwrap_or_default())
            }
            Outcome::Review => format!("The evidence disagrees: {because}"),
            Outcome::Fits if confirmed.contains(&(file.id, eid)) => "You marked this link as correct".into(),
            Outcome::Fits if because.is_empty() => format!("Its number is the episode's own, {own}"),
            Outcome::Fits => because,
            Outcome::Unknown => "Nothing in the name to go by".into(),
        };
        out.push(Verdict { file_id: file.id, eid, outcome, proposed, shared, evidence, reason });
    }
    out
}

/// The files whose link is in doubt and that share their episode: no file of those episodes may move or be deleted.
pub fn suspects(verdicts: &[Verdict]) -> HashSet<i64> {
    verdicts.iter().filter(|verdict| verdict.shared && verdict.outcome.is_suspect()).map(|verdict| verdict.file_id).collect()
}

/// Where a file outside the library belongs, by the same evidence against the library's files.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub aid: i64,
    pub eid: i64,
    /// Title and offset agree, or one of them places it and the other is silent.
    pub sure: bool,
    pub evidence: Evidence,
    pub reason: String,
}

/// Places a file by its name among a franchise's anime: (aid, its library files, its episodes). `None` when no evidence
/// points at an episode, or it points at several alike.
pub fn place(name: &str, original: Option<&str>, anime: &[(i64, Vec<LinkFile>, Vec<LinkEpisode>)]) -> Option<Placement> {
    let names = names(name, original);
    if names.iter().any(|name| name.several) {
        return None;
    }
    let mut found: Vec<(u8, Placement)> = Vec::new();
    for (aid, files, episodes) in anime {
        let known = Anime::new(files, episodes);
        let (title, offset, evidence) = known.ask(&names, None, None);
        let (rank, eid) = match (title, offset) {
            (Points::At(title), Points::At(offset)) if title == offset => (3, title),
            (Points::At(title), Points::Nowhere) if evidence.offset.is_none() => (2, title),
            (Points::Nowhere, Points::At(offset)) => (2, offset),
            (Points::At(title), _) => (1, title),
            _ => continue,
        };
        let because = known.because(&evidence);
        let reason = if rank == 1 { format!("The evidence disagrees: {because}") } else { because };
        found.push((rank, Placement { aid: *aid, eid, sure: rank > 1, evidence, reason }));
    }
    let best = found.iter().map(|(rank, _)| *rank).max()?;
    let mut best: Vec<Placement> = found.into_iter().filter(|(rank, _)| *rank == best).map(|(_, placement)| placement).collect();
    if best.len() > 1 {
        // A title found beats numbering, which several seasons can share.
        best.retain(|placement| placement.evidence.title_eid.is_some());
    }
    (best.len() == 1).then(|| best.remove(0))
}

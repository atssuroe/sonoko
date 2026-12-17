//! The anime layer on top of Sonarr's parser (bible, "Parse"): season and special hints, batches, version, CRC,
//! source with streaming tags, video, audio, subtitles and flags. New patterns here use the `regex` crate.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::parse::{ParsedRelease, parse_season_title, parse_title};
use crate::quality::{
    DetectionSource, Quality, QualityModel, QualitySource, Resolution, parse_quality, parse_resolution, remove_file_extension,
};

/// The kind of non-regular episode a title names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SpecialKind {
    Ova,
    Oad,
    Ona,
    Special,
    Movie,
    Ncop,
    Nced,
    Recap,
    /// A fractional number (`05.5`).
    Decimal,
}

impl SpecialKind {
    /// Openings and endings (AniDB type 3), ignored unless credits are monitored.
    pub fn is_credits(self) -> bool {
        matches!(self, SpecialKind::Ncop | SpecialKind::Nced)
    }
}

/// Where the video came from, in the bible's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Bluray,
    Web,
    Tv,
    Dvd,
}

/// Everything Sonoko reads from a release title.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimeRelease {
    pub title: String,
    pub group: Option<String>,
    /// The title before the episode token, dots and underscores turned into spaces.
    pub title_raw: String,
    /// Episode numbers as the release gives them: absolute when `absolute`, else within `season`.
    pub episodes: Vec<i32>,
    pub absolute: bool,
    /// An explicit season token (`S02E05`, `2x05`, `S2` pack).
    pub season: Option<i32>,
    /// A season named in the title words (`2nd Season`, `II`, `Part 2`, `Cour 2`), or `season`.
    pub season_hint: Option<i32>,
    pub special: Option<SpecialKind>,
    /// The number of a fractional special (`05.5`).
    pub special_number: Option<f64>,
    pub version: u32,
    pub batch: bool,
    pub resolution: Option<i32>,
    pub source: Option<Source>,
    /// A streaming-service tag (`CR`, `NF`, `AMZN`, ...).
    pub streaming: Option<String>,
    pub video: Vec<String>,
    pub audio: Vec<String>,
    pub subs: Vec<String>,
    pub crc32: Option<String>,
    pub flags: Vec<String>,
    pub quality: QualityModel,
    /// Daily-show air date, when the title is one.
    pub air_date: Option<String>,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

struct Rules {
    fallback_episode: Regex,
    paren_group: Regex,
    not_a_group: Regex,
    tilde_range: Regex,
    season_episode_token: Regex,
    trailing_episode_word: Regex,
    crc: Regex,
    ordinal_season: Regex,
    season_word: Regex,
    roman_season: Regex,
    part_or_cour: Regex,
    trailing_s: Regex,
    special: Regex,
    batch_word: Regex,
    streaming: Regex,
    video: Vec<(Regex, &'static str)>,
    audio: Vec<(Regex, &'static str)>,
    subs: Vec<(Regex, &'static str)>,
    flags: Vec<(Regex, &'static str)>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| Rules {
    // `[Group] Title - 05v2`, `Title #05`, `Title Ep.105`, `Title E05`, `Title - 01~12`.
    fallback_episode: re(
        r"(?i)^(?:\[(?P<group>[^\]]+)\][ ._-]*)?(?P<title>.+?)[ ._]*(?:-[ ._]*|#|\bEp\.?[ ._]*|\bE)(?P<ep>\d{1,4})(?:v(?P<ver>\d))?(?:[ ._]*[-~][ ._]*(?P<ep2>\d{1,4})(?:v\d)?)?(?:[ ._\[\(]|$)",
    ),
    paren_group: re(r"^\((?P<group>[^)]+)\)"),
    // Tags that end in `-Word` (`[Multi-Subs]`, `[Dual-Audio]`) are not a release group at the end.
    not_a_group: re(r"(?i)^(?:\d{3,4}[pi]|\d{3,4}x\d{3,4}|x26[45]|hevc|avc|aac|flac|bd|web|raw|subs?|audio|dub)$"),
    tilde_range: re(r"(?:^|[ ._#-])(?P<from>\d{1,4})(?:v\d)?[ ._]*~[ ._]*(?P<to>\d{1,4})(?:v\d)?(?:[ ._\[\(]|$)"),
    season_episode_token: re(r"(?i)\bS\d{1,4}[ ._-]?E\d|\b\d{1,2}x\d{2,3}\b|\bSeason\b"),
    trailing_episode_word: re(r"(?i)[ ._-]+(?:Ep\.?|Episode|E)$"),
    crc: re(r"[\[(](?P<crc>[0-9A-Fa-f]{8})[\])]"),
    ordinal_season: re(r"(?i)\b(?P<n>\d{1,2})(?:st|nd|rd|th)[ ._]Season\b"),
    season_word: re(r"(?i)\bSeason[ ._]?(?P<n>\d{1,2})\b"),
    roman_season: re(r"[ ._](?P<n>II|III|IV|V|VI)$"),
    part_or_cour: re(r"(?i)\b(?:Part|Cour)[ ._]?(?P<n>\d)\b"),
    trailing_s: re(r"(?i)[ ._]S(?P<n>\d{1,2})$"),
    special: re(r"(?i)\b(?P<kind>OVA|OAD|ONA|Specials?|Movie|NCOP|NCED|Recap)\b|\b(?P<sp>SP)\d*\b"),
    batch_word: re(r"(?i)\b(?:Batch|Complete(?:[ ._]Series)?)\b"),
    streaming: re(r"\b(?P<tag>CR|ADN|NF|AMZN|B-Global|HIDIVE|DSNP|Baha|ABEMA|VRV|FUNi|HMAX|iT)\b"),
    video: vec![
        (re(r"(?i)\b(?:x\.?264|h\.?264|AVC)\b"), "x264"),
        (re(r"(?i)\b(?:x\.?265|h\.?265|HEVC)\b"), "x265"),
        (re(r"(?i)\bAV1\b"), "AV1"),
        (re(r"(?i)\b(?:10[ .-]?bits?|Hi10P?|10b)\b"), "10bit"),
    ],
    audio: vec![
        (re(r"(?i)\bAAC(?:[ .]?\d\.\d)?\b"), "AAC"),
        (re(r"(?i)\bFLAC\b"), "FLAC"),
        (re(r"(?i)\bOpus\b"), "Opus"),
        (re(r"(?i)\bE-?AC-?3\b|\bDDP"), "EAC3"),
        (re(r"(?i)\bAC-?3\b"), "AC3"),
        (re(r"(?i)\bDTS(?:-HD)?\b"), "DTS"),
        (re(r"(?i)\bTrueHD\b"), "TrueHD"),
        (re(r"(?i)\bDual[ ._-]?Audio\b"), "Dual Audio"),
        (re(r"(?i)\bMulti[ ._-]?Audio\b"), "Multi Audio"),
    ],
    subs: vec![
        (re(r"(?i)\bMulti[ ._-]?Subs?\b"), "Multi Subs"),
        (re(r"(?i)\bEng(?:lish)?(?:[ ._-]?Sub(?:s|bed)?)?\b"), "English"),
        (re(r"(?i)\bRAW\b"), "Raw"),
        (re(r"(?i)\bHard[ ._-]?Subs?\b"), "Hardsub"),
        (re(r"(?i)\bSoft[ ._-]?Subs?\b"), "Softsub"),
    ],
    flags: vec![
        (re(r"(?i)\bUncensored\b"), "Uncensored"),
        (re(r"(?i)\bREPACK\d*\b"), "REPACK"),
        (re(r"(?i)\bPROPER\b"), "PROPER"),
        (re(r"\b(?:END|Fin(?:al)?)\b"), "END"),
        (re(r"(?i)\bRemux\b"), "Remux"),
    ],
});

fn first_number(regex: &Regex, text: &str) -> Option<i32> {
    regex.captures(text).and_then(|found| found.name("n")).and_then(|n| match n.as_str() {
        "II" => Some(2),
        "III" => Some(3),
        "IV" => Some(4),
        "V" => Some(5),
        "VI" => Some(6),
        digits => digits.parse().ok(),
    })
}

/// The season a title's own words name (`Title 2nd Season`, `Title II`, `Title Part 2`, `Title S2`).
pub fn season_from_title(title: &str) -> Option<i32> {
    let r = &*RULES;
    let title = title.trim();
    first_number(&r.ordinal_season, title)
        .or_else(|| first_number(&r.season_word, title))
        .or_else(|| first_number(&r.trailing_s, title))
        .or_else(|| first_number(&r.part_or_cour, title))
        .or_else(|| first_number(&r.roman_season, title))
}

/// A title without its season words, for looking it up (`Title 2nd Season` → `Title`).
pub fn strip_season_suffix(title: &str) -> String {
    let r = &*RULES;
    let mut out = title.trim().to_string();
    for regex in [&r.ordinal_season, &r.season_word, &r.trailing_s, &r.part_or_cour, &r.roman_season] {
        out = regex.replace_all(&out, "").into_owned();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches([' ', '-', ':']).to_string()
}

fn tokens(rules: &[(Regex, &'static str)], text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (regex, name) in rules {
        if regex.is_match(text) && !out.iter().any(|have| have == name) {
            out.push((*name).to_string());
        }
    }
    out
}

/// Parses a release title. `None` when no title can be read at all.
pub fn parse_release(title: &str) -> Option<AnimeRelease> {
    let r = &*RULES;
    if !title.chars().any(char::is_alphanumeric) {
        return None;
    }
    let mut quality = parse_quality(title);
    // Fansub releases (`[Group] Title - 05 (1080p)`) rarely name a source and are almost always web rips; Sonarr
    // would call them HDTV. A resolution with no source word (a `.mkv` extension is no source), in a title that opens with a group, is WEB-DL
    // here.
    let trimmed = title.trim_start();
    if quality.source_detection != DetectionSource::Name
        && quality.resolution_detection == DetectionSource::Name
        && (trimmed.starts_with('[') || trimmed.starts_with('('))
    {
        quality.quality = Quality::find(QualitySource::Web, quality.quality.resolution());
    }
    let sonarr = parse_title(title);
    let mut release = match &sonarr {
        Some(parsed) => from_sonarr(title, parsed, quality),
        None => fallback(title, quality)?,
    };

    let without_extension = remove_file_extension(title).replace('_', " ");
    // `(Group) Title`: the leading group wins over anything read from the end.
    if let Some(group) = r.paren_group.captures(&without_extension).and_then(|found| found.name("group")) {
        release.group = Some(group.as_str().to_string());
    }
    if release.group.as_deref().is_some_and(|group| r.not_a_group.is_match(group)) {
        release.group = None;
    }
    absolute_from_run_together(&mut release, &without_extension);
    if release.episodes.len() == 1
        && let Some(found) = r.tilde_range.captures(&without_extension)
        && let (Ok(from), Ok(to)) = (found["from"].parse::<i32>(), found["to"].parse::<i32>())
        && from == release.episodes[0]
        && to > from
    {
        release.episodes = (from..=to).collect();
    }
    if release.group.is_none() {
        release.group = r.paren_group.captures(&without_extension).and_then(|found| found.name("group")).map(|g| g.as_str().to_string());
    }
    if release.crc32.is_none() {
        release.crc32 =
            r.crc.captures_iter(&without_extension).last().and_then(|found| found.name("crc")).map(|c| c.as_str().to_uppercase());
    }
    release.crc32 = release.crc32.map(|crc| crc.to_uppercase());
    release.season_hint = release.season.or_else(|| season_from_title(&release.title_raw));

    if release.special.is_none() {
        // Only the words after the title count, so a show named "... Movie" is not a movie release.
        let tail = without_extension.get(release.title_raw.len().min(without_extension.len())..).unwrap_or("");
        let tail = if release.title_raw.is_empty() { without_extension.as_str() } else { tail };
        if let Some(found) = r.special.captures(tail) {
            release.special = Some(match found.name("kind").map(|kind| kind.as_str().to_lowercase()) {
                Some(kind) if kind == "ova" => SpecialKind::Ova,
                Some(kind) if kind == "oad" => SpecialKind::Oad,
                Some(kind) if kind == "ona" => SpecialKind::Ona,
                Some(kind) if kind == "movie" => SpecialKind::Movie,
                Some(kind) if kind == "ncop" => SpecialKind::Ncop,
                Some(kind) if kind == "nced" => SpecialKind::Nced,
                Some(kind) if kind == "recap" => SpecialKind::Recap,
                _ => SpecialKind::Special,
            });
        }
    }

    if !release.batch {
        let has_range = release.episodes.len() > 1;
        let bd_without_episode = release.episodes.is_empty() && release.special.is_none() && release.source == Some(Source::Bluray);
        release.batch = has_range || r.batch_word.is_match(&without_extension) || bd_without_episode;
    }

    release.resolution = match parse_resolution(&title.replace('_', " ")) {
        Resolution::Unknown => {
            Some(quality.quality.resolution()).filter(|pixels| *pixels > 0 && quality.resolution_detection == DetectionSource::Name)
        }
        resolution => Some(resolution.pixels()),
    };
    release.streaming = r.streaming.captures(&without_extension).and_then(|found| found.name("tag")).map(|t| t.as_str().to_string());
    if release.source.is_none() && release.streaming.is_some() {
        release.source = Some(Source::Web);
    }
    release.video = tokens(&r.video, &without_extension);
    release.audio = tokens(&r.audio, &without_extension);
    release.subs = tokens(&r.subs, &without_extension);
    release.flags = tokens(&r.flags, &without_extension);
    if quality.revision.is_repack && !release.flags.iter().any(|flag| flag == "REPACK") {
        release.flags.push("REPACK".into());
    }
    Some(release)
}

/// Sonarr reads `One Piece - 1085` and `Conan Ep.1105` as season 10 episode 85 and season 11 episode 5. For anime
/// a run of digits with no `S..E..`/`NxNN` token is an absolute number.
fn absolute_from_run_together(release: &mut AnimeRelease, title: &str) {
    let r = &*RULES;
    let (Some(season), [episode]) = (release.season, release.episodes.as_slice()) else { return };
    if r.season_episode_token.is_match(title) {
        return;
    }
    let joined = format!("{season}{episode:02}");
    let standalone = Regex::new(&format!(r"(?:^|[^0-9A-Za-z]){joined}(?:v\d)?(?:[^0-9]|$)")).expect("a valid pattern");
    if let Ok(number) = joined.parse::<i32>()
        && standalone.is_match(title)
    {
        release.episodes = vec![number];
        release.season = None;
        release.absolute = true;
        release.title_raw = r.trailing_episode_word.replace(&release.title_raw, "").trim().to_string();
    }
}

fn source_of(quality: QualityModel) -> Option<Source> {
    // A source guessed from the resolution alone (`1080p` → HDTV-1080p) or the extension is no source.
    if quality.source_detection != DetectionSource::Name {
        return None;
    }
    match quality.quality.source() {
        QualitySource::Bluray | QualitySource::BlurayRaw => Some(Source::Bluray),
        QualitySource::Web | QualitySource::WebRip => Some(Source::Web),
        QualitySource::Television | QualitySource::TelevisionRaw => Some(Source::Tv),
        QualitySource::Dvd => Some(Source::Dvd),
        QualitySource::Unknown => None,
    }
}

fn empty(title: &str, quality: QualityModel) -> AnimeRelease {
    AnimeRelease {
        title: title.to_string(),
        group: None,
        title_raw: String::new(),
        episodes: Vec::new(),
        absolute: false,
        season: None,
        season_hint: None,
        special: None,
        special_number: None,
        version: quality.revision.version,
        batch: false,
        resolution: None,
        source: source_of(quality),
        streaming: None,
        video: Vec::new(),
        audio: Vec::new(),
        subs: Vec::new(),
        crc32: None,
        flags: Vec::new(),
        quality,
        air_date: None,
    }
}

fn from_sonarr(title: &str, parsed: &ParsedRelease, quality: QualityModel) -> AnimeRelease {
    let mut release = empty(title, quality);
    release.group = parsed.release_group.clone().filter(|group| !group.is_empty());
    release.title_raw = parsed.series_title.clone();
    release.crc32 = parsed.release_hash.clone();
    release.air_date = parsed.air_date.clone();
    let season = parsed.season_numbers.first().copied().filter(|season| *season > 0 && !parsed.is_mini_series);
    if !parsed.absolute_episode_numbers.is_empty() {
        release.episodes = parsed.absolute_episode_numbers.clone();
        release.absolute = true;
        // `[Group] Title 214 S10E14`: Sonarr keeps both; the absolute numbers win for anime.
        release.season = None;
    } else if !parsed.episode_numbers.is_empty() {
        release.episodes = parsed.episode_numbers.clone();
        release.season = season;
        release.absolute = release.season.is_none();
    } else {
        release.season = season;
    }
    if let Some(number) = parsed.special_absolute_episode_numbers.first() {
        release.special = Some(SpecialKind::Decimal);
        release.special_number = Some(*number);
    }
    release.batch = parsed.full_season || parsed.is_partial_season || parsed.is_multi_season();
    release
}

/// Titles Sonarr does not read: `#05`, `Ep.105`, `- 01~12` batches, and season packs named only by title.
fn fallback(title: &str, quality: QualityModel) -> Option<AnimeRelease> {
    let r = &*RULES;
    let without_extension = remove_file_extension(title);
    let mut release = empty(title, quality);
    if let Some(found) = r.fallback_episode.captures(&without_extension) {
        let from: i32 = found.name("ep")?.as_str().parse().ok()?;
        let to: i32 = found.name("ep2").and_then(|ep| ep.as_str().parse().ok()).unwrap_or(from);
        if to < from {
            return None;
        }
        release.group = found.name("group").map(|g| g.as_str().to_string());
        release.title_raw = found.name("title").map_or("", |t| t.as_str()).replace(['.', '_'], " ").trim().to_string();
        release.episodes = (from..=to).collect();
        release.absolute = true;
        if let Some(version) = found.name("ver").and_then(|v| v.as_str().parse().ok()) {
            release.version = version;
        }
        return (!release.title_raw.is_empty()).then_some(release);
    }
    let pack = parse_season_title(title)?;
    release.group = pack.release_group.filter(|group| !group.is_empty());
    release.title_raw = pack.series_title;
    release.batch = true;
    Some(release)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn season_words() {
        assert_eq!(season_from_title("Title 2nd Season"), Some(2));
        assert_eq!(season_from_title("Title Season 3"), Some(3));
        assert_eq!(season_from_title("Title II"), Some(2));
        assert_eq!(season_from_title("Title S2"), Some(2));
        assert_eq!(season_from_title("Title Part 2"), Some(2));
        assert_eq!(season_from_title("Title"), None);
        assert_eq!(strip_season_suffix("Title 2nd Season"), "Title");
    }
}

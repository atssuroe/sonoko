//! Season, episode and title numbers of a release: a port of Sonarr's `Parser.ParseTitle`.

use std::sync::LazyLock;

use serde::Serialize;

use crate::dotnet::{DotnetMatch, DotnetRegex};
use crate::group::{COMMON, compile, parse_release_group};
use crate::quality::{Quality, QualityModel, parse_quality, parse_quality_name, remove_file_extension};
use crate::sonarr_patterns as p;

/// The series title split up (Sonarr's `SeriesTitleInfo`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleInfo {
    pub title: String,
    pub title_without_year: String,
    pub year: Option<i32>,
    /// Alternative titles a release names together (`Title (Other Title)`, `A AKA B`).
    pub all_titles: Vec<String>,
}

/// What a release title says (Sonarr's `ParsedEpisodeInfo`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedRelease {
    pub release_title: String,
    pub series_title: String,
    pub series_title_info: TitleInfo,
    pub quality: QualityModel,
    pub season_numbers: Vec<i32>,
    pub episode_numbers: Vec<i32>,
    pub absolute_episode_numbers: Vec<i32>,
    /// Absolute numbers with a fraction (`12.5`), which are specials.
    pub special_absolute_episode_numbers: Vec<f64>,
    /// `yyyy-MM-dd` for daily shows.
    pub air_date: Option<String>,
    pub daily_part: Option<i32>,
    pub full_season: bool,
    pub is_partial_season: bool,
    pub season_part: Option<i32>,
    pub is_season_extra: bool,
    pub is_split_episode: bool,
    pub is_mini_series: bool,
    pub special: bool,
    pub release_group: Option<String>,
    /// The CRC32 in an anime title (`[6B7FD717]`).
    pub release_hash: Option<String>,
    /// The part of the title after the numbers: quality, group and the rest.
    pub release_tokens: String,
}

impl ParsedRelease {
    pub fn is_multi_season(&self) -> bool {
        self.season_numbers.len() > 1
    }

    pub fn is_daily(&self) -> bool {
        self.air_date.is_some()
    }

    /// Absolute numbering only, the usual anime form.
    pub fn is_absolute_numbering(&self) -> bool {
        !self.absolute_episode_numbers.is_empty()
    }
}

struct Regexes {
    report_title: Vec<DotnetRegex>,
    reject_hashed: Vec<DotnetRegex>,
    season_folders: Vec<DotnetRegex>,
    reversed_title: DotnetRegex,
    simple_title: DotnetRegex,
    six_digit_air_date: DotnetRegex,
    clean_quality_brackets: DotnetRegex,
    year_in_title: DotnetRegex,
    title_components: DotnetRegex,
    request_info: DotnetRegex,
    anime_season_metadata: DotnetRegex,
    anime_special_marker: DotnetRegex,
    duplicate_spaces: DotnetRegex,
}

static REGEXES: LazyLock<Regexes> = LazyLock::new(|| Regexes {
    report_title: p::PARSER_REPORT_TITLE_REGEX.iter().map(compile).collect(),
    reject_hashed: p::PARSER_REJECT_HASHED_RELEASES_REGEXES.iter().map(compile).collect(),
    season_folders: p::PARSER_SEASON_FOLDER_REGEXES.iter().map(compile).collect(),
    reversed_title: compile(&p::PARSER_REVERSED_TITLE_REGEX),
    simple_title: compile(&p::PARSER_SIMPLE_TITLE_REGEX),
    six_digit_air_date: compile(&p::PARSER_SIX_DIGIT_AIR_DATE_REGEX),
    clean_quality_brackets: compile(&p::PARSER_CLEAN_QUALITY_BRACKETS_REGEX),
    year_in_title: compile(&p::PARSER_YEAR_IN_TITLE_REGEX),
    title_components: compile(&p::PARSER_TITLE_COMPONENTS_REGEX),
    request_info: compile(&p::PARSER_REQUEST_INFO_REGEX),
    anime_season_metadata: compile(&p::PARSER_ANIME_SEASON_RELEASE_METADATA_REGEX),
    anime_special_marker: compile(&p::PARSER_ANIME_SPECIAL_MARKER_REGEX),
    duplicate_spaces: compile(&p::PARSER_DUPLICATE_SPACES_REGEX),
});

/// Compiles every pattern now, so the first parse is not slow.
pub fn warm_up() {
    LazyLock::force(&REGEXES);
    let _ = parse_quality("warm.up.720p");
    let _ = parse_release_group("warm.up-GROUP");
}

/// Parses a release title. `None` when it is not a release of an episode or season Sonarr would recognise.
pub fn parse_title(title: &str) -> Option<ParsedRelease> {
    parse_title_on(title, today())
}

/// [`parse_title`] with "today" given, for daily shows' future-date check.
pub fn parse_title_on(title: &str, today: Date) -> Option<ParsedRelease> {
    let r = &*REGEXES;
    let common = &*COMMON;
    if !validate_before_parsing(title) {
        return None;
    }
    let mut title = title.to_string();
    if r.reversed_title.is_match(&title) {
        let without_extension = remove_file_extension(&title);
        let reversed: String = without_extension.chars().rev().collect();
        title = format!("{reversed}{}", &title[without_extension.len()..]);
    }

    let mut release_title = remove_file_extension(&title).replace('【', "[").replace('】', "]");
    for replace in &common.pre_substitution {
        replace.try_replace(&mut release_title);
    }

    let simple_title = r.simple_title.replace_all(&release_title);
    let simple_title = common.website_prefix.replace_all(&simple_title);
    let simple_title = common.website_postfix.replace_all(&simple_title);
    let simple_title = common.clean_torrent_suffix.replace_all(&simple_title);
    let mut simple_title = r.clean_quality_brackets.replace_all_with(&simple_title, |found| {
        let text = found.get(0).map_or("", |m| m.as_str());
        if parse_quality_name(text).quality == Quality::Unknown { text.to_string() } else { String::new() }
    });

    if let Some(found) = r.six_digit_air_date.find(&simple_title)
        && (found.value("airmonth") != "00" || found.value("airday") != "00")
    {
        let fixed = format!("20{}.{}.{}", found.value("airyear"), found.value("airmonth"), found.value("airday"));
        simple_title = simple_title.replace(found.value("airdate"), &fixed);
    }

    for regex in &r.report_title {
        let matches = regex.find_all(&simple_title);
        if matches.is_empty() {
            continue;
        }
        match parse_matches(&matches, &release_title, today) {
            Err(InvalidDate) => break,
            Ok(None) => {}
            Ok(Some(mut result)) => {
                if result.full_season && result.release_tokens.to_lowercase().contains("special") {
                    result.full_season = false;
                    result.special = true;
                }
                result.quality = parse_quality(&title);
                result.release_group = parse_release_group(&release_title);
                if let Some(subgroup) = matches[0].last("subgroup").map(|capture| capture.text.as_str())
                    && !subgroup.trim().is_empty()
                {
                    result.release_group = Some(subgroup.to_string());
                }
                result.release_hash = matches[0]
                    .last("hash")
                    .map(|capture| capture.text.trim_matches(['[', ']', '(', ')']).to_string())
                    .filter(|hash| !hash.is_empty() && hash != "1280x720");
                return Some(result);
            }
        }
    }
    None
}

/// Sonarr's `ParseSeasonTitle`: an anime season pack named only by the season's own title, with every bracketed
/// part dropped (`[Group] Title Season Name [BD 1080p]`). A full-season result with no season number.
pub fn parse_season_title(title: &str) -> Option<ParsedRelease> {
    let r = &*REGEXES;
    let release_title = remove_file_extension(title);
    if r.anime_special_marker.is_match(&release_title) {
        return None;
    }
    let series_title = r.anime_season_metadata.replace_all_with(&release_title, |_| " ".to_string());
    let series_title = r.duplicate_spaces.replace_all_with(&series_title, |_| " ".to_string()).trim().to_string();
    if series_title.is_empty() || series_title.contains(['[', ']', '(', ')', '{', '}']) {
        return None;
    }
    Some(ParsedRelease {
        series_title_info: TitleInfo { title: series_title.clone(), title_without_year: series_title.clone(), ..TitleInfo::default() },
        series_title,
        full_season: true,
        quality: parse_quality(title),
        release_group: parse_release_group(&release_title),
        release_title,
        ..ParsedRelease::default()
    })
}

fn validate_before_parsing(title: &str) -> bool {
    let r = &*REGEXES;
    let lower = title.to_lowercase();
    if lower.contains("password") && lower.contains("yenc") {
        return false;
    }
    if !title.chars().any(char::is_alphanumeric) {
        return false;
    }
    let without_extension = remove_file_extension(title);
    if r.reject_hashed.iter().any(|regex| regex.is_match(&without_extension)) {
        return false;
    }
    !r.season_folders.iter().any(|regex| regex.is_match(&without_extension))
}

/// Sonarr's `InvalidDateException`: stop trying patterns.
struct InvalidDate;

fn end_of(found: &DotnetMatch, name: &str) -> usize {
    found.last(name).map_or(0, |capture| capture.end)
}

fn parse_matches(matches: &[DotnetMatch], release_title: &str, today: Date) -> Result<Option<ParsedRelease>, InvalidDate> {
    let r = &*REGEXES;
    let first_match = &matches[0];
    let series_name = first_match.value("title").replace(['.', '_'], " ");
    let series_name = r.request_info.replace_all(&series_name).trim_matches(' ').to_string();
    let air_year: i32 = first_match.value("airyear").parse().unwrap_or(0);
    let mut last_index = end_of(first_match, "title");

    let mut result = ParsedRelease { release_title: release_title.to_string(), season_numbers: vec![0], ..ParsedRelease::default() };

    if air_year < 1900 {
        for found in matches {
            let episodes = found.all("episode");
            let absolutes = found.all("absoluteepisode");
            if let (Some(first), Some(last)) = (episodes.first(), episodes.last()) {
                let (Some(first_number), Some(last_number)) = (parse_number(&first.text), parse_number(&last.text)) else {
                    return Ok(None);
                };
                if first_number > last_number {
                    return Ok(None);
                }
                result.episode_numbers = (first_number..=last_number).collect();
                last_index = last_index.max(last.end);
                if found.success("special") {
                    result.special = true;
                }
                if found.success("splitepisode") {
                    result.is_split_episode = true;
                }
            }
            if let (Some(first), Some(last)) = (absolutes.first(), absolutes.last()) {
                let (Some(first_number), Some(last_number)) = (parse_decimal(&first.text), parse_decimal(&last.text)) else {
                    return Ok(None);
                };
                if first_number > last_number {
                    return Ok(None);
                }
                if first_number.fract() != 0.0 || last_number.fract() != 0.0 {
                    if absolutes.len() != 1 {
                        return Ok(None);
                    }
                    result.special_absolute_episode_numbers = vec![first_number];
                    result.special = true;
                    last_index = last_index.max(first.end);
                } else {
                    #[allow(clippy::cast_possible_truncation)]
                    let (from, to) = (first_number as i32, last_number as i32);
                    result.absolute_episode_numbers = (from..=to).collect();
                    if found.success("special") {
                        result.special = true;
                    }
                    last_index = last_index.max(last.end);
                }
            }
            if episodes.is_empty() && absolutes.is_empty() {
                if !first_match.value("extras").trim().is_empty() {
                    result.is_season_extra = true;
                }
                let season_part = first_match.value("seasonpart");
                if !season_part.trim().is_empty() {
                    result.season_part = season_part.parse().ok();
                    result.is_partial_season = true;
                } else if first_match.success("special") {
                    result.special = true;
                } else {
                    result.full_season = true;
                }
            }
            if episodes.len() == 2
                && first_match.success("episodecount")
                && episodes.last().map(|capture| capture.text.as_str()) == Some(first_match.value("episodecount"))
            {
                result.episode_numbers.clear();
                result.full_season = true;
            }
        }

        let mut seasons = Vec::new();
        for capture in first_match.all("season") {
            if let Ok(season) = capture.text.parse::<i32>() {
                seasons.push(season);
                last_index = last_index.max(capture.end);
            }
        }
        seasons.sort_unstable();
        seasons.dedup();
        if seasons.len() == 1 || seasons.len() > 2 {
            result.season_numbers = seasons;
        } else if seasons.len() == 2 {
            result.season_numbers = (seasons[0]..=seasons[1]).collect();
        } else if result.absolute_episode_numbers.is_empty() && !result.episode_numbers.is_empty() {
            // No season and not absolute: a mini-series, season 1.
            result.season_numbers = vec![1];
            result.is_mini_series = true;
        }
    } else {
        let number = |name: &str| first_match.value(name).parse::<i32>().map_err(|_| InvalidDate);
        let (mut month, mut day);
        if first_match.success("ambiguousairmonth") && first_match.success("ambiguousairday") {
            month = number("ambiguousairmonth")?;
            day = number("ambiguousairday")?;
            if day <= 12 && month <= 12 {
                return Err(InvalidDate);
            }
        } else if first_match.success("shortairmonth") {
            let short = first_match.value("shortairmonth").to_lowercase();
            const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
            let index = MONTHS.iter().position(|name| *name == short).ok_or(InvalidDate)?;
            month = i32::try_from(index).unwrap_or(0) + 1;
            day = number("airday")?;
        } else {
            month = number("airmonth")?;
            day = number("airday")?;
        }
        if month > 12 {
            std::mem::swap(&mut month, &mut day);
        }
        let air_date = Date::new(air_year, month, day).ok_or(InvalidDate)?;
        if air_date > today.plus_days(14) {
            return Err(InvalidDate);
        }
        if air_date < (Date { year: 1970, month: 1, day: 1 }) && first_match.value("titleyear").trim().is_empty() {
            return Err(InvalidDate);
        }
        for name in ["airyear", "airmonth", "airday"] {
            last_index = last_index.max(end_of(first_match, name));
        }
        result.air_date = Some(air_date.to_string());
        if first_match.success("part") {
            result.daily_part = first_match.value("part").parse().ok();
        }
    }

    // Sonarr measures this in the simplified title but cuts the release title with it; kept as Sonarr does.
    result.release_tokens = if last_index < release_title.len() {
        let mut start = last_index;
        while !release_title.is_char_boundary(start) {
            start += 1;
        }
        release_title[start..].to_string()
    } else {
        release_title.to_string()
    };
    result.series_title_info = title_info(&series_name, first_match);
    result.series_title = series_name;
    Ok(Some(result))
}

fn title_info(title: &str, first_match: &DotnetMatch) -> TitleInfo {
    let r = &*REGEXES;
    let mut info = TitleInfo { title: title.to_string(), ..TitleInfo::default() };
    match r.year_in_title.find(title) {
        Some(found) => {
            info.title_without_year = found.value("title").to_string();
            info.year = found.value("year").parse().ok();
        }
        None => info.title_without_year = title.to_string(),
    }
    if let Some(found) = r.title_components.find(&info.title_without_year) {
        info.all_titles = found.all("title").iter().map(|capture| capture.text.clone()).collect();
    } else if first_match.all("title").len() > 1 {
        info.all_titles = first_match.all("title").iter().map(|capture| capture.text.replace(['.', '_'], " ")).collect();
    }
    info
}

/// Digits in any script (full-width `０１` too), or a number word.
fn parse_number(value: &str) -> Option<i32> {
    if let Ok(number) = to_numerals(value).parse() {
        return Some(number);
    }
    const NUMBERS: [&str; 10] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
    NUMBERS.iter().position(|word| *word == value.to_lowercase()).and_then(|index| i32::try_from(index).ok())
}

fn parse_decimal(value: &str) -> Option<f64> {
    to_numerals(value).parse().ok()
}

/// Where each script's digits start (Unicode `Nd` blocks of ten): Arabic-Indic, Devanagari, Thai, full-width…
const DIGIT_ZEROS: &[u32] = &[
    0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6, 0x0D66, 0x0DE6, 0x0E50, 0x0ED0, 0x0F20, 0x1040,
    0x1090, 0x17E0, 0x1810, 0xFF10,
];

/// .NET's `char.GetNumericValue` for decimal digits: any script's digits become ASCII.
fn to_numerals(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            let code = c as u32;
            DIGIT_ZEROS
                .iter()
                .find(|zero| (**zero..**zero + 10).contains(&code))
                .and_then(|zero| char::from_digit(code - zero, 10))
                .unwrap_or(c)
        })
        .collect()
}

/// A calendar date, enough for daily shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

impl Date {
    pub fn new(year: i32, month: i32, day: i32) -> Option<Date> {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };
        (1..=9999).contains(&year).then_some(()).filter(|()| (1..=days).contains(&day)).map(|()| Date { year, month, day })
    }

    fn from_days(days: i64) -> Date {
        // Howard Hinnant's civil_from_days.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Date { year: i32::try_from(year).unwrap_or(9999), month: i32::try_from(month).unwrap_or(1), day: i32::try_from(day).unwrap_or(1) }
    }

    fn to_days(self) -> i64 {
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let yoe = year.rem_euclid(400);
        let month = i64::from(self.month);
        let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn plus_days(self, days: i64) -> Date {
        Date::from_days(self.to_days() + days)
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Today in UTC.
pub fn today() -> Date {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    Date::from_days(i64::try_from(seconds / 86_400).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        let date = Date::new(2024, 2, 29).unwrap();
        assert_eq!(date.plus_days(1).to_string(), "2024-03-01");
        assert_eq!(Date::from_days(0).to_string(), "1970-01-01");
        assert!(Date::new(2023, 2, 29).is_none());
    }

    #[test]
    fn parses_a_simple_episode() {
        let parsed = parse_title("Series.Title.S01E05.720p.HDTV.x264-LOL").unwrap();
        assert_eq!(
            (parsed.series_title.as_str(), parsed.season_numbers.as_slice(), parsed.episode_numbers.as_slice()),
            ("Series Title", &[1][..], &[5][..])
        );
        assert_eq!(parsed.release_group.as_deref(), Some("LOL"));
        assert_eq!(parsed.quality.quality, Quality::Hdtv720p);
    }
}

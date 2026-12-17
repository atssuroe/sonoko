//! The release group of a title: a port of Sonarr's `ReleaseGroupParser`.

use std::sync::LazyLock;

use crate::dotnet::{DotnetRegex, Pattern};
use crate::quality::remove_file_extension;
use crate::sonarr_patterns as p;

/// Words that, ending just before a candidate group, show it is not one (`-DL` of `WEB-DL`, `-bit` of `10-bit`).
/// Sonarr writes this as a lookbehind holding a backreference, which fancy-regex cannot run; the same test is
/// split in two fixed-width lookbehinds: one before the optional second part, one at the end.
const NOT_A_GROUP_BEFORE: &str = r"HDTV|SDTV|WEB-DL|Blu-Ray|480p|576p|720p|1080p|2160p|DTS-HD|DTS-X|DTS-MA|DTS-ES|-ES|-EN|-CAT|-GER|-FRA|-FRE|-ITA|\d-bit|\d\d-bit|[ ._]\d{4}-\d{2}|-\d{2}";

/// Sonarr's `ReleaseGroupRegex`, rewritten as described on [`NOT_A_GROUP_BEFORE`].
fn release_group_pattern() -> String {
    let chars = "[A-Za-zÀ-ÖØ-öø-ÿ0-9]";
    let before = NOT_A_GROUP_BEFORE;
    format!(
        r"-(?<releasegroup>{chars}+(?:(?<!{before})(?<part2>-{chars}+))?(?!.+?(?:HDTV|SDTV|480p|576p|720p|1080p|2160p)))(?<!{before})(?:\b|[-._ ]|$)|[-._ ]\[(?<releasegroup>{chars}+)\]$"
    )
}

pub(crate) struct Common {
    pub pre_substitution: Vec<DotnetRegex>,
    pub website_prefix: DotnetRegex,
    pub website_postfix: DotnetRegex,
    pub clean_torrent_suffix: DotnetRegex,
}

pub(crate) static COMMON: LazyLock<Common> = LazyLock::new(|| Common {
    pre_substitution: p::PARSER_COMMON_PRE_SUBSTITUTION_REGEX.iter().map(compile).collect(),
    website_prefix: compile(&p::PARSER_COMMON_WEBSITE_PREFIX_REGEX),
    website_postfix: compile(&p::PARSER_COMMON_WEBSITE_POSTFIX_REGEX),
    clean_torrent_suffix: compile(&p::PARSER_COMMON_CLEAN_TORRENT_SUFFIX_REGEX),
});

pub(crate) fn compile(pattern: &Pattern) -> DotnetRegex {
    DotnetRegex::new(pattern).unwrap_or_else(|error| panic!("a Sonarr pattern does not compile: {error}"))
}

struct Regexes {
    release_group: DotnetRegex,
    invalid: DotnetRegex,
    anime: DotnetRegex,
    exception_exact: DotnetRegex,
    exception: DotnetRegex,
    clean: DotnetRegex,
}

static REGEXES: LazyLock<Regexes> = LazyLock::new(|| {
    let source: &'static str = Box::leak(release_group_pattern().into_boxed_str());
    let original = p::RELEASE_GROUP_PARSER_RELEASE_GROUP_REGEX;
    Regexes {
        release_group: compile(&Pattern { pattern: source, ..original }),
        invalid: compile(&p::RELEASE_GROUP_PARSER_INVALID_RELEASE_GROUP_REGEX),
        anime: compile(&p::RELEASE_GROUP_PARSER_ANIME_RELEASE_GROUP_REGEX),
        exception_exact: compile(&p::RELEASE_GROUP_PARSER_EXCEPTION_RELEASE_GROUP_REGEX_EXACT),
        exception: compile(&p::RELEASE_GROUP_PARSER_EXCEPTION_RELEASE_GROUP_REGEX),
        clean: compile(&p::RELEASE_GROUP_PARSER_CLEAN_RELEASE_GROUP_REGEX),
    }
});

/// The release group (`-LOL`, `[SubsPlease]`), if the title names one.
pub fn parse_release_group(title: &str) -> Option<String> {
    let r = &*REGEXES;
    let common = &*COMMON;
    let mut title = remove_file_extension(title.trim());
    for replace in &common.pre_substitution {
        if replace.try_replace(&mut title) {
            break;
        }
    }
    let title = common.website_prefix.replace_all(&title);
    let title = common.clean_torrent_suffix.replace_all(&title);

    if let Some(found) = r.anime.find(&title) {
        return Some(found.value("subgroup").to_string());
    }

    let title = r.clean.replace_all(&title);

    if let Some(found) = r.exception.find_all(&title).pop() {
        return Some(found.value("releasegroup").to_string());
    }
    if let Some(found) = r.exception_exact.find_all(&title).pop() {
        return Some(found.value("releasegroup").to_string());
    }
    let found = r.release_group.find_all(&title).pop()?;
    let group = found.value("releasegroup");
    if group.parse::<i64>().is_ok() || r.invalid.is_match(group) {
        return None;
    }
    Some(group.to_string())
}

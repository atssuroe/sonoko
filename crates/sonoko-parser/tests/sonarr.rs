//! Sonarr's own parser test cases (`fixtures/sonarr-parser`, extracted from Sonarr's NUnit fixtures by
//! `tools/extract_sonarr_tests.py`), each checked the way Sonarr's test method checks it.
//!
//! Each fixture must pass at its gate rate; `SONOKO_PARSER_FAILURES=1` prints every failing case.

use std::collections::BTreeMap;

use serde_json::Value;
use sonoko_parser::quality::DetectionSource;
use sonoko_parser::{Quality, parse_quality, parse_release_group, parse_title};

#[derive(serde::Deserialize)]
struct Case {
    method: String,
    args: Vec<Value>,
}

fn load(name: &str) -> Vec<Case> {
    let path = format!("{}/../../fixtures/sonarr-parser/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))).expect("valid fixture")
}

fn s(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

fn i(value: &Value) -> i32 {
    value.as_i64().map_or(0, |number| i32::try_from(number).unwrap_or(0))
}

fn ints(value: &Value) -> Vec<i32> {
    value.as_array().map(|values| values.iter().map(i).collect()).unwrap_or_default()
}

/// Fails the check with a message.
macro_rules! check {
    ($condition:expr, $($message:tt)+) => {
        if !$condition {
            return Err(format!($($message)+));
        }
    };
}

fn quality_named(method: &str) -> Option<Quality> {
    Some(match method {
        "should_parse_sdtv_quality" => Quality::Sdtv,
        "should_parse_dvd_quality" => Quality::Dvd,
        "should_parse_webdl480p_quality" => Quality::WebDl480p,
        "should_parse_bluray480p_quality" => Quality::Bluray480p,
        "should_parse_webrip480p_quality" => Quality::WebRip480p,
        "should_parse_bluray576p_quality" => Quality::Bluray576p,
        "should_parse_hdtv720p_quality" => Quality::Hdtv720p,
        "should_parse_hdtv1080p_quality" => Quality::Hdtv1080p,
        "should_parse_hdtv2160p_quality" => Quality::Hdtv2160p,
        "should_parse_webdl720p_quality" => Quality::WebDl720p,
        "should_parse_webrip720p_quality" => Quality::WebRip720p,
        "should_parse_webdl1080p_quality" => Quality::WebDl1080p,
        "should_parse_webrip1080p_quality" => Quality::WebRip1080p,
        "should_parse_webdl2160p_quality" => Quality::WebDl2160p,
        "should_parse_webrip2160p_quality" => Quality::WebRip2160p,
        "should_parse_bluray720p_quality" => Quality::Bluray720p,
        "should_parse_bluray1080p_quality" => Quality::Bluray1080p,
        "should_parse_bluray1080p_remux_quality" => Quality::Bluray1080pRemux,
        "should_parse_bluray2160p_quality" => Quality::Bluray2160p,
        "should_parse_bluray2160p_remux_quality" => Quality::Bluray2160pRemux,
        "should_parse_raw_quality" => Quality::RawHd,
        "quality_parse" => Quality::Unknown,
        _ => return None,
    })
}

/// Runs one case. `Ok(false)` means the method is not one this harness knows (skipped).
fn run(case: &Case) -> Result<bool, String> {
    let a = &case.args;
    let method = case.method.as_str();

    if let Some(expected) = quality_named(method) {
        let result = parse_quality(s(&a[0]));
        let version = if a[1].as_bool().unwrap_or(false) { 2 } else { 1 };
        check!(result.quality == expected, "quality {:?}, expected {expected:?}", result.quality);
        check!(result.revision.version == version, "version {}, expected {version}", result.revision.version);
        return Ok(true);
    }

    match method {
        "should_parse_full_quality_from_name"
        | "should_parse_resolution_from_name"
        | "should_parse_source_from_name"
        | "should_parse_quality_from_extension"
        | "should_parse_resolution_from_name_and_source_from_extension" => {
            use DetectionSource::{Extension, Name, Unknown};
            let (source, resolution) = match method {
                "should_parse_full_quality_from_name" => (Name, Name),
                "should_parse_resolution_from_name" => (Unknown, Name),
                "should_parse_source_from_name" => (Name, Unknown),
                "should_parse_quality_from_extension" => (Extension, Extension),
                _ => (Extension, Name),
            };
            let result = parse_quality(s(&a[0]));
            check!(
                result.source_detection == source && result.resolution_detection == resolution,
                "detected {:?}/{:?}, expected {source:?}/{resolution:?}",
                result.source_detection,
                result.resolution_detection
            );
        }
        "should_be_able_to_parse_repack" if a.len() == 3 => {
            let result = parse_quality(s(&a[0]));
            check!(result.revision.version == i(&a[2]).cast_unsigned(), "version {}", result.revision.version);
            check!(result.revision.is_repack == a[1].as_bool().unwrap_or(false), "repack {}", result.revision.is_repack);
        }
        "should_be_able_to_parse_repack" | "should_be_able_to_parse_anime_version" => {
            let result = parse_quality(s(&a[0]));
            check!(result.revision.version == i(&a[1]).cast_unsigned(), "version {}", result.revision.version);
        }
        "should_parse_release_group"
        | "should_parse_exception_release_group"
        | "should_not_include_language_in_release_group"
        | "should_not_include_repost_in_release_group"
        | "should_parse_anime_release_groups" => {
            let group = parse_release_group(s(&a[0]));
            check!(group.as_deref() == a[1].as_str(), "group {group:?}, expected {:?}", a[1]);
        }
        "should_not_parse_anime_hash_as_release_group" | "should_not_parse_episode_title_as_release_group" => {
            let group = parse_release_group(s(&a[0]));
            check!(group.is_none(), "group {group:?}, expected none");
        }
        "should_not_parse_crap"
        | "should_not_parse_file_name_without_proper_spacing"
        | "should_not_parse_invalid_release_name"
        | "should_not_parse_special_with_part_number" => {
            let result = parse_title(s(&a[0]));
            check!(result.is_none(), "parsed as {result:?}");
        }
        "should_not_parse_random" => {
            // Sonarr's: 500 random strings of letters and digits, none parsed. A fixed seed keeps it repeatable.
            const CHARSET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
            let mut seed: u64 = 0x5eed;
            for _ in 0..500 {
                let text: String = (0..i(&a[0]))
                    .map(|_| {
                        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                        char::from(CHARSET[usize::try_from(seed >> 33).unwrap_or(0) % CHARSET.len()])
                    })
                    .collect();
                check!(parse_title(&text).is_none(), "parsed random {text:?}");
            }
        }
        "should_parse_unknown_formats_without_error" => {
            check!(parse_title(s(&a[0])).is_some(), "not parsed");
        }
        "should_handle_ambiguously_named_anime_files_in_batch_release" => return Ok(false),
        _ => return run_title(case),
    }
    Ok(true)
}

fn run_title(case: &Case) -> Result<bool, String> {
    let a = &case.args;
    let method = case.method.as_str();
    let Some(r) = parse_title(s(&a[0])) else {
        return Err("not parsed".into());
    };
    let summary = format!(
        "title {:?} seasons {:?} episodes {:?} absolute {:?} special-abs {:?} full {} special {} group {:?} hash {:?}",
        r.series_title,
        r.season_numbers,
        r.episode_numbers,
        r.absolute_episode_numbers,
        r.special_absolute_episode_numbers,
        r.full_season,
        r.special,
        r.release_group,
        r.release_hash
    );
    let title_is = |index: usize| r.series_title == s(&a[index]);
    let ok = match method {
        "should_parse_absolute_numbers" => {
            r.absolute_episode_numbers == [i(&a[2])]
                && r.season_numbers == [i(&a[3])]
                && r.episode_numbers.first().copied().unwrap_or(0) == i(&a[4])
                && r.episode_numbers.len() <= 1
                && title_is(1)
                && !r.full_season
        }
        "should_parse_absolute_specials" => {
            r.absolute_episode_numbers == [i(&a[2])]
                && r.season_numbers == [0]
                && r.episode_numbers.is_empty()
                && title_is(1)
                && !r.full_season
                && r.special
        }
        "should_parse_absolute_specials_without_absolute_number" => {
            r.absolute_episode_numbers.is_empty()
                && r.season_numbers == [0]
                && r.episode_numbers.is_empty()
                && title_is(1)
                && !r.full_season
                && r.special
        }
        "should_parse_multi_episode_absolute_numbers" => {
            r.absolute_episode_numbers == (i(&a[2])..=i(&a[3])).collect::<Vec<_>>() && title_is(1) && !r.full_season
        }
        "should_parse_anime_season_packs" => {
            r.absolute_episode_numbers.is_empty() && title_is(1) && r.full_season && r.season_numbers == [i(&a[2])]
        }
        "should_handle_anime_recap_numbering" => {
            title_is(1)
                && r.absolute_episode_numbers.is_empty()
                && r.special_absolute_episode_numbers == [a[2].as_f64().unwrap_or(0.0)]
                && !r.full_season
        }
        "should_parse_absolute_followed_by_standard_as_standard" => {
            r.episode_numbers == [i(&a[4])]
                && r.season_numbers == [i(&a[3])]
                && title_is(1)
                && r.special_absolute_episode_numbers == [a[2].as_f64().unwrap_or(0.0)]
                && r.absolute_episode_numbers.is_empty()
                && !r.full_season
        }
        "should_parse_releasegroup_and_hash" => {
            r.release_group.as_deref().unwrap_or("") == s(&a[1]) && r.release_hash.as_deref().unwrap_or("") == s(&a[2])
        }
        "should_parse_release_hashes_with_10b_or_8b" => r.release_hash.as_deref().unwrap_or("") == s(&a[1]),
        "should_parse_multiple_episodes" => {
            let mut episodes = r.episode_numbers.clone();
            episodes.sort_unstable();
            let mut expected = ints(&a[3]);
            expected.sort_unstable();
            r.season_numbers == [i(&a[2])] && episodes == expected && title_is(1) && r.absolute_episode_numbers.is_empty() && !r.full_season
        }
        "should_parse_full_season_release" => {
            r.season_numbers == [i(&a[2])]
                && title_is(1)
                && r.episode_numbers.is_empty()
                && r.absolute_episode_numbers.is_empty()
                && r.full_season
        }
        "should_parse_season_extras" | "should_parse_season_subpack" => {
            r.season_numbers == [i(&a[2])]
                && title_is(1)
                && r.episode_numbers.is_empty()
                && r.absolute_episode_numbers.is_empty()
                && r.full_season
                && r.is_season_extra
        }
        "should_parse_partial_season_release" => {
            r.season_numbers == [i(&a[2])]
                && title_is(1)
                && r.episode_numbers.is_empty()
                && r.absolute_episode_numbers.is_empty()
                && !r.full_season
                && r.is_partial_season
                && r.season_part == Some(i(&a[3]))
        }
        "should_parse_multi_season_release" => {
            title_is(1)
                && r.episode_numbers.is_empty()
                && r.absolute_episode_numbers.is_empty()
                && r.full_season
                && !r.is_partial_season
                && r.is_multi_season()
                && r.season_numbers == ints(&a[2])
        }
        "should_not_be_multi_season_for_a_single_season_release" => !r.is_multi_season() && r.season_numbers == [i(&a[1])],
        "should_parse_single_episode" | "should_parse_japanese_variety_show_format" => {
            r.episode_numbers == [i(&a[3])]
                && r.season_numbers == [i(&a[2])]
                && title_is(1)
                && r.absolute_episode_numbers.is_empty()
                && !r.full_season
        }
        "should_parse_decimal_number_as_special" => {
            r.episode_numbers == [i(&a[3])]
                && r.season_numbers == [i(&a[2])]
                && title_is(1)
                && r.absolute_episode_numbers.is_empty()
                && !r.full_season
                && r.special
        }
        "should_parse_split_episode" => {
            r.episode_numbers == [i(&a[3])]
                && r.season_numbers == [i(&a[2])]
                && title_is(1)
                && r.absolute_episode_numbers.is_empty()
                && !r.full_season
                && r.is_split_episode
        }
        "should_parse_sub_group_from_title_as_release_group" => r.release_group.as_deref() == a[1].as_str(),
        _ => return Ok(false),
    };
    check!(ok, "{summary}");
    Ok(true)
}

/// (fixture, the share of its cases that must pass).
const GATES: &[(&str, f64)] = &[
    ("AbsoluteEpisodeNumberParserFixture", 1.0),
    ("AnimeMetadataParserFixture", 1.0),
    ("AnimeVersionFixture", 1.0),
    ("CrapParserFixture", 1.0),
    ("MultiEpisodeParserFixture", 1.0),
    ("QualityParserFixture", 1.0),
    ("ReleaseGroupParserFixture", 1.0),
    ("SeasonParserFixture", 1.0),
    ("SingleEpisodeParserFixture", 1.0),
    ("SubGroupParserFixture", 1.0),
];

#[test]
fn sonarr_parser_cases() {
    let show_failures = std::env::var_os("SONOKO_PARSER_FAILURES").is_some();
    let mut report = Vec::new();
    let mut below = Vec::new();
    for (fixture, gate) in GATES {
        let mut by_method: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let (mut passed, mut total, mut skipped) = (0usize, 0usize, 0usize);
        for case in load(fixture) {
            let outcome = std::panic::catch_unwind(|| run(&case)).unwrap_or_else(|_| Err("panicked".into()));
            match outcome {
                Ok(false) => skipped += 1,
                Ok(true) => {
                    passed += 1;
                    total += 1;
                    by_method.entry(case.method.clone()).or_default().0 += 1;
                }
                Err(why) => {
                    total += 1;
                    by_method.entry(case.method.clone()).or_default().1 += 1;
                    if show_failures {
                        eprintln!("FAIL {fixture}::{} {:?}\n     {why}", case.method, case.args);
                    }
                }
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let rate = if total == 0 { 1.0 } else { passed as f64 / total as f64 };
        report.push(format!("{fixture}: {passed}/{total} ({:.1}%), {skipped} skipped", rate * 100.0));
        if rate < *gate {
            below.push(format!("{fixture} {:.1}% < {:.1}%", rate * 100.0, gate * 100.0));
        }
    }
    eprintln!("{}", report.join("\n"));
    assert!(below.is_empty(), "below the gate (SONOKO_PARSER_FAILURES=1 lists the cases): {}", below.join(", "));
}

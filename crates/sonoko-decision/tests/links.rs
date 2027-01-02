//! Judging Shoko's links from file names. The cases in `tests/links/` are the duplicates found in a live library on
//! January 1, 2027: the series, numbers and wrong links are real; the rest of each filename is made up.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use sonoko_decision::links::{LinkEpisode, LinkFile, Outcome, Verdict, judge, name_version, place, suspects};

/// (files, episodes, expectations) of a case. Episode IDs are `aid * 1000 + number`.
fn case(name: &str) -> (i64, Vec<LinkFile>, Vec<LinkEpisode>, Value) {
    let path = format!("{}/tests/links/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let case: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let aid = case["aid"].as_i64().unwrap();
    let text = |value: &Value| value.as_str().unwrap().to_string();
    let files = case["files"].as_array().unwrap().iter().map(|file| LinkFile {
        id: file["id"].as_i64().unwrap(),
        name: text(&file["name"]),
        original_name: None,
        folder: text(&file["folder"]),
        episodes: vec![(aid * 1000 + file["episode"].as_i64().unwrap(), 100)],
    });
    let episodes = case["episodes"].as_array().unwrap().iter().map(|episode| LinkEpisode {
        eid: aid * 1000 + episode["number"].as_i64().unwrap(),
        kind: 1,
        number: episode["number"].as_i64().unwrap(),
        titles: episode["titles"].as_array().unwrap().iter().map(text).collect(),
    });
    (aid, files.collect(), episodes.collect(), case["expect"].clone())
}

fn judged(files: &[LinkFile], episodes: &[LinkEpisode]) -> HashMap<i64, Verdict> {
    judge(files, episodes, &HashSet::new()).into_iter().map(|verdict| (verdict.file_id, verdict)).collect()
}

fn check(name: &str) {
    let (aid, files, episodes, expect) = case(name);
    let verdicts = judged(&files, &episodes);
    let mut expected_suspects = HashSet::new();
    for (id, expected) in expect.as_object().into_iter().flatten() {
        let verdict = &verdicts[&id.parse().unwrap()];
        let outcome = serde_json::to_value(verdict.outcome).unwrap();
        assert_eq!(outcome, expected[0], "{name}, file {id}: {verdict:?}");
        assert_eq!(verdict.proposed, expected[1].as_i64().map(|number| aid * 1000 + number), "{name}, file {id}: {verdict:?}");
        assert!(verdict.shared, "{name}, file {id}");
        if verdict.outcome.is_suspect() {
            expected_suspects.insert(verdict.file_id);
        }
    }
    // Nothing else in the series is a finding.
    let found: Vec<&Verdict> = verdicts.values().filter(|v| v.outcome.is_suspect() && !expected_suspects.contains(&v.file_id)).collect();
    assert!(found.is_empty(), "{name}: {found:?}");
    assert_eq!(suspects(&verdicts.values().cloned().collect::<Vec<_>>()), expected_suspects, "{name}");
}

#[test]
fn mislinked_files_are_found_with_their_episode() {
    for name in ["strike-witches-2", "the-reflection", "get-backers", "lupin-the-3rd", "pokemon-episode-1"] {
        check(name);
    }
}

#[test]
fn where_the_numbering_shifts_a_shared_episode_needs_review() {
    check("pokemon-episode-222");
}

#[test]
fn real_duplicates_are_no_findings() {
    for name in ["hanako-kun-2", "misfit-2", "elusive-samurai", "scissor-seven-5", "kokoro-connect"] {
        check(name);
    }
}

#[test]
fn a_name_gives_its_version() {
    assert_eq!(name_version("The Elusive Samurai - S01E02v2 1080p WEB.mkv"), 2);
    assert_eq!(name_version("The Elusive Samurai - S01E02 v2 1080p WEB.mkv"), 2);
    assert_eq!(name_version("[Group] Get Backers - 38v2 [DVD].mkv"), 2);
    assert_eq!(name_version("Scissor.Seven.S05E01.REPACK.1080p.NF.WEB-DL.mkv"), 2);
    assert_eq!(name_version("Scissor.Seven.S05E01.1080p.NF.WEB-DL.mkv"), 1);
}

fn episode(eid: i64, kind: i64, number: i64, title: &str) -> LinkEpisode {
    LinkEpisode { eid, kind, number, titles: vec![title.into()] }
}

fn file(id: i64, name: &str, eid: i64) -> LinkFile {
    LinkFile { id, name: name.into(), original_name: None, folder: "Show".into(), episodes: vec![(eid, 100)] }
}

#[test]
fn a_title_places_a_file_alone_and_shared_or_generic_titles_do_not() {
    let episodes = [
        episode(1, 1, 1, "The Beginning, Part 1"),
        episode(2, 1, 2, "The Beginning, Part 2"),
        episode(3, 1, 3, "Recollection"),
        episode(4, 1, 4, "Recollection"),
        episode(5, 2, 1, "Beach Day"),
    ];
    // Words such as "Part 2" tell titles apart; accents, case and punctuation do not.
    let files = [file(10, "Show - S01E01 - The Beginning (Part 1).mkv", 1), file(11, "Show.S01E07.THE.BEGINNING.PART.2.1080p.WEB.mkv", 1)];
    let verdicts = judged(&files, &episodes);
    assert_eq!((verdicts[&10].outcome, verdicts[&11].outcome), (Outcome::Fits, Outcome::Mislink));
    assert_eq!(verdicts[&11].proposed, Some(2));
    assert!(verdicts[&11].evidence.gap && verdicts[&11].reason.contains("episode 2"), "{}", verdicts[&11].reason);
    // Episode 2 has a file: the same finding, but what is left after the fix is a duplicate.
    let files = [&files[..], &[file(12, "Show - S01E02.mkv", 2)]].concat();
    assert_eq!(judged(&files, &episodes)[&11].outcome, Outcome::MislinkSpare);
    // A title two episodes share, or a special's, says nothing.
    for name in ["Show - S01E09 - Recollection.mkv", "Show - S01E09 - Beach Day.mkv"] {
        let verdict = &judged(&[files[0].clone(), file(13, name, 1)], &episodes)[&13];
        assert_eq!((verdict.outcome, verdict.proposed), (Outcome::Review, None), "{name}");
    }
}

#[test]
fn only_files_sharing_an_episode_need_review_and_a_marked_link_is_right() {
    let episodes: Vec<LinkEpisode> = (1..=4).map(|n| episode(n, 1, n, &format!("Episode {n}"))).collect();
    let alone = [file(10, "Show - S01E09.mkv", 1)];
    assert_eq!(judged(&alone, &episodes)[&10].outcome, Outcome::Unknown);
    let shared = [file(10, "Show - S01E09.mkv", 1), file(11, "Show - S01E01.mkv", 1)];
    let verdicts = judged(&shared, &episodes);
    assert_eq!((verdicts[&10].outcome, verdicts[&11].outcome), (Outcome::Review, Outcome::Fits));
    let marked = judge(&shared, &episodes, &HashSet::from([(10, 1)]));
    assert!(suspects(&marked).is_empty(), "{marked:?}");
    assert_eq!(judge(&shared, &episodes, &HashSet::from([(10, 2)]))[0].outcome, Outcome::Review, "the mark is for another episode");
}

#[test]
fn files_of_several_episodes_parts_and_extras_are_not_judged() {
    let episodes = [episode(1, 1, 1, ""), episode(2, 1, 2, ""), episode(3, 3, 1, "Opening")];
    let mut batch = file(10, "Show - S01E01-E02.mkv", 1);
    batch.episodes.push((2, 100));
    let mut part = file(11, "Show - S01E09.mkv", 1);
    part.episodes[0].1 = 50;
    let files = [batch, part, file(12, "Show - NCOP1.mkv", 3), file(13, "Show - S01E01-E02 (480p).mkv", 1)];
    assert!(judged(&files, &episodes).is_empty());
}

/// Shoko may have renamed the file after its wrong link; the name it was released under still tells.
#[test]
fn the_original_name_counts_too() {
    let episodes: Vec<LinkEpisode> = (1..=12).map(|n| episode(n, 1, n, &format!("Episode {n}"))).collect();
    let mut files: Vec<LinkFile> = (1..=9).map(|n| file(n, &format!("Show - S01E{n:02}.mkv"), n)).collect();
    for file in &mut files {
        file.original_name = Some(format!("[G] Show - {:02}.mkv", file.id));
    }
    files.push(LinkFile { original_name: Some("[G] Show - 10.mkv".into()), ..file(10, "Show - S01E01 (2).mkv", 1) });
    let verdict = &judged(&files, &episodes)[&10];
    assert_eq!(verdict.outcome, Outcome::Review, "{verdict:?}");
    assert!(verdict.reason.contains("original name"), "{}", verdict.reason);
}

#[test]
fn a_file_outside_the_library_is_placed_against_its_series() {
    let (aid, files, episodes, _) = case("strike-witches-2");
    let library: Vec<LinkFile> = files.iter().filter(|file| file.id != 10).cloned().collect();
    let anime = vec![(aid, library, episodes)];
    let placed = place("Strike Witches S02E10 1080p BluRay x265.mkv", None, &anime).unwrap();
    assert_eq!((placed.eid, placed.sure), (aid * 1000 + 10, true), "{placed:?}");
    // Two seasons: the numbering of each tells them apart.
    let (second, files, episodes, _) = case("hanako-kun-2");
    let first: Vec<LinkEpisode> = (1..=12).map(|n| episode(n, 1, n, "")).collect();
    let first_files = (1..=12).map(|n| file(n, &format!("Toilet-bound Hanako-kun - S01E{n:02} 1080p WEB.mkv"), n)).collect();
    let anime = vec![(1, first_files, first), (second, files, episodes)];
    let placed = place("Toilet-bound Hanako-kun - S02E15 720p.mkv", None, &anime).unwrap();
    assert_eq!((placed.aid, placed.eid, placed.sure), (second, second * 1000 + 3, true));
    assert!(place("Toilet-bound Hanako-kun.mkv", None, &anime).is_none());
}

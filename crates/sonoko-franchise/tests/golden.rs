//! Golden layouts: each file in `tests/golden` holds an input and the layout the bible's rules give for it.
//! The expected layouts were written by hand from the bible before the engine existed.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde::Deserialize;
use sonoko_franchise::*;

#[derive(Deserialize)]
struct Case {
    description: String,
    seed: i64,
    #[serde(default)]
    policy: Option<Policy>,
    anime: Vec<AnimeCase>,
    relations: Vec<(i64, i64, String)>,
    #[serde(default)]
    episodes: Vec<(i64, i64, i64, i64)>,
    #[serde(default)]
    overrides: Vec<Override>,
    #[serde(default)]
    global_cuts: Vec<(i64, i64)>,
    #[serde(default)]
    excluded: Vec<i64>,
    expected: Expected,
}

#[derive(Deserialize)]
struct AnimeCase {
    aid: i64,
    kind: String,
    title: String,
    start: Option<String>,
    end: Option<String>,
    eps_regular: Option<i64>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Expected {
    title: String,
    entries: Vec<ExpectedEntry>,
    #[serde(default)]
    absolute: Vec<(i64, i64)>,
    #[serde(default)]
    missing: Vec<i64>,
    #[serde(default)]
    links: Vec<(i64, i64, String)>,
    #[serde(default)]
    needs_review: bool,
    #[serde(default)]
    orphaned: Vec<i64>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ExpectedEntry {
    aid: i64,
    kind: String,
    #[serde(default)]
    badge: Option<String>,
    #[serde(default)]
    season: Option<i64>,
    #[serde(default)]
    approx: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    merged_into: Option<i64>,
}

fn run(case: &Case) -> Expected {
    let anime: HashMap<i64, AnimeFacts> = case
        .anime
        .iter()
        .map(|a| {
            let facts = AnimeFacts {
                aid: a.aid,
                kind: AnimeKind::parse(&a.kind),
                title: a.title.clone(),
                start: a.start.as_deref().and_then(PartialDate::parse),
                end: a.end.as_deref().and_then(PartialDate::parse),
                eps_regular: a.eps_regular,
                start_text: a.start.clone(),
            };
            (a.aid, facts)
        })
        .collect();
    let relations: Vec<RelationEdge> = case
        .relations
        .iter()
        .map(|(aid, related_aid, kind)| RelationEdge { aid: *aid, related_aid: *related_aid, relation: Relation::parse(kind) })
        .collect();
    let episodes: Vec<EpisodeFacts> =
        case.episodes.iter().map(|&(eid, aid, ep_type, number)| EpisodeFacts { eid, aid, ep_type, number }).collect();
    let policy = case.policy.clone().unwrap_or_default();
    let excluded: HashSet<i64> = case.excluded.iter().copied().collect();
    let layout = build_franchise(&Input {
        seed: case.seed,
        anime: &anime,
        relations: &relations,
        episodes: &episodes,
        policy: &policy,
        overrides: &case.overrides,
        global_cuts: &case.global_cuts,
        excluded: &excluded,
    });
    // Invariant: sort_order is dense from 1.
    for (index, entry) in layout.entries.iter().enumerate() {
        assert_eq!(entry.sort_order, index as i64 + 1);
    }
    Expected {
        title: layout.title,
        entries: layout
            .entries
            .into_iter()
            .map(|entry| ExpectedEntry {
                aid: entry.aid,
                kind: entry.kind.to_string(),
                badge: entry.badge.map(|badge| badge.name().to_string()),
                season: entry.season_number,
                approx: entry.approx,
                hidden: entry.hidden,
                merged_into: entry.merged_into,
            })
            .collect(),
        absolute: layout.absolute,
        missing: layout.missing,
        links: layout.links.into_iter().map(|link| (link.aid, link.related_aid, link.relation.name().to_string())).collect(),
        needs_review: layout.needs_review,
        orphaned: layout.orphaned,
    }
}

#[test]
fn golden_layouts() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    assert!(files.len() >= 16);
    let mut failures = Vec::new();
    for file in &files {
        let case: Case =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let actual = run(&case);
        if actual != case.expected {
            failures.push(format!(
                "{} ({})\n  expected: {:?}\n  actual:   {:?}",
                file.file_name().unwrap().to_string_lossy(),
                case.description,
                case.expected,
                actual
            ));
        }
    }
    assert!(failures.is_empty(), "{} of {} golden layouts differ:\n\n{}", failures.len(), files.len(), failures.join("\n\n"));
}

fn load(name: &str) -> Case {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_layout_does_not_depend_on_the_seed() {
    let mut case = load("01-bible-example.json");
    let reference = run(&case);
    for seed in [1, 2, 3, 5] {
        case.seed = seed;
        assert_eq!(run(&case), reference, "seed {seed}");
    }
}

#[test]
fn the_layout_does_not_depend_on_relation_order() {
    for name in ["01-bible-example.json", "05-side-depth-seed-52.json", "10-overrides.json"] {
        let mut case = load(name);
        let reference = run(&case);
        case.relations.reverse();
        case.anime.reverse();
        assert_eq!(run(&case), reference, "{name}");
    }
}

#[test]
fn an_uncached_seed_is_reported_missing() {
    let mut case = load("02-one-sided-missing-and-links.json");
    case.seed = 12;
    let layout = run(&case);
    assert!(layout.entries.is_empty());
    assert_eq!(layout.missing, vec![12]);
}

#[test]
fn partial_dates_and_relations() {
    let date = PartialDate::parse("2026-10").unwrap();
    assert!(date.is_approx());
    assert_eq!((date.earliest(), date.latest()), ((2026, 10, 1), (2026, 10, 31)));
    assert_eq!(PartialDate::parse("2026-10-??").unwrap().day, None);
    assert_eq!(PartialDate::parse("2026-10-05").unwrap().earliest(), (2026, 10, 5));
    assert!(PartialDate::parse("soon").is_none());
    for relation in [
        "sequel",
        "prequel",
        "side_story",
        "parent_story",
        "summary",
        "full_story",
        "alternative_version",
        "same_setting",
        "character",
        "other",
    ] {
        let parsed = Relation::parse(relation);
        assert_eq!(parsed.name(), relation);
        assert_eq!(parsed.reverse().reverse(), parsed);
    }
}

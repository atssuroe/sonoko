//! The decision engine: each of the ten specifications rejects with a readable reason, and the best release wins.

use std::collections::{HashMap, HashSet};

use sonoko_decision::decide::*;
use sonoko_decision::map::{CREDITS, Catalog, EntryInfo, EpisodeInfo, FranchiseInfo, KnownFile, REGULAR};
use sonoko_decision::{CustomFormat, DelayProfile, FormatItem, QualityProfile, ReleaseProfile};

const BD_1080: i64 = 7;
const WEB_1080: i64 = 3;
const WEB_720: i64 = 5;
const HDTV_720: i64 = 4;

/// One franchise, two seasons of 12; S1 ep 1–3 have files, everything else is missing; all monitored.
fn context() -> Context {
    let mut entries = Vec::new();
    let mut absolute = 0;
    for (season, aid) in [(1, 10), (2, 20)] {
        let mut episodes: Vec<EpisodeInfo> = (1..=12)
            .map(|number| {
                absolute += 1;
                EpisodeInfo { eid: aid * 100 + i64::from(number), ep_type: REGULAR, number, absolute: Some(absolute) }
            })
            .collect();
        episodes.push(EpisodeInfo { eid: aid * 100 + 99, ep_type: CREDITS, number: 1, absolute: None });
        entries.push(EntryInfo {
            aid,
            kind: "tv".into(),
            season_number: Some(season),
            titles: vec![format!("Hoshi no Uta S{season}")],
            episodes,
        });
    }
    let franchise = FranchiseInfo { franchise_id: 1, titles: vec!["Hoshi no Uta".into()], entries };
    let catalog =
        Catalog::new(vec![franchise], vec![KnownFile { group: "Known".into(), crc32: "AAAABBBB".into(), aid: 10, eids: vec![1004] }]);

    let mut profile = QualityProfile::new_default("Anime", BD_1080, &[HDTV_720, WEB_720, WEB_1080, BD_1080]);
    profile.upgrade_allowed = true;
    profile.format_items =
        vec![FormatItem { format: 1, name: "Dual Audio".into(), score: 50 }, FormatItem { format: 2, name: "Raw".into(), score: -10000 }];
    let formats = vec![
        CustomFormat::from_sonarr(&serde_json::json!({"id": 1, "name": "Dual Audio", "specifications": [{"name": "dual", "implementation": "ReleaseTitleSpecification", "fields": {"value": "dual[ ._-]?audio"}}]})).unwrap(),
        CustomFormat::from_sonarr(&serde_json::json!({"id": 2, "name": "Raw", "specifications": [{"name": "raw", "implementation": "ReleaseTitleSpecification", "fields": {"value": "\\braw\\b"}}]})).unwrap(),
        CustomFormat::from_sonarr(&serde_json::json!({"id": 3, "name": "Known", "specifications": [{"name": "known", "implementation": "GroupCrcKnownSpecification", "fields": {}}]})).unwrap(),
        CustomFormat::from_sonarr(&serde_json::json!({"id": 4, "name": "Preferred group", "specifications": [{"name": "gid", "implementation": "AnidbGroupSpecification", "fields": {"value": ["555"]}}]})).unwrap(),
    ];

    let monitored: HashSet<i64> = (1001..=1012).chain(2001..=2012).collect();
    let existing: HashMap<i64, ExistingFile> = (1001..=1003)
        .map(|eid| (eid, ExistingFile { quality_id: WEB_720, format_score: 0, group: Some("Grp".into()), version: 1 }))
        .collect();
    let rules = Rules {
        franchise_id: 1,
        profile,
        release_profiles: vec![ReleaseProfile {
            id: 1,
            name: "no cams".into(),
            enabled: true,
            required: vec![],
            ignored: vec!["CAM".into(), "BadGroup".into()],
            indexer_id: 0,
            tags: Default::default(),
            excluded_tags: Default::default(),
        }],
        delay: DelayProfile::default_profile(),
        monitored,
        missing_by_entry: HashMap::from([(10, (1004..=1012).collect()), (20, (2001..=2012).collect())]),
        existing,
        runtime: HashMap::new(),
        audio: Default::default(),
        english_groups: Vec::new(),
    };
    let mut context = Context::new(catalog);
    context.rules.insert(1, rules);
    context.formats = formats;
    context.sizes = HashMap::from([
        (BD_1080, SizeRange { min: 4.0, max: Some(155.0), preferred: 95.0 }),
        (WEB_1080, SizeRange { min: 4.0, max: Some(130.0), preferred: 30.0 }),
        (WEB_720, SizeRange { min: 3.0, max: Some(130.0), preferred: 20.0 }),
        (HDTV_720, SizeRange { min: 3.0, max: Some(125.0), preferred: 20.0 }),
    ]);
    context.anidb_groups = HashMap::from([("goodsubs".to_string(), 555)]);
    context.known_files = HashSet::from([("known".to_string(), "aaaabbbb".to_string())]);
    context
}

fn release(title: &str, protocol: Protocol, megabytes: i64) -> ReleaseInfo {
    ReleaseInfo {
        guid: format!("guid-{title}"),
        title: title.into(),
        size: megabytes * 1_048_576,
        protocol,
        indexer_id: 1,
        indexer: "Nyaa".into(),
        indexer_priority: 25,
        age_minutes: 600.0,
        seeders: if protocol == Protocol::Torrent { Some(10) } else { None },
        leechers: None,
        download_url: None,
        magnet_url: None,
        info_hash: None,
        info_url: None,
        publish_date: None,
        categories: vec![5070],
        indexer_flags: 0,
        anidb_aid: None,
        anidb_eid: None,
        audio_languages: None,
    }
}

fn reasons(decision: &Decision) -> String {
    decision.rejections.iter().map(|rejection| rejection.reason.as_str()).collect::<Vec<_>>().join(" | ")
}

fn rejected_with(context: &Context, release: ReleaseInfo, fragment: &str) {
    let title = release.title.clone();
    let decision = decide(context, release);
    assert!(reasons(&decision).contains(fragment), "{title}: expected a rejection containing {fragment:?}, got {:?}", reasons(&decision));
}

#[test]
fn a_good_release_is_approved() {
    let c = context();
    let decision = decide(&c, release("[GoodSubs] Hoshi no Uta - 05 (1080p) [Dual Audio]", Protocol::Torrent, 1400));
    assert!(decision.approved(), "{}", reasons(&decision));
    assert_eq!(decision.mapping.as_ref().unwrap().eids, vec![1005]);
    let names: Vec<&str> = decision.custom_formats.iter().map(|format| format.name.as_str()).collect();
    assert_eq!(names, ["Dual Audio", "Preferred group"]);
    assert_eq!(decision.custom_format_score, 50);
}

/// A release taken once isn't taken again for the same episode, by any of its names; a better one still is.
#[test]
fn nothing_is_downloaded_twice() {
    let mut c = context();
    let title = "[GoodSubs] Hoshi no Uta - 05 (1080p) [Dual Audio]";
    c.downloaded.push(Downloaded { eids: vec![1005], title: title.to_uppercase(), ..Downloaded::default() });
    rejected_with(&c, release(title, Protocol::Torrent, 1400), "Already downloaded");
    assert!(decide(&c, release("[GoodSubs] Hoshi no Uta - 05v2 (1080p) [Dual Audio]", Protocol::Torrent, 1400)).approved());
    c.downloaded = vec![Downloaded { eids: vec![1006], title: title.into(), ..Downloaded::default() }];
    assert!(decide(&c, release(title, Protocol::Torrent, 1400)).approved(), "another episode's");
    // What a file there scores, measured like a release.
    assert_eq!(score_of_name(&c, &c.rules[&1], title, 0), 50);
}

#[test]
fn every_specification_has_a_reason() {
    let mut c = context();
    // Parse and map.
    rejected_with(&c, release("!!!", Protocol::Torrent, 100), "Unable to parse");
    rejected_with(&c, release("[Grp] Some Other Show - 05 [1080p]", Protocol::Torrent, 1400), "Unknown series");
    // 1. Blocklist.
    c.blocklist.push(Blocked { title: Some("[Grp] Hoshi no Uta - 06 [1080p]".into()), ..Blocked::default() });
    rejected_with(&c, release("[Grp] Hoshi no Uta - 06 [1080p]", Protocol::Torrent, 1400), "blocklisted");
    // 2. Monitoring and mapping.
    c.rules.get_mut(&1).unwrap().monitored.remove(&1007);
    rejected_with(&c, release("[Grp] Hoshi no Uta - 07 [1080p]", Protocol::Torrent, 1400), "not monitored");
    rejected_with(&c, release("[Grp] Hoshi no Uta - 07.5 [1080p] [ABCDEF12]", Protocol::Torrent, 1400), "manual mapping");
    // 3. Queue.
    c.queue.push(QueuedGrab { eids: vec![1008], quality_id: BD_1080, format_score: 0 });
    rejected_with(&c, release("[Grp] Hoshi no Uta - 08 [WEB 1080p]", Protocol::Torrent, 1400), "download queue");
    // 4. Delay and protocol.
    let mut delayed = context();
    delayed.rules.get_mut(&1).unwrap().delay.torrent_delay = 120;
    delayed.rules.get_mut(&1).unwrap().delay.bypass_if_highest_quality = false;
    let mut young = release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Torrent, 1400);
    young.age_minutes = 30.0;
    let decision = decide(&delayed, young);
    assert!(decision.temporarily_rejected() && reasons(&decision).contains("90 min left"), "{}", reasons(&decision));
    delayed.rules.get_mut(&1).unwrap().delay.enable_usenet = false;
    rejected_with(&delayed, release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Usenet, 1400), "Usenet is not enabled");
    // 5. Quality and size.
    rejected_with(&c, release("[Grp] Hoshi no Uta - 09 [DVD 480p]", Protocol::Torrent, 400), "not wanted in profile");
    rejected_with(&c, release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Torrent, 20), "smaller than the minimum");
    rejected_with(&c, release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Torrent, 9000), "larger than the maximum");
    let mut limits = context();
    limits.maximum_size_mb = 2000;
    limits.minimum_age_minutes = 60;
    rejected_with(&limits, release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Torrent, 2500), "over the maximum size");
    let mut fresh = release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Usenet, 1400);
    fresh.age_minutes = 10.0;
    let decision = decide(&limits, fresh);
    assert!(decision.temporarily_rejected() && reasons(&decision).contains("minimum age"), "{}", reasons(&decision));
    // 6. Release profiles.
    rejected_with(&c, release("[BadGroup] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Torrent, 1400), "ignored term: BadGroup");
    // 7. Seeders and retention.
    let mut dead = release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Torrent, 1400);
    dead.seeders = Some(0);
    rejected_with(&c, dead, "Not enough seeders");
    c.retention_days = 30;
    let mut old = release("[Grp] Hoshi no Uta - 09 [WEB 1080p]", Protocol::Usenet, 1400);
    old.age_minutes = 40.0 * 1440.0;
    rejected_with(&c, old, "retention");
    // 8. Minimum custom format score.
    c.rules.get_mut(&1).unwrap().profile.min_format_score = 0;
    rejected_with(&c, release("[Grp] Hoshi no Uta - 09 [RAW][WEB 1080p]", Protocol::Torrent, 1400), "below the profile's minimum");
    // 9. Upgrades.
    rejected_with(&c, release("[Grp] Hoshi no Uta - 02 [HDTV 720p]", Protocol::Torrent, 600), "Not an upgrade");
    assert!(decide(&c, release("[Grp] Hoshi no Uta - 02 [WEB 1080p]", Protocol::Torrent, 1400)).approved());
    assert!(decide(&c, release("[Grp] Hoshi no Uta - 02v2 [WEB 720p]", Protocol::Torrent, 600)).approved(), "same-group version bump");
    rejected_with(&c, release("[Other] Hoshi no Uta - 02v2 [WEB 720p]", Protocol::Torrent, 600), "Not an upgrade");
    // 10. Batches.
    rejected_with(&c, release("[Grp] Hoshi no Uta - 01-03 [WEB 720p] [Batch]", Protocol::Torrent, 1500), "below the 50% needed");
    let batch = decide(&c, release("[Grp] Hoshi no Uta S2 (01-12) [BD 1080p] [Batch]", Protocol::Torrent, 14000));
    assert!(batch.approved(), "{}", reasons(&batch));
}

#[test]
fn low_confidence_is_marked_and_blocks_automatic_grabs() {
    let mut c = context();
    let decision = decide(&c, release("[Grp] Hoshi no Uta Extra - 05 [WEB 1080p]", Protocol::Torrent, 1400));
    assert!(decision.uncertain && decision.approved(), "{}", reasons(&decision));
    c.automatic = true;
    rejected_with(&c, release("[Grp] Hoshi no Uta Extra - 05 [WEB 1080p]", Protocol::Torrent, 1400), "Mapping confidence");
}

#[test]
fn the_best_release_comes_first() {
    let c = context();
    let mut few_seeds = release("[A] Hoshi no Uta - 05 [WEB 1080p]", Protocol::Torrent, 700);
    few_seeds.seeders = Some(2);
    let decisions = decide_all(
        &c,
        vec![
            release("[B] Hoshi no Uta - 05 [WEB 720p]", Protocol::Torrent, 500),
            few_seeds,
            release("[C] Hoshi no Uta - 05 [WEB 1080p]", Protocol::Torrent, 700),
            release("[D] Hoshi no Uta - 05 [WEB 1080p] [Dual Audio]", Protocol::Torrent, 700),
            release("[E] Hoshi no Uta - 05 [DVD]", Protocol::Torrent, 500),
            release("[Known] Hoshi no Uta - 04 [BD 1080p] [AAAABBBB]", Protocol::Torrent, 2000),
        ],
    );
    let order: Vec<&str> = decisions.iter().map(|decision| &decision.release.title[1..2]).collect();
    // BD beats WEB; Dual Audio's score beats seeders; more seeders break the tie; rejected last.
    assert_eq!(order, ["K", "D", "C", "A", "B", "E"]);
    assert!(decisions[0].custom_formats.iter().any(|format| format.name == "Known"));
    assert!(!decisions.last().unwrap().approved());
}

#[test]
fn the_raw_format_spares_groups_named_raws() {
    use sonoko_decision::{RAW_HARDSUB, default_formats};
    let regex = fancy_regex::Regex::new(&format!("(?i){RAW_HARDSUB}")).unwrap();
    for (title, raw) in [
        ("[Erai-raws] Show - 02 [720p]", false),
        ("[Ohys-Raws] Show - 02 (RAW 1280x720 x264 AAC)", true),
        ("[Group] Show - 02 [Raw][1080p]", true),
        ("[Group] Show - 02 [HardSub][1080p]", true),
        ("[SubsPlease] Show - 02 (1080p)", false),
    ] {
        assert_eq!(regex.is_match(title).unwrap(), raw, "{title}");
    }
    assert!(default_formats().iter().any(|(format, _)| format.specifications[0].fields["value"] == RAW_HARDSUB));
}

fn tagged(title: &str, aid: i64, eid: Option<i64>) -> ReleaseInfo {
    ReleaseInfo { anidb_aid: Some(aid), anidb_eid: eid, indexer: "Anime Tosho".into(), ..release(title, Protocol::Torrent, 1400) }
}

#[test]
fn anidb_tags_place_a_release_its_title_cannot() {
    let c = context();
    // The title names no known show: by title alone it is unknown; tagged, it is S2 ep 4.
    let decision = decide(&c, tagged("[GoodSubs] Star Song Second Verse - 04 (1080p)", 20, Some(2004)));
    let mapping = decision.mapping.as_ref().expect("mapped by its tags");
    assert_eq!((mapping.aid, mapping.eids.clone(), mapping.resolved), (20, vec![2004], sonoko_decision::map::Resolved::AniDbId));
    assert!(decision.approved(), "{}", reasons(&decision));
    assert!(!decision.uncertain);
    // Agreeing with the title, a batch keeps the title's range.
    let batch = decide(&c, tagged("[GoodSubs] Star Song Second Verse - 01-12 (1080p) [Batch]", 20, None));
    assert_eq!(batch.mapping.as_ref().unwrap().eids, (2001..=2012).collect::<Vec<_>>());
}

#[test]
fn anidb_tags_that_disagree_are_uncertain() {
    let c = context();
    // Tagged ep 4, the title says 5: the tag wins, but nothing is grabbed automatically.
    let decision = decide(&c, tagged("[GoodSubs] Hoshi no Uta S2 - 05 (1080p)", 20, Some(2004)));
    let mapping = decision.mapping.as_ref().unwrap();
    assert_eq!(mapping.eids, vec![2004]);
    assert!(decision.uncertain);
    assert!(mapping.note.as_deref().unwrap_or_default().contains("2004"));
    // Tagged as an anime not in the library: the title decides.
    let elsewhere = decide(&c, tagged("[GoodSubs] Hoshi no Uta - 05 (1080p)", 999, Some(99_999)));
    assert_eq!(elsewhere.mapping.as_ref().unwrap().eids, vec![1005]);
}

#[test]
fn the_audio_rule_wants_a_sign_of_english_or_refuses_dub_only() {
    use sonoko_decision::language::AudioRule;
    let mut c = context();
    c.rules.get_mut(&1).unwrap().audio = AudioRule::English;
    rejected_with(&c, release("[GoodSubs] Hoshi no Uta - 05 (1080p)", Protocol::Torrent, 1400), "No sign of English audio");
    let dual = decide(&c, release("[GoodSubs] Hoshi no Uta - 05 (1080p) [Dual Audio]", Protocol::Torrent, 1400));
    assert!(dual.approved(), "{}", reasons(&dual));
    let dub = decide(&c, release("[GoodSubs] Hoshi no Uta - 05 [English Dub] (1080p)", Protocol::Torrent, 1400));
    assert!(dub.approved(), "{}", reasons(&dub));
    c.dub_groups = vec!["goodsubs".into()];
    let group = decide(&c, release("[GoodSubs] Hoshi no Uta - 05 (1080p)", Protocol::Torrent, 1400));
    assert!(group.approved(), "a dub group: {}", reasons(&group));

    let mut c = context();
    c.rules.get_mut(&1).unwrap().audio = AudioRule::Japanese;
    rejected_with(&c, release("[GoodSubs] Hoshi no Uta - 05 [English Dub] (1080p)", Protocol::Torrent, 1400), "English dub only");
    let dual = decide(&c, release("[GoodSubs] Hoshi no Uta - 05 (1080p) [Dual Audio]", Protocol::Torrent, 1400));
    assert!(dual.approved(), "dual audio has Japanese: {}", reasons(&dual));
    let plain = decide(&c, release("[GoodSubs] Hoshi no Uta - 05 (1080p)", Protocol::Torrent, 1400));
    assert!(plain.approved(), "{}", reasons(&plain));
}

#[test]
fn known_audio_tracks_outweigh_the_name() {
    use sonoko_decision::language::AudioRule;
    let mut c = context();
    c.rules.get_mut(&1).unwrap().audio = AudioRule::English;
    let tracks = |title: &str, languages: &[&str]| ReleaseInfo {
        audio_languages: Some(languages.iter().map(|language| (*language).to_string()).collect()),
        ..release(title, Protocol::Torrent, 1400)
    };
    // No dub sign in the name, but an English track: accepted.
    let confirmed = decide(&c, tracks("[GoodSubs] Hoshi no Uta - 05 (1080p)", &["japanese", "english"]));
    assert!(confirmed.approved(), "{}", reasons(&confirmed));
    // "Dual Audio" in the name, but only a Japanese track: rejected.
    rejected_with(&c, tracks("[GoodSubs] Hoshi no Uta - 05 (1080p) [Dual Audio]", &["japanese"]), "Its audio tracks are japanese");
    // A track of unknown language: the name decides.
    let unknown = decide(&c, tracks("[GoodSubs] Hoshi no Uta - 05 (1080p) [Dual Audio]", &["japanese", "unknown"]));
    assert!(unknown.approved(), "{}", reasons(&unknown));

    c.rules.get_mut(&1).unwrap().audio = AudioRule::Japanese;
    rejected_with(&c, tracks("[GoodSubs] Hoshi no Uta - 05 (1080p)", &["english"]), "this franchise wants Japanese audio");
    let japanese = decide(&c, tracks("[GoodSubs] Hoshi no Uta - 05 [English Dub] (1080p)", &["english", "japanese"]));
    assert!(japanese.approved(), "a Japanese track despite the name: {}", reasons(&japanese));
}

#[test]
fn a_franchise_learned_dub_group_counts_there_only() {
    use sonoko_decision::language::AudioRule;
    let mut c = context();
    let rules = c.rules.get_mut(&1).unwrap();
    rules.audio = AudioRule::English;
    rules.english_groups = vec!["goodsubs".into()];
    let learned = decide(&c, release("[GoodSubs] Hoshi no Uta - 05 (1080p)", Protocol::Torrent, 1400));
    assert!(learned.approved(), "{}", reasons(&learned));
    rejected_with(&c, release("[OtherGroup] Hoshi no Uta - 05 (1080p)", Protocol::Torrent, 1400), "No sign of English audio");
}

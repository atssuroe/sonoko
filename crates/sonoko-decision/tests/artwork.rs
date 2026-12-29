//! Which entry supplies each picture, in every Shokofin setup of `docs/artwork.md`'s test matrix.

use sonoko_decision::artwork::{
    Entry, Facts, ImageSettings, Item, ItemKind, Keep, Keys, Label, Library, OwnTarget, Place, Preferred, keep, match_season, own_targets,
    shared,
};

fn item(id: &str, kind: ItemKind, label: &str, series: Option<i64>) -> Item {
    Item { id: id.into(), kind, number: None, show_id: None, label: Label::parse(label), series, group: None }
}

fn show(id: &str, label: &str, series: i64) -> Item {
    item(id, ItemKind::Show, label, Some(series))
}

fn season(id: &str, show: &str, number: i64, label: &str, series: i64) -> Item {
    Item { number: Some(number), show_id: Some(show.into()), ..item(id, ItemKind::Season, label, Some(series)) }
}

fn specials(id: &str, show: &str) -> Item {
    Item { number: Some(0), show_id: Some(show.into()), ..item(id, ItemKind::Season, "", None) }
}

fn group_collection(id: &str, group: i64) -> Item {
    Item { group: Some(group), ..item(id, ItemKind::Collection, "", None) }
}

fn entries(items: &[Item], facts: &Facts) -> Vec<Option<Entry>> {
    let library = Library::new(items);
    items.iter().map(|item| library.entry(item, facts)).collect()
}

fn series(id: i64) -> Option<Entry> {
    Some(Entry::ShokoSeries(id))
}

#[test]
fn labels_name_what_they_are() {
    assert_eq!(Label::parse("shoko://series/12"), Some(Label::Shoko(12)));
    assert_eq!(Label::parse("shoko://series/t6770"), Some(Label::Tmdb("6770".into())));
    assert_eq!(Label::parse("t5f0a1b2c3d4e5f6071829304"), Some(Label::Tmdb("5f0a1b2c3d4e5f6071829304".into())));
    assert_eq!(Label::parse("T55"), Some(Label::TmdbMovie(55)));
    assert_eq!(Label::parse("Ʇ9"), Some(Label::TmdbCollection(9)));
    for other in ["", "t", "T", "x1", "0", "shoko://file/3"] {
        assert_eq!(Label::parse(other), None, "{other}");
    }
}

#[test]
fn a_show_per_anime_shares_its_season() {
    let items = [show("a", "1", 1), season("a1", "a", 1, "1", 1), specials("a0", "a"), show("b", "2", 2), season("b1", "b", 1, "2", 2)];
    let found = entries(&items, &Facts::default());
    assert_eq!(found, [series(1), series(1), series(1), series(2), series(2)]);
    let pairs: Vec<(&str, &Entry)> = items.iter().zip(&found).map(|(item, entry)| (item.id.as_str(), entry.as_ref().unwrap())).collect();
    let shared = shared(pairs);
    assert_eq!(shared[&Entry::ShokoSeries(1)], ["a", "a1", "a0"]);
    assert_eq!(shared[&Entry::ShokoSeries(2)], ["b", "b1"]);
}

#[test]
fn a_group_show_has_its_main_series_pictures() {
    // Seasons in release order, but the group's main series is the second one: the show's label says so.
    let items = [show("a", "2", 2), season("a1", "a", 1, "1", 1), season("a2", "a", 2, "2", 2), specials("a0", "a")];
    assert_eq!(entries(&items, &Facts::default()), [series(2), series(1), series(2), series(1)], "specials follow season 1, not the show");
}

#[test]
fn alternate_episodes_make_two_seasons_of_one_entry() {
    let items = [show("a", "1", 1), season("a1", "a", 1, "1", 1), season("a2", "a", 2, "1", 1)];
    assert_eq!(entries(&items, &Facts::default()), [series(1), series(1), series(1)]);
}

#[test]
fn a_tmdb_show_is_reached_from_its_first_season() {
    let items = [show("a", "t6770", 1), season("a1", "a", 1, "t6770", 1), season("a2", "a", 2, "t6771", 2)];
    let mut facts = Facts { season_show: [("6770".to_string(), 2207)].into(), ..Default::default() };
    let seasons = [Some(Entry::TmdbSeason("6770".into())), Some(Entry::TmdbSeason("6771".into()))];
    assert_eq!(entries(&items, &facts)[0], Some(Entry::TmdbShow(2207)));
    assert_eq!(entries(&items, &facts)[1..], seasons);

    // "Use Shoko metadata": the show (only) has the main series' of the group its anime is in.
    facts.tmdb_uses_shoko = true;
    facts.series_group = [(1, 7)].into();
    facts.group_main = [(7, 2)].into();
    assert_eq!(entries(&items, &facts)[0], series(2));
    assert_eq!(entries(&items, &facts)[1..], seasons);

    assert_eq!(entries(&items, &Facts::default())[0], None, "Shoko not asked: not known, rather than season 1's");
}

#[test]
fn films_in_the_tmdb_structure() {
    let items = [
        item("m1", ItemKind::Movie, "T55", Some(3)),
        // A film kept inside the shows is a show of one season.
        show("s", "T55", 3),
        season("s1", "s", 1, "T55", 3),
        show("lone", "T56", 4),
        item("c", ItemKind::Collection, "Ʇ9", None),
    ];
    let facts = Facts { movie_collection: [(55, Some(9)), (56, None)].into(), ..Default::default() };
    assert_eq!(
        entries(&items, &facts),
        [
            Some(Entry::TmdbMovie(55)),
            Some(Entry::TmdbCollection(9)),
            Some(Entry::TmdbMovie(55)),
            Some(Entry::TmdbMovie(56)),
            Some(Entry::TmdbCollection(9))
        ]
    );
}

#[test]
fn a_film_without_a_poster_of_its_own_has_its_series() {
    let items = [
        item("m1", ItemKind::Movie, "31", Some(3)),
        item("m2", ItemKind::Movie, "32", Some(3)),
        item("c", ItemKind::Collection, "3", None),
        item("m9", ItemKind::Movie, "99", Some(9)),
    ];
    let facts = Facts { episode_poster: [(31, false), (32, true)].into(), ..Default::default() };
    assert_eq!(entries(&items, &facts), [series(3), Some(Entry::ShokoEpisode(32)), series(3), None]);
}

#[test]
fn a_group_collection_has_its_main_shows_pictures() {
    let facts = |main| Facts { group_main: [(7, main)].into(), season_show: [("6770".to_string(), 2207)].into(), ..Default::default() };
    // The main series is season 2 of a show whose own main series is another.
    let grouped = [show("a", "1", 1), season("a1", "a", 1, "1", 1), season("a2", "a", 2, "2", 2), group_collection("c", 7)];
    assert_eq!(entries(&grouped, &facts(2))[3], series(1));
    // In the TheMovieDb structure: the TMDB show.
    let tmdb = [show("a", "t6770", 1), season("a1", "a", 1, "t6770", 1), group_collection("c", 7)];
    assert_eq!(entries(&tmdb, &facts(1))[2], Some(Entry::TmdbShow(2207)));
    // The main series is a film in a film library: the series, even if the film has a poster of its own.
    let film = [item("m", ItemKind::Movie, "31", Some(3)), group_collection("c", 7)];
    assert_eq!(entries(&film, &facts(3))[1], series(3));
    // The main series isn't in Jellyfin.
    assert_eq!(entries(&film, &facts(8))[1], None);
}

#[test]
fn image_settings_follow_the_structure() {
    let items = [
        show("lone", "1", 1),
        season("lone1", "lone", 1, "1", 1),
        show("grouped", "2", 2),
        season("g1", "grouped", 1, "2", 2),
        season("g2", "grouped", 2, "3", 3),
        specials("g0", "grouped"),
        show("tmdb", "t6770", 4),
        season("t1", "tmdb", 1, "t6770", 4),
        item("m", ItemKind::Movie, "T5", Some(5)),
        group_collection("c", 7),
        item("tc", ItemKind::Collection, "Ʇ9", None),
    ];
    let library = Library::new(&items);
    let names: Vec<Vec<&str>> = items.iter().map(|item| library.image_settings(item, &Facts::default())).collect();
    assert_eq!(
        names,
        [
            vec!["AnidbAnime", "ShokoSeries"],
            vec!["AnidbSeason", "ShokoSeason"],
            vec!["ShokoSeries"],
            vec!["ShokoSeason"],
            vec!["ShokoSeason"],
            vec!["ShokoSeason"],
            vec!["TmdbShow"],
            vec!["TmdbSeason"],
            vec!["TmdbMovie"],
            vec!["ShokoCollection"],
            vec!["TmdbCollection"],
        ]
    );
}

#[test]
fn use_preferred_is_read_from_the_setting_that_applies() {
    let settings = |default, enabled: &[(&str, bool)]| ImageSettings {
        default_preferred: default,
        enabled: enabled.iter().map(|(name, on)| (name.to_string(), *on)).collect(),
    };
    let both = ["AnidbSeason", "ShokoSeason"];
    assert_eq!(settings(true, &[]).preferred(&both), (Preferred::On, vec![]));
    assert_eq!(settings(false, &[]).preferred(&both), (Preferred::Off, vec!["Default".into()]));
    assert_eq!(settings(true, &[("ShokoSeason", false)]).preferred(&["ShokoSeason"]), (Preferred::Off, vec!["ShokoSeason".into()]));
    assert_eq!(settings(true, &[("ShokoSeason", false)]).preferred(&both), (Preferred::Unsure, vec!["ShokoSeason".into()]));
    assert_eq!(settings(false, &[("TmdbShow", true)]).preferred(&["TmdbShow"]), (Preferred::On, vec![]));
}

/// Which items get which picture of their own, for Shoko series 1 to 9 that are anime 11 to 19.
fn own<'a>(items: &[Item], targets: &[&'a str], wide: bool) -> Vec<(String, &'a str)> {
    let targets: Vec<OwnTarget> = targets.iter().map(|name| OwnTarget { name, wide }).collect();
    let library = Library::new(items);
    let keys = Keys {
        anime: (1..10).map(|id| (id, id + 10)).collect(),
        episodes: [(100, 1100), (101, 1101)].into(),
        group_anime: [(7, vec![11, 12])].into(),
    };
    let facts = Facts { group_main: [(7, 1)].into(), ..Default::default() };
    let places: Vec<(&str, Place)> = items.iter().map(|item| (item.id.as_str(), library.place(item, &facts, &keys))).collect();
    let places: Vec<(&str, &Place)> = places.iter().map(|(id, place)| (*id, place)).collect();
    own_targets(&places, &targets).into_iter().map(|(id, target)| (id.to_string(), target)).collect()
}

#[test]
fn an_own_picture_finds_its_item_after_a_regrouping() {
    let target = ["show:anidb:11"];
    let apart = [show("a", "1", 1), season("a1", "a", 1, "1", 1), show("b", "2", 2), season("b1", "b", 1, "2", 2)];
    assert_eq!(own(&apart, &target, false), [("a".into(), "show:anidb:11")], "the show, not its season");
    // Grouped, with anime 1 first and then with a predecessor before it.
    let together = [show("c", "1", 1), season("c1", "c", 1, "1", 1), season("c2", "c", 2, "2", 2)];
    assert_eq!(own(&together, &target, false), [("c".into(), "show:anidb:11")]);
    let after = [show("d", "3", 3), season("d1", "d", 1, "3", 3), season("d2", "d", 2, "1", 1)];
    assert_eq!(own(&after, &target, true), [("d".into(), "show:anidb:11")]);
    assert_eq!(own(&after, &target, false), [], "a show that joined another doesn't bring its poster");
    // The show's own comes before one kept for an anime it only holds.
    let both = ["show:anidb:11", "show:anidb:13"];
    assert_eq!(own(&after, &both, true), [("d".into(), "show:anidb:13")]);
    // Another library still has the anime as a show of its own: only that one.
    let mixed: Vec<Item> = apart.into_iter().chain(after).collect();
    assert_eq!(own(&mixed, &target, true), [("a".into(), "show:anidb:11")]);
}

#[test]
fn an_own_picture_can_be_any_items() {
    let items = [
        show("s", "1", 1),
        season("s1", "s", 1, "1", 1),
        specials("s0", "s"),
        show("t", "t6770", 4),
        season("t1", "t", 1, "t6770", 4),
        item("m1", ItemKind::Movie, "100", Some(5)),
        item("m2", ItemKind::Movie, "101", Some(5)),
        item("m3", ItemKind::Movie, "T5", Some(6)),
        group_collection("c", 7),
    ];
    let targets = [
        "season:anidb:11",
        "specials:anidb:11",
        "show:anidb:14",
        "season:tmdb:season:6770",
        "movie:anidb-ep:1101",
        "movie:tmdb:movie:5",
        "collection:anidb:12",
    ];
    let found = own(&items, &targets, true);
    let expected = [
        ("c", "collection:anidb:12"),
        ("m2", "movie:anidb-ep:1101"),
        ("m3", "movie:tmdb:movie:5"),
        ("s0", "specials:anidb:11"),
        ("s1", "season:anidb:11"),
        ("t", "show:anidb:14"),
        ("t1", "season:tmdb:season:6770"),
    ];
    assert_eq!(found, expected.map(|(id, target)| (id.to_string(), target)), "one film of a series apart from the other");
}

#[test]
fn a_picture_lost_twice_in_a_day_is_left() {
    assert_eq!(keep(None, Some("x")), Keep::Put);
    assert_eq!(keep(Some((Some("x"), true)), Some("x")), Keep::Fine);
    assert_eq!(keep(Some((Some("x"), false)), Some("y")), Keep::PutBack);
    assert_eq!(keep(Some((Some("x"), false)), None), Keep::PutBack);
    assert_eq!(keep(Some((Some("x"), true)), Some("y")), Keep::Leave);
    assert_eq!(keep(Some((None, false)), None), Keep::PutBack, "a tag never read proves nothing");
}

#[test]
fn an_anime_is_the_tmdb_season_most_of_it_is_in() {
    let (one, two) = (Some((4400, 1)), Some((4400, 2)));
    let whole = match_season(&[two, two, two]).unwrap();
    assert_eq!((whole.show, whole.season, whole.is_certain()), (4400, 2, true));
    // Three of five is enough, and half is not. Unlinked episodes count against it.
    assert!(match_season(&[two, two, two, one, None]).unwrap().is_certain());
    let half = match_season(&[one, two, one, two]).unwrap();
    assert_eq!((half.season, half.is_certain()), (1, false));
    assert!(!match_season(&[one, None, None]).unwrap().is_certain());
    assert_eq!(match_season(&[None, None]), None);
    assert_eq!(match_season(&[]), None);
}

#[test]
fn an_episodes_picture_is_on_its_own_entry() {
    let items = [
        show("s", "1", 1),
        item("e1", ItemKind::Episode, "31", Some(1)),
        item("e2", ItemKind::Episode, "t440013", Some(1)),
        item("e3", ItemKind::Episode, "T5", Some(1)),
    ];
    let library = Library::new(&items);
    let entries: Vec<Option<Entry>> = items[1..].iter().map(|item| library.entry(item, &Facts::default())).collect();
    assert_eq!(entries, [Some(Entry::ShokoEpisode(31)), Some(Entry::TmdbEpisode(440013)), Some(Entry::TmdbMovie(5))]);
    assert_eq!(library.image_settings(&items[1], &Facts::default()), ["AnidbEpisode", "ShokoEpisode"]);
    assert_eq!(library.image_settings(&items[2], &Facts::default()), ["TmdbEpisode"]);
    assert_eq!(library.place(&items[1], &Facts::default(), &Default::default()).main, None, "none is kept for it alone");
}

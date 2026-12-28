//! Which entry supplies each picture, in every Shokofin setup of `docs/artwork.md`'s test matrix.

use sonoko_decision::artwork::{Entry, Facts, ImageSettings, Item, ItemKind, Label, Library, Preferred, shared};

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

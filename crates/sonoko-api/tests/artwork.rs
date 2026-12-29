//! The Artwork page's data, against a Jellyfin and a Shoko that only answer reads.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{KEY, api};
use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_shoko::{ShokoAuth, ShokoSettings};
use sonoko_store::{AnimeRow, TitleRow};
use tower::ServiceExt;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CONFIG: &str = "/Plugins/5216ccbf-d24a-4eb3-8a7e-7da4230b7052/Configuration";

/// Anime 1, its sequel 2 and a film 3, in Shoko as series 101 to 103.
async fn franchise(state: &AppState) -> i64 {
    let mut tx = state.store.begin().await.unwrap();
    for aid in [1, 2, 3] {
        let row = AnimeRow {
            aid,
            kind: if aid == 3 { "movie" } else { "tv_series" }.into(),
            main_title: format!("Anime {aid}"),
            eps_regular: Some(1),
            start_date: Some(format!("20{:02}-01-01", 10 + aid)),
            end_date: None,
            restricted: false,
            description: None,
            poster_url: None,
            shoko_series_id: Some(100 + aid),
            titles: vec![TitleRow { kind: "main".into(), lang: "x-jat".into(), title: format!("Anime {aid}") }],
        };
        sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
    }
    for (aid, related_aid, kind) in [(1, 2, "sequel"), (2, 1, "prequel"), (2, 3, "sequel"), (3, 2, "prequel")] {
        sonoko_store::upsert_relation(&mut tx, &sonoko_store::RelationRow { aid, related_aid, kind: kind.into() }).await.unwrap();
    }
    tx.commit().await.unwrap();
    api(state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await.body["id"].as_i64().unwrap()
}

async fn answer(server: &MockServer, route: &str, body: Value) {
    Mock::given(method("GET")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(server).await;
}

struct World {
    state: AppState,
    id: i64,
    jellyfin: MockServer,
    shoko: MockServer,
}

impl World {
    async fn new(config: Value, items: Value, collections: Value) -> Self {
        let state = common::state().await;
        let id = franchise(&state).await;
        let (jellyfin, shoko) = (MockServer::start().await, MockServer::start().await);
        api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": jellyfin.uri(), "apiKey": "jf-key" }))).await;
        let settings =
            ShokoSettings { base_url: shoko.uri().parse().unwrap(), auth: ShokoAuth::ApiKey("shoko-key".into()), device: "sonoko".into() };
        state.shoko.connect(Some(settings), false).unwrap();
        answer(&jellyfin, "/System/Info", json!({ "ServerName": "Media", "Version": "12.4.0" })).await;
        answer(&jellyfin, CONFIG, config).await;
        let fetchers = |name: &str| json!({ "TypeOptions": [{ "Type": "Series", "MetadataFetchers": [name] }] });
        let folders = json!([
            { "Name": "Anime", "ItemId": "aaaa", "Locations": ["/config/data/Shokofin/VFS/aaaa"], "LibraryOptions": fetchers("Shoko") },
            { "Name": "Television", "ItemId": "bbbb", "LibraryOptions": fetchers("TheMovieDb") },
        ]);
        answer(&jellyfin, "/Library/VirtualFolders", folders).await;
        for (key, value, list) in [("ParentId", "aaaa", items), ("IncludeItemTypes", "BoxSet", collections)] {
            let total = list.as_array().unwrap().len();
            Mock::given(method("GET"))
                .and(path("/Items"))
                .and(query_param(key, value))
                .and(header("Authorization", "MediaBrowser Token=\"jf-key\""))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Items": list, "TotalRecordCount": total })))
                .mount(&jellyfin)
                .await;
        }
        Self { state, id, jellyfin, shoko }
    }

    /// Shoko's series, each directly in a group, and those groups (ID, main series, parent).
    async fn groups(&self, series: &[(i64, i64)], groups: &[(i64, i64, Option<i64>)]) {
        for (id, group) in series {
            let ids = json!({ "ID": id, "ParentGroup": group, "TopLevelGroup": group, "AniDB": id - 100 });
            answer(&self.shoko, &format!("/api/v3/Series/{id}"), json!({ "Name": "", "IDs": ids })).await;
        }
        for (id, main, parent) in groups {
            let ids = json!({ "ID": id, "MainSeries": main, "ParentGroup": parent, "TopLevelGroup": parent.unwrap_or(*id) });
            answer(&self.shoko, &format!("/api/v3/Group/{id}"), json!({ "Name": "", "IDs": ids })).await;
        }
    }

    async fn episodes(&self, show: &str, episodes: &[(&str, i64)]) {
        let list: Vec<Value> = episodes
            .iter()
            .map(|(season, series)| json!({ "SeasonId": season, "LocationType": "FileSystem", "ProviderIds": { "Shoko Series": series.to_string() } }))
            .collect();
        answer(&self.jellyfin, &format!("/Shows/{show}/Episodes"), json!({ "Items": list })).await;
    }

    async fn artwork(&self) -> Value {
        let found = api(&self.state, "GET", &format!("/api/v3/series/{}/artwork", self.id), None).await;
        assert_eq!(found.status, StatusCode::OK, "{}", found.body);
        for server in [&self.jellyfin, &self.shoko] {
            for request in server.received_requests().await.unwrap() {
                assert_eq!(request.method.as_str(), "GET", "the page only reads: {}", request.url);
            }
        }
        found.body
    }
}

fn show(id: &str, name: &str, label: &str, series: i64, group: i64) -> Value {
    json!({ "Id": id, "Type": "Series", "Name": name, "ImageTags": { "Primary": format!("p-{id}"), "Logo": "l" }, "BackdropImageTags": ["b1", "b2"],
            "ProviderIds": { "Custom": format!("shoko://series/{label}"), "Shoko Series": series.to_string(), "Shoko Group": group.to_string() } })
}

fn season(id: &str, show: &str, number: i64, label: &str, series: i64) -> Value {
    json!({ "Id": id, "Type": "Season", "Name": format!("Season {number}"), "SeriesId": show, "IndexNumber": number, "ImageTags": {},
            "ProviderIds": { "Custom": format!("shoko://series/{label}"), "Shoko Series": series.to_string() } })
}

fn specials(id: &str, show: &str) -> Value {
    json!({ "Id": id, "Type": "Season", "Name": "Specials", "SeriesId": show, "IndexNumber": 0, "ProviderIds": {} })
}

fn config(structure: &str) -> Value {
    json!({ "DefaultLibraryStructure": structure, "TmdbStructureUseShokoMetadata": false,
            "Image": { "DebugMode": false, "Default": { "UsePreferred": true }, "ShokoSeason": { "Enabled": false, "UsePreferred": false } } })
}

fn entry(kind: &str, id: impl Into<Value>) -> Value {
    json!({ "kind": kind, "id": id.into() })
}

fn warnings(view: &Value) -> Vec<&str> {
    view["warnings"].as_array().unwrap().iter().map(|warning| warning["kind"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn a_group_show_with_a_film_beside_it() {
    let items = json!([
        show("a0", "Anime 1", "101", 101, 7),
        specials("a00", "a0"),
        season("a01", "a0", 1, "101", 101),
        season("a02", "a0", 2, "102", 102),
        show("e0", "Another", "900", 900, 90),
        season("e01", "e0", 1, "900", 900),
        { "Id": "f0", "Type": "Movie", "Name": "The Movie", "ImageTags": { "Primary": "film" },
          "ProviderIds": { "Shoko Episode": "31", "Shoko Series": "103" } },
    ]);
    let collections = json!([
        { "Id": "c0", "Type": "BoxSet", "Name": "Anime", "ProviderIds": { "ShokoGroup": "6" } },
        { "Id": "c1", "Type": "BoxSet", "Name": "Mine", "ProviderIds": {} },
    ]);
    let world = World::new(config("Shoko_Groups"), items, collections).await;
    // Nested: the shows' group 7 and the film's 8 are both in 6.
    world.groups(&[(101, 7), (102, 7), (103, 8)], &[(7, 101, Some(6)), (8, 103, Some(6)), (6, 101, None)]).await;
    world.episodes("a0", &[("a01", 101), ("a02", 102), ("a00", 101)]).await;
    answer(&world.shoko, "/api/v3/Episode/31/Images", json!({ "Posters": [], "Backdrops": [] })).await;

    let view = world.artwork().await;
    assert_eq!((view["structure"].as_str(), view["libraries"].clone()), (Some("Shoko groups"), json!(["Anime"])));
    assert_eq!(warnings(&view), Vec::<&str>::new(), "{view}");
    assert_eq!(view["shows"].as_array().unwrap().len(), 1, "only this franchise's: {view}");
    let show = &view["shows"][0];
    assert_eq!((show["library"].as_str(), show["preferred"].as_str()), (Some("Anime"), Some("on")));
    assert_eq!(show["entry"], entry("shokoSeries", 101));
    assert_eq!(show["images"]["primary"][0]["url"], "/MediaCover/jellyfin/a0/Primary/0?tag=p-a0");
    assert_eq!(show["images"]["backdrop"][1]["url"], "/MediaCover/jellyfin/a0/Backdrop/1?tag=b2");
    let seasons = show["seasons"].as_array().unwrap();
    let entries: Vec<&Value> = seasons.iter().map(|season| &season["entry"]).collect();
    assert_eq!(entries, [&entry("shokoSeries", 101), &entry("shokoSeries", 101), &entry("shokoSeries", 102)]);
    assert_eq!(show["sharedWith"], json!(["a00", "a01", "c0"]), "the group's collection has the show's pictures too");
    assert_eq!(seasons[2]["sharedWith"], json!([]));
    assert_eq!((seasons[2]["anime"].clone(), seasons[2]["episodes"].clone()), (json!([2]), json!(1)));
    let film = &view["movies"][0];
    assert_eq!((film["entry"].clone(), film["aid"].clone(), film["anime"].clone()), (entry("shokoSeries", 103), json!(3), json!([3])));
    assert_eq!(view["collections"].as_array().unwrap().len(), 1, "{view}");
    assert_eq!(view["collections"][0]["entry"], entry("shokoSeries", 101));
    assert!(view["anime"].as_array().unwrap().iter().all(|anime| anime["inJellyfin"] == true), "{view}");
}

#[tokio::test]
async fn a_tmdb_show_holding_anime_of_two_franchises() {
    let items = json!([
        // The show is named after another franchise's anime.
        show("a0", "TMDB show", "t6770", 900, 90),
        season("a01", "a0", 1, "t6770", 900),
        season("a02", "a0", 2, "t6771", 101),
        // Anime 2 shares this season with another anime, which gave the season its name.
        season("a03", "a0", 3, "t6772", 901),
    ]);
    let world = World::new(config("TMDB_SeriesAndMovies"), items, json!([])).await;
    world.groups(&[(101, 7), (102, 7), (103, 8)], &[(7, 101, None), (8, 103, None)]).await;
    world.episodes("a0", &[("a01", 900), ("a02", 101), ("a03", 901), ("a03", 102)]).await;
    answer(&world.shoko, "/api/v3/TMDB/Season/6770", json!({ "ID": "6770", "ShowID": 2207 })).await;
    answer(&world.shoko, "/api/v3/Series/102/TMDB/Season", json!([{ "ID": "6772", "ShowID": 2207 }])).await;

    let view = world.artwork().await;
    let show = &view["shows"][0];
    assert_eq!(show["entry"], entry("tmdbShow", 2207), "the show, not the season its label names");
    assert_eq!(show["sharedWith"], json!([]));
    let seasons = show["seasons"].as_array().unwrap();
    let rows: Vec<(Value, Value, Value)> =
        seasons.iter().map(|season| (season["entry"].clone(), season["anime"].clone(), season["otherFranchise"].clone())).collect();
    assert_eq!(
        rows,
        [
            (entry("tmdbSeason", "6770"), json!([]), json!(true)),
            (entry("tmdbSeason", "6771"), json!([1]), json!(false)),
            (entry("tmdbSeason", "6772"), json!([2]), json!(false)),
        ]
    );
    let missing: Vec<&Value> = view["anime"].as_array().unwrap().iter().filter(|anime| anime["inJellyfin"] == false).collect();
    assert_eq!(missing.len(), 1, "the film isn't in Jellyfin: {view}");
    assert_eq!(missing[0]["aid"], 3);
}

#[tokio::test]
async fn merged_anime_and_settings_that_ignore_the_choice() {
    let items = json!([show("a0", "Anime 1", "101", 101, 7), season("a01", "a0", 1, "101", 101)]);
    let mut settings = config("AniDB_Anime");
    settings["Image"]["ShokoSeason"] = json!({ "Enabled": true, "UsePreferred": false });
    let world = World::new(settings, items, json!([])).await;
    world.groups(&[(101, 7), (102, 7), (103, 8)], &[(7, 101, None), (8, 103, None)]).await;
    world.episodes("a0", &[("a01", 101), ("a01", 102)]).await;

    let view = world.artwork().await;
    let season = &view["shows"][0]["seasons"][0];
    assert_eq!((season["aid"].clone(), season["anime"].clone()), (json!(1), json!([1, 2])), "anime 2 is merged into anime 1's season");
    assert_eq!(season["preferred"], "unsure", "off for Shoko Group's seasons, on for AniDB Anime's");
    assert_eq!(view["shows"][0]["preferred"], "on");
    assert_eq!(view["warnings"], json!([{ "kind": "preferredOff", "detail": ["ShokoSeason"] }]));
}

#[tokio::test]
async fn pictures_come_through_sonoko() {
    let world = World::new(config("AniDB_Anime"), json!([]), json!([])).await;
    Mock::given(method("GET"))
        .and(path("/Items/a0/Images/Backdrop"))
        .and(query_param("imageIndex", "1"))
        .and(query_param("maxWidth", "1000"))
        .and(header("Authorization", "MediaBrowser Token=\"jf-key\""))
        .respond_with(ResponseTemplate::new(200).set_body_raw(b"picture".to_vec(), "image/webp"))
        .mount(&world.jellyfin)
        .await;
    let get = |uri: String| {
        let app = sonoko_api::router(world.state.clone());
        async move { app.oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap()).await.unwrap() }
    };
    let picture = get(format!("/MediaCover/jellyfin/a0/Backdrop/1?tag=x&apikey={KEY}")).await;
    assert_eq!((picture.status(), picture.headers()["content-type"].to_str().unwrap()), (StatusCode::OK, "image/webp"));
    assert_eq!(get("/MediaCover/jellyfin/a0/Backdrop/1".into()).await.status(), StatusCode::UNAUTHORIZED);
    for bad in ["a0/Backdrop/2", "a0/Users/0", "..%2FUsers/Primary/0"] {
        assert_eq!(get(format!("/MediaCover/jellyfin/{bad}?apikey={KEY}")).await.status(), StatusCode::NOT_FOUND, "{bad}");
    }
}

#[tokio::test]
async fn it_says_what_is_missing() {
    let state = common::state().await;
    let id = franchise(&state).await;
    let answer = api(&state, "GET", &format!("/api/v3/series/{id}/artwork"), None).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "Jellyfin isn't set up");
    assert_eq!(api(&state, "GET", "/api/v3/series/999/artwork", None).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_film_shown_as_a_show_shares_nothing_with_its_episode() {
    let items = json!([show("a0", "Film", "T55", 103, 7), season("a01", "a0", 1, "T55", 103)]);
    let world = World::new(config("TMDB_SeriesAndMovies"), items, json!([])).await;
    world.groups(&[(101, 7), (102, 7), (103, 7)], &[(7, 101, None)]).await;
    answer(&world.shoko, "/api/v3/TMDB/Movie/55", json!({ "ID": 55, "CollectionID": null, "Title": "Film" })).await;
    let episode = json!({ "Id": "e1", "SeriesId": "a0", "SeasonId": "a01", "LocationType": "FileSystem",
                          "ProviderIds": { "Shoko Series": "103", "Shoko Episode": "T55" } });
    answer(&world.jellyfin, "/Shows/a0/Episodes", json!({ "Items": [episode] })).await;
    let page = world.artwork().await;
    let (show, season) = (&page["shows"][0], &page["shows"][0]["seasons"][0]);
    assert_eq!(show["entry"], season["stills"][0]["entry"], "one film behind both");
    assert_eq!((show["sharedWith"].clone(), season["stills"][0]["sharedWith"].clone()), (json!(["a01"]), json!([])));
}

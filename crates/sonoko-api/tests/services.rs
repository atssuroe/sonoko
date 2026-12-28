//! System > Status > Services: a row for every service, healthy or not, with Jellyfin and Shokofin checked through
//! Jellyfin's API.

mod common;

use common::api;
use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_store::{AnimeRow, DownloadClientRow, EpisodeRow, TitleRow};
use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockGuard, MockServer, ResponseTemplate};

const SHOKOFIN: &str = "5216ccbf-d24a-4eb3-8a7e-7da4230b7052";

fn row<'a>(services: &'a Value, service: &str) -> &'a Value {
    services["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["service"] == service)
        .unwrap_or_else(|| panic!("no {service} row: {services}"))
}

fn texts(row: &Value, key: &str) -> Vec<String> {
    row[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().map(str::to_string).unwrap_or_else(|| item["message"].as_str().unwrap().to_string()))
        .collect()
}

async fn check(state: &AppState) -> Value {
    let answer = api(state, "POST", "/api/v3/system/services/check", None).await;
    assert_eq!(answer.status.as_u16(), 200, "{}", answer.body);
    answer.body
}

/// A Jellyfin with Shokofin installed, answering only to the right key (anything else gets no answer it understands),
/// partway through a library scan.
async fn jellyfin() -> MockServer {
    let server = MockServer::start().await;
    let answers = [
        ("/System/Info", json!({ "ServerName": "Media", "Version": "10.11.11" })),
        ("/ScheduledTasks", json!([{ "Key": "RefreshLibrary", "State": "Running", "CurrentProgressPercentage": 43.2 }])),
        // Jellyfin writes plugin IDs without dashes.
        ("/Plugins", json!([{ "Name": "Shoko", "Version": "6.1.1.0", "Id": SHOKOFIN.replace('-', ""), "Status": "Active" }])),
        (
            &*Box::leak(format!("/Plugins/{SHOKOFIN}/Configuration").into_boxed_str()),
            json!({ "SignalR_AutoConnectEnabled": false, "SignalR_FileEvents": true, "DefaultLibraryStructure": "AniDB_Anime" }),
        ),
        ("/Shokofin/Host/Version", json!({ "Version": "6.0.1" })),
    ];
    for (route, body) in answers {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("Authorization", "MediaBrowser Token=\"jf-key\""))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    server
}

async fn link(server: &MockServer, connected: bool) -> MockGuard {
    let body = json!({ "IsUsable": true, "IsActive": connected, "State": if connected { "Connected" } else { "Disconnected" } });
    Mock::given(method("GET"))
        .and(path("/Shokofin/SignalR/Status"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount_as_scoped(server)
        .await
}

#[tokio::test]
async fn every_service_has_a_row_even_when_nothing_is_set_up() {
    let state = common::state().await;
    let services = api(&state, "GET", "/api/v3/system/services", None).await.body;
    assert!(services["checkedAt"].is_string(), "{services}");
    for service in ["shoko", "jellyfin", "shokofin", "prowlarr", "sabnzbd", "qbittorrent"] {
        assert_eq!(row(&services, service)["state"], "notConfigured", "{service}: {services}");
    }
    assert!(row(&services, "jellyfin")["message"].as_str().unwrap().contains("Settings > Connect"));
}

#[tokio::test]
async fn jellyfin_and_shokofin_are_checked_through_jellyfin() {
    let state = common::state().await;
    let server = jellyfin().await;
    let saved = api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": server.uri(), "apiKey": "jf-key" }))).await;
    assert_eq!((saved.status.as_u16(), saved.body["apiKey"].as_str()), (200, Some("********")), "the key reads back masked");

    let down = link(&server, false).await;
    let tested = api(&state, "POST", "/api/v3/jellyfin/test", Some(json!({ "url": server.uri(), "apiKey": "********" }))).await;
    assert_eq!(tested.status.as_u16(), 200, "{}", tested.body);
    assert_eq!((tested.body["version"].as_str(), tested.body["shokofinVersion"].as_str()), (Some("10.11.11"), Some("6.1.1.0")));
    assert_eq!(tested.body["shokofinConnected"], false);

    let services = check(&state).await;
    let jellyfin = row(&services, "jellyfin");
    assert_eq!((jellyfin["state"].as_str(), jellyfin["version"].as_str()), (Some("warning"), Some("10.11.11")), "{jellyfin}");
    assert!(jellyfin["message"].as_str().unwrap().contains("library scan is running (43%)"), "{jellyfin}");
    let shokofin = row(&services, "shokofin");
    assert_eq!((shokofin["state"].as_str(), shokofin["version"].as_str()), (Some("error"), Some("6.1.1.0")), "{shokofin}");
    assert!(shokofin["message"].as_str().unwrap().contains("live link to Shoko is disconnected"), "{shokofin}");
    assert!(texts(shokofin, "issues").iter().any(|issue| issue.contains("Auto Connect on Start is off")), "{shokofin}");
    let details = texts(shokofin, "details");
    assert!(
        details.contains(&"Reaches Shoko 6.0.1".to_string()) && details.contains(&"Library structure: AniDB anime".to_string()),
        "{details:?}"
    );
    // Shokofin's problems are on Health too.
    let health = api(&state, "GET", "/api/v3/health", None).await.body;
    assert!(health.as_array().unwrap().iter().any(|check| check["source"] == "ShokofinCheck" && check["type"] == "error"), "{health}");

    // Once Shokofin's link is up, only the settings warning is left.
    drop(down);
    let _up = link(&server, true).await;
    let services = check(&state).await;
    let shokofin = row(&services, "shokofin");
    assert_eq!(shokofin["state"], "warning", "{shokofin}");
    assert!(texts(shokofin, "details").iter().any(|detail| detail.starts_with("Live link to Shoko: connected")));
}

#[tokio::test]
async fn a_refused_key_is_reported_on_both_rows() {
    let state = common::state().await;
    let server = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": server.uri(), "apiKey": "wrong" }))).await;
    let services = check(&state).await;
    assert_eq!(row(&services, "jellyfin")["state"], "error");
    assert!(row(&services, "jellyfin")["message"].as_str().unwrap().contains("refused the API key"), "{services}");
    assert_eq!(row(&services, "shokofin")["state"], "error");
    let tested = api(&state, "POST", "/api/v3/jellyfin/test", Some(json!({ "url": server.uri(), "apiKey": "wrong" }))).await;
    assert_eq!(tested.status.as_u16(), 400);
}

#[tokio::test]
async fn download_clients_and_prowlarr_show_their_versions() {
    let state = common::state().await;
    let sab = MockServer::start().await;
    for (mode, body) in [("version", json!({ "version": "4.4.1" })), ("get_cats", json!({ "categories": ["sonoko"] }))] {
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("mode", mode))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&sab)
            .await;
    }
    let address: url::Url = sab.uri().parse().unwrap();
    let settings = json!({ "host": address.host_str().unwrap(), "port": address.port().unwrap(), "useSsl": false, "urlBase": "", "tvCategory": "sonoko" });
    let client = DownloadClientRow {
        id: 0,
        name: "My SABnzbd".into(),
        implementation: "Sabnzbd".into(),
        enable: true,
        priority: 1,
        remove_completed_downloads: true,
        remove_failed_downloads: true,
        settings_json: settings.to_string(),
        secrets_enc: Some(state.secrets.seal(&json!({ "apiKey": "sab-key" }).to_string())),
        tags_json: "[]".into(),
    };
    state.store.save_download_client(&client).await.unwrap();
    let prowlarr = MockServer::start().await;
    for (route, body) in [
        ("/api/v1/system/status", json!({ "appName": "Prowlarr", "version": "1.30.2" })),
        ("/api/v1/indexer", json!([])),
        ("/api/v1/indexerstatus", json!([])),
    ] {
        Mock::given(method("GET")).and(path(route)).respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(&prowlarr).await;
    }
    api(&state, "PUT", "/api/v3/config/prowlarr", Some(json!({ "url": prowlarr.uri(), "apiKey": "pk" }))).await;

    let services = check(&state).await;
    let sab = row(&services, "sabnzbd");
    assert_eq!(
        (sab["name"].as_str(), sab["state"].as_str(), sab["version"].as_str()),
        (Some("My SABnzbd"), Some("ok"), Some("4.4.1")),
        "{sab}"
    );
    assert_eq!(row(&services, "qbittorrent")["state"], "notConfigured", "no qBittorrent client is set up");
    let prowlarr = row(&services, "prowlarr");
    assert_eq!((prowlarr["state"].as_str(), prowlarr["version"].as_str()), (Some("ok"), Some("1.30.2")), "{prowlarr}");
}

/// A franchise of anime 1 and 2 (sequel and prequel), both in Shoko as series 101 and 102.
async fn franchise(state: &AppState) -> i64 {
    let mut tx = state.store.begin().await.unwrap();
    for aid in [1, 2] {
        let row = AnimeRow {
            aid,
            kind: "tv_series".into(),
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
        let episode = EpisodeRow {
            eid: aid * 10,
            aid,
            ep_type: 1,
            ep_number: 1,
            title_en: None,
            title_romaji: None,
            air_date: Some("2020-01-01".into()),
        };
        sonoko_store::upsert_episode(&mut tx, &episode).await.unwrap();
    }
    for (aid, related_aid, kind) in [(1, 2, "sequel"), (2, 1, "prequel")] {
        sonoko_store::upsert_relation(&mut tx, &sonoko_store::RelationRow { aid, related_aid, kind: kind.into() }).await.unwrap();
    }
    tx.commit().await.unwrap();
    let added = api(state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await;
    added.body["id"].as_i64().unwrap()
}

#[tokio::test]
async fn a_franchise_shows_what_jellyfin_sends_for_its_shows() {
    let state = common::state().await;
    let id = franchise(&state).await;
    let missing = api(&state, "GET", &format!("/api/v3/series/{id}/jellyfin"), None).await;
    assert_eq!(missing.status.as_u16(), 400, "Jellyfin isn't set up yet");

    let server = jellyfin().await;
    api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": server.uri(), "apiKey": "jf-key" }))).await;
    let auth = || header("Authorization", "MediaBrowser Token=\"jf-key\"");
    let shows = json!({ "Items": [
        { "Id": "aa11", "Name": "Anime 1", "ProviderIds": { "Shoko Series": "101", "Shoko Group": "7" } },
        { "Id": "bb22", "Name": "Something else", "ProviderIds": { "Shoko Series": "999" } },
    ] });
    let users = json!([
        { "Id": "0f0f", "Policy": { "IsAdministrator": false } },
        { "Id": "a1a1", "Policy": { "IsAdministrator": true } },
    ]);
    // Seasons' own counts come only with a user: the administrator is asked for.
    let seasons = json!({ "Items": [
        { "Id": "e0", "Name": "Specials", "IndexNumber": 0, "ChildCount": 14 },
        { "Id": "e1", "Name": "Anime 1", "IndexNumber": 1, "ChildCount": 3 },
        { "Id": "e2", "Name": "Anime 2", "IndexNumber": 2, "ChildCount": 3 },
        { "Id": "e3", "Name": "The Movie", "IndexNumber": 3, "ChildCount": 1 },
    ] });
    // Episodes there are, with a still of their own unless said otherwise; the show's poster has the tag "show".
    let present = |season: &str, number: Option<i64>| {
        json!({ "SeasonId": season, "ParentIndexNumber": number, "LocationType": "FileSystem",
                "ImageTags": { "Primary": format!("still-{season}") }, "PrimaryImageAspectRatio": 1.78, "SeriesPrimaryImageTag": "show" })
    };
    let pictured = |tag: Option<&str>, ratio: f64| {
        let mut episode = present("e2", Some(2));
        episode["ImageTags"] = tag.map_or(json!({}), |tag| json!({ "Primary": tag }));
        episode["PrimaryImageAspectRatio"] = json!(ratio);
        episode
    };
    let virtual_special = || json!({ "SeasonId": "e0", "ParentIndexNumber": 0, "LocationType": "Virtual" });
    // The show's whole list: 2 specials there and 12 missing, anime 1's episodes (one with no season number), and none
    // of anime 2's, whose episodes carry a stale show key.
    let mut whole =
        vec![present("e1", Some(1)), present("e1", Some(1)), present("e1", None), present("e0", Some(0)), present("e0", Some(0))];
    whole.extend((0..12).map(|_| virtual_special()));
    whole.push(present("e3", Some(3)));
    let mut specials = vec![present("e0", Some(0)), present("e0", Some(0))];
    specials.extend((0..12).map(|_| virtual_special()));
    let season_lists = [
        ("e0", specials),
        ("e1", vec![present("e1", Some(1)), present("e1", Some(1)), present("e1", None)]),
        // Anime 2's three: the show's poster itself, another poster-shaped picture, and none.
        ("e2", vec![pictured(Some("show"), 0.68), pictured(Some("other-poster"), 0.7), pictured(None, 1.78)]),
        // A movie: its one episode rightly has the movie's poster.
        (
            "e3",
            vec![{
                let mut movie = present("e3", Some(3));
                movie["ImageTags"] = json!({ "Primary": "movie-poster" });
                movie["PrimaryImageAspectRatio"] = json!(0.68);
                movie
            }],
        ),
    ];
    for (route, body) in [("/Items", shows), ("/Users", users)] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(auth())
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/Shows/aa11/Seasons"))
        .and(query_param("userId", "a1a1"))
        .and(auth())
        .respond_with(ResponseTemplate::new(200).set_body_json(seasons))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Shows/aa11/Episodes"))
        .and(query_param_is_missing("seasonId"))
        .and(auth())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Items": whole })))
        .mount(&server)
        .await;
    for (season, list) in season_lists {
        Mock::given(method("GET"))
            .and(path("/Shows/aa11/Episodes"))
            .and(query_param("seasonId", season))
            .and(auth())
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Items": list })))
            .mount(&server)
            .await;
    }

    let view = api(&state, "GET", &format!("/api/v3/series/{id}/jellyfin"), None).await;
    assert_eq!(view.status.as_u16(), 200, "{}", view.body);
    assert_eq!(view.body["entries"].as_array().unwrap().len(), 2);
    let shows = view.body["shows"].as_array().unwrap();
    assert_eq!(shows.len(), 1, "only the show of the franchise's series: {}", view.body);
    let show = &shows[0];
    assert_eq!((show["name"].as_str(), show["episodes"].as_i64(), show["missing"].as_i64()), (Some("Anime 1"), Some(18), Some(12)));
    assert!(show["url"].as_str().unwrap().ends_with("web/#/details?id=aa11"));
    let specials = &show["seasons"][0];
    assert_eq!(
        (specials["childCount"].as_i64(), specials["episodes"].as_i64(), specials["missing"].as_i64(), specials["seasonEpisodes"].as_i64()),
        (Some(14), Some(14), Some(12), Some(14))
    );
    // Anime 2's season lists 3 episodes the show's whole list leaves out.
    let second = &show["seasons"][2];
    assert_eq!(
        (second["episodes"].as_i64(), second["seasonEpisodes"].as_i64(), second["seasonMissing"].as_i64()),
        (Some(0), Some(3), Some(0))
    );
    assert_eq!(show["notInShowList"], 3, "{show}");
    let images = &second["images"];
    assert_eq!(
        (
            images["episodes"].as_i64(),
            images["showPoster"].as_i64(),
            images["posterShaped"].as_i64(),
            images["none"].as_i64(),
            images["stills"].as_i64()
        ),
        (Some(3), Some(1), Some(1), Some(1), Some(0)),
        "{second}"
    );
    assert_eq!(show["seasons"][1]["images"]["stills"], 3, "anime 1's episodes have stills of their own");
    assert_eq!(show["seasons"][3]["images"]["poster"], 0, "a movie's own poster isn't counted: {show}");
    assert_eq!((show["posterImages"].as_i64(), show["noImages"].as_i64()), (Some(2), Some(1)), "{show}");
    let numbers: Vec<(Option<i64>, i64)> = show["episodesBySeasonNumber"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["number"].as_i64(), row["episodes"].as_i64().unwrap()))
        .collect();
    assert_eq!(numbers, [(None, 1), (Some(0), 14), (Some(1), 2), (Some(3), 1)], "an episode without a season number is counted apart");
}

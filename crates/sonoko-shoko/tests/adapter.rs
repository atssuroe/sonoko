use std::path::PathBuf;

use serde_json::Value;
use sonoko_shoko::models::*;
use sonoko_shoko::signalr::HubConnection;
use sonoko_shoko::{ShokoAuth, ShokoClient, ShokoError, ShokoEvent, ShokoSettings};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shoko-v6.0.1").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn json(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).unwrap()
}

fn client(server: &MockServer, auth: ShokoAuth) -> ShokoClient {
    ShokoClient::new(ShokoSettings { base_url: server.uri().parse().unwrap(), auth, device: "sonoko".into() }).unwrap()
}

fn signalr_event(name: &str) -> ShokoEvent {
    let message = json(name);
    let arguments = message["arguments"].as_array().unwrap().clone();
    ShokoEvent::parse(message["target"].as_str().unwrap(), &arguments)
}

#[tokio::test]
async fn reads_the_tmdb_links_and_images_artwork_needs() {
    let server = MockServer::start().await;
    for (route, name) in [
        ("/api/v3/TMDB/Season/44001", "tmdb-season-44001.json"),
        ("/api/v3/Series/11/TMDB/Season", "series-11-tmdb-season.json"),
        ("/api/v3/TMDB/Movie/5500", "tmdb-movie-5500.json"),
        ("/api/v3/Series/13/TMDB/Movie", "series-13-tmdb-movie.json"),
        ("/api/v3/Episode/101/Images", "episode-101-images.json"),
    ] {
        let answer = ResponseTemplate::new(200).set_body_json(json(name));
        Mock::given(method("GET")).and(path(route)).and(header("apikey", "key")).respond_with(answer).mount(&server).await;
    }
    let shoko = client(&server, ShokoAuth::ApiKey("key".into()));
    let first = TmdbSeason { id: "44001".into(), show_id: 4400, number: 1, title: "Season 1".into() };
    assert_eq!(shoko.tmdb_season("44001").await.unwrap(), Some(first.clone()));
    assert_eq!(shoko.tmdb_season("../Show/1").await.unwrap(), None, "not an ID: not asked");
    let seasons = shoko.series_tmdb_seasons(11).await.unwrap();
    assert_eq!(seasons.iter().map(|season| (season.id.as_str(), season.show_id)).collect::<Vec<_>>(), [("44001", 4400), ("44002", 4400)]);
    assert_eq!(shoko.tmdb_movie(5500).await.unwrap(), Some(TmdbMovie { id: 5500, collection_id: None }));
    assert_eq!(shoko.series_tmdb_movies(13).await.unwrap(), [TmdbMovie { id: 5500, collection_id: Some(5600) }]);
    let images = shoko.episode_images(101).await.unwrap().unwrap();
    assert!(images.posters.is_empty() && images.backdrops[0].preferred);
    assert!(shoko.series_tmdb_seasons(99).await.unwrap().is_empty(), "a series Shoko doesn't have");
    assert!(shoko.episode_images(99).await.unwrap().is_none());
}

#[tokio::test]
async fn reads_and_changes_an_entitys_image_links() {
    use wiremock::matchers::body_json;
    let server = MockServer::start().await;
    let links = "/api/v3/Image/Management/CrossReference";
    let entity = ImageEntity { source: "Shoko", kind: "Series", id: "11".into() };
    let uid = "8d2c51a8-0b7e-4e7f-a8a5-000000000202";
    let created = || ResponseTemplate::new(201).set_body_json(serde_json::json!({}));
    Mock::given(method("GET"))
        .and(path(format!("{links}/Entity/Shoko/Series/11")))
        .and(query_param("imageType", "Primary"))
        .and(query_param("linkedEntityImages", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json("image-links-series-11.json")))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("{links}/Entity/Shoko/Series/11")))
        .and(body_json(serde_json::json!({ "ImageID": uid, "ImageType": "Primary", "IsPreferred": true, "IsDesired": true })))
        .respond_with(created())
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path(format!("{links}/32")))
        .and(body_json(serde_json::json!({ "IsEnabled": true, "IsDesired": false })))
        .respond_with(created())
        .expect(1)
        .mount(&server)
        .await;
    for (verb, route) in [("PUT", "/32/Preferred"), ("DELETE", "/32/Preferred"), ("DELETE", "/32")] {
        let answer = ResponseTemplate::new(204);
        Mock::given(method(verb)).and(path(format!("{links}{route}"))).respond_with(answer).expect(1).mount(&server).await;
    }
    let upload = ResponseTemplate::new(201).set_body_json(json("image-upload.json"));
    Mock::given(method("POST")).and(path("/api/v3/Image/Management/Upload")).respond_with(upload).mount(&server).await;
    let episode = ResponseTemplate::new(200).set_body_json(json("episode-101.json"));
    Mock::given(method("GET")).and(path("/api/v3/Episode/101")).respond_with(episode).mount(&server).await;
    let images = ResponseTemplate::new(200).set_body_json(json("episode-101-images.json"));
    Mock::given(method("GET")).and(path("/api/v3/TMDB/Show/4400/Images")).respond_with(images).mount(&server).await;

    let shoko = client(&server, ShokoAuth::ApiKey("key".into()));
    let found = shoko.image_links(&entity, "Primary").await.unwrap();
    assert_eq!(found.iter().map(|link| (link.id, link.is_preferred)).collect::<Vec<_>>(), [(31, true), (32, false)]);
    shoko.link_preferred_image(&entity, "Primary", uid).await.unwrap();
    shoko.set_link_preferred(32, true).await.unwrap();
    shoko.set_link_preferred(32, false).await.unwrap();
    shoko.set_link_flags(32, true, false).await.unwrap();
    shoko.remove_link(32).await.unwrap();
    assert_eq!(shoko.upload_image(b"abc".to_vec(), "image/jpeg").await.unwrap().uid, uid);
    assert_eq!(shoko.episode_anidb_id(101).await.unwrap(), Some(990001001));
    // A TMDB show is a "Series" among images' entities, and a "Show" in TMDB's own routes.
    let show = ImageEntity { source: "TMDB", kind: "Series", id: "4400".into() };
    assert_eq!(shoko.entity_images(&show).await.unwrap().unwrap().backdrops[0].width, Some(1280));
}

#[test]
fn decodes_every_rest_fixture() {
    let version: ComponentVersionSet = serde_json::from_str(&fixture("init-version.json")).unwrap();
    assert_eq!(version.server.version, "6.0.1.0");

    let suspensions: Vec<SuspensionProviderStatus> = serde_json::from_str(&fixture("suspension.json")).unwrap();
    let anidb: Vec<_> =
        suspensions.iter().filter(|status| status.is_anidb()).map(|status| (status.name.as_str(), status.is_suspended)).collect();
    assert_eq!(anidb, vec![("AniDB HTTP", false), ("AniDB UDP", true)]);

    let page: ListResult<AnidbAnime> = serde_json::from_str(&fixture("series-anidb-page-1.json")).unwrap();
    assert_eq!(page.total, 3);
    let first = &page.list[0];
    assert_eq!((first.id, first.shoko_id, first.kind.as_str(), first.episode_count), (9001, Some(11), "TV", Some(3)));
    assert_eq!(first.titles.as_ref().unwrap().len(), 3);
    assert_eq!(first.poster.as_ref().unwrap().route(), "/api/v3/Image/8d2c51a8-0b7e-4e7f-a8a5-000000009001");
    let page2: ListResult<AnidbAnime> = serde_json::from_str(&fixture("series-anidb-page-2.json")).unwrap();
    assert_eq!((page2.list[0].shoko_id, page2.list[0].air_date.as_deref()), (None, Some("2027")));

    let relations: ListResult<SeriesRelation> = serde_json::from_str(&fixture("series-anidb-relations-page-1.json")).unwrap();
    assert_eq!(relations.list.len(), 6);
    assert_eq!(
        (relations.list[0].ids.anidb, relations.list[0].related_ids.anidb, relations.list[0].kind.as_str()),
        (Some(9001), Some(9002), "Sequel")
    );

    let episodes: ListResult<AnidbEpisode> = serde_json::from_str(&fixture("episode-anidb-page-1.json")).unwrap();
    assert_eq!(episodes.list[3].kind, "Special");

    let files: ListResult<File> = serde_json::from_str(&fixture("file-page-1.json")).unwrap();
    let file = &files.list[0];
    assert_eq!(file.hash("crc32"), Some("1A2B3C4D"));
    assert_eq!(file.release.as_ref().unwrap().group.as_ref().unwrap().name.as_deref(), Some("Kobo Subs"));
    assert_eq!(file.series_ids.as_ref().unwrap()[0].episode_ids[0].percentage.size, 100);
    assert_eq!(files.list[1].locations.len(), 2);

    let folders: Vec<ManagedFolder> = serde_json::from_str(&fixture("managedfolder.json")).unwrap();
    assert!(folders[0].is_drop_destination() && !folders[0].is_drop_source());
    assert!(folders[1].is_drop_source());

    let plugin: PluginStatus = serde_json::from_str(&fixture("plugin-status.json")).unwrap();
    assert_eq!((plugin.version.as_deref(), plugin.api_version), (Some("0.1.0"), 1));
}

#[test]
fn parses_hub_messages() {
    assert_eq!(
        signalr_event("signalr-series-added-9004.json"),
        ShokoEvent::AnimeChanged { aid: 9004, reason: "Added".into(), removed: false }
    );
    assert!(matches!(signalr_event("signalr-series-tmdb.json"), ShokoEvent::Ignored(_)));
    assert_eq!(
        signalr_event("signalr-file-relocated-502.json"),
        ShokoEvent::FileChanged { file_id: 502, subject: "file:relocated".into() }
    );
    assert_eq!(signalr_event("signalr-file-deleted-503.json"), ShokoEvent::FileLocationDeleted { file_id: 503, location_id: 704 });
    assert_eq!(signalr_event("signalr-release-saved-501.json"), ShokoEvent::FileChanged { file_id: 501, subject: "release:saved".into() });
    assert!(
        matches!(signalr_event("signalr-suspension-changed.json"), ShokoEvent::SuspensionChanged(status) if status.is_suspended && status.is_anidb())
    );
    assert_eq!(
        signalr_event("signalr-feed-joined.json"),
        ShokoEvent::FeedsJoined(vec!["metadata".into(), "file".into(), "release".into(), "managedfolder".into(), "suspension".into()])
    );
    let removed =
        ShokoEvent::parse("metadata:series.removed", &[serde_json::json!({"Source":"AniDB","Reason":"Removed","SeriesID":"9003"})]);
    assert_eq!(removed, ShokoEvent::AnimeChanged { aid: 9003, reason: "Removed".into(), removed: true });
    let episode = ShokoEvent::parse(
        "metadata:episode.updated",
        &[serde_json::json!({"Source":"AniDB","Reason":"Updated","SeriesID":"9001","EpisodeID":"90011"})],
    );
    assert_eq!(episode, ShokoEvent::EpisodeChanged { aid: 9001, eid: 90011, reason: "Updated".into(), removed: false });
    assert!(matches!(ShokoEvent::parse("queue:stateChanged", &[]), ShokoEvent::Ignored(name) if name == "queue:stateChanged"));
}

#[tokio::test]
async fn signs_in_once_and_sends_the_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v3/Auth/SignIn"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("auth-signin.json")))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Init/Version"))
        .and(header("apikey", "0e5f2b1c-signed-in-token"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("init-version.json")))
        .expect(2)
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::Password { username: "admin".into(), password: "pw".into() });
    assert_eq!(client.version().await.unwrap().server.tag.as_deref(), Some("v6.0.1"));
    client.version().await.unwrap();
}

#[tokio::test]
async fn signs_in_again_when_the_token_is_refused() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v3/Auth/SignIn"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("auth-signin.json")))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Suspension"))
        .respond_with(ResponseTemplate::new(401))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Suspension"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("suspension.json")))
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::Password { username: "admin".into(), password: "pw".into() });
    assert_eq!(client.suspensions().await.unwrap().len(), 3);
}

#[tokio::test]
async fn a_refused_api_key_is_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/api/v3/ManagedFolder")).respond_with(ResponseTemplate::new(401)).expect(1).mount(&server).await;
    let client = client(&server, ShokoAuth::ApiKey("wrong".into()));
    assert!(matches!(client.managed_folders().await, Err(ShokoError::Unauthorized { status: 401 })));
}

#[tokio::test]
async fn sends_paging_and_include_parameters() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB"))
        .and(query_param("page", "2"))
        .and(query_param("pageSize", "250"))
        .and(query_param("inCollection", "True"))
        .and(query_param("includeRestricted", "True"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("series-anidb-page-2.json")))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/File"))
        .and(query_param("include", "XRefs,AbsolutePaths,ReleaseInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("file-page-1.json")))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB/9004/Episode"))
        .and(query_param("pageSize", "0"))
        .and(query_param("includeMissing", "True"))
        .and(query_param("includeUnaired", "True"))
        .and(query_param("includeHidden", "True"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("series-anidb-9004-episode.json")))
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::ApiKey("key".into()));
    assert_eq!(client.anidb_anime_page(2, 250).await.unwrap().list[0].id, 9003);
    assert_eq!(client.files_page(1, 1000).await.unwrap().list.len(), 3);
    assert_eq!(client.anime_episodes(9004).await.unwrap().unwrap()[0].id, 90041);
}

#[tokio::test]
async fn not_found_and_errors() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/api/plugin/sonoko/v1/status")).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    Mock::given(method("GET")).and(path("/api/v3/File/77")).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Init/Version"))
        .respond_with(ResponseTemplate::new(503).set_body_string("starting"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/ManagedFolder"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{\"not\":\"a list\"}"))
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::ApiKey("key".into()));
    assert!(client.plugin_status().await.unwrap().is_none());
    assert!(client.file(77).await.unwrap().is_none());
    let error = client.version().await.unwrap_err();
    assert!(error.is_transient(), "{error}");
    assert!(matches!(client.managed_folders().await, Err(ShokoError::Decode { .. })));
}

#[tokio::test]
async fn builds_the_hub_url_under_a_path_prefix() {
    let client = ShokoClient::new(ShokoSettings {
        base_url: "https://media.example/shoko".parse().unwrap(),
        auth: ShokoAuth::ApiKey("k e y".into()),
        device: "sonoko".into(),
    })
    .unwrap();
    let url = client.aggregate_hub_url(&["file", "metadata"]).await.unwrap();
    assert_eq!(url.as_str(), "wss://media.example/shoko/signalr/aggregate?feeds=file%2Cmetadata&apikey=k+e+y");
}

/// A WebSocket server that speaks just enough SignalR: answers the handshake, then sends the given records.
async fn fake_hub(records: Vec<String>) -> (url::Url, tokio::task::JoinHandle<Vec<String>>) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let mut received = Vec::new();
        let Some(Ok(Message::Text(handshake))) = ws.next().await else { panic!("no handshake") };
        received.push(handshake.to_string());
        // The handshake answer and the first message arrive in one frame, as ASP.NET Core may send them.
        let mut first = "{}\u{1e}".to_string();
        let mut records = records.into_iter();
        if let Some(record) = records.next() {
            first.push_str(&record);
            first.push('\u{1e}');
        }
        ws.send(Message::text(first)).await.unwrap();
        for record in records {
            ws.send(Message::text(format!("{record}\u{1e}"))).await.unwrap();
        }
        ws.send(Message::text("{\"type\":7,\"allowReconnect\":true}\u{1e}")).await.unwrap();
        received
    });
    (format!("ws://{address}/signalr/aggregate?feeds=file").parse().unwrap(), task)
}

fn invocation(name: &str) -> String {
    let mut message = json(name);
    message["type"] = 1.into();
    message.to_string()
}

#[tokio::test]
async fn reads_events_from_the_hub_until_it_closes() {
    let records = vec![invocation("signalr-feed-joined.json"), "{\"type\":6}".to_string(), invocation("signalr-file-deleted-503.json")];
    let (url, server) = fake_hub(records).await;
    let mut hub = HubConnection::connect(&url).await.unwrap();
    assert!(matches!(hub.next().await.unwrap(), Some(ShokoEvent::FeedsJoined(feeds)) if feeds.len() == 5));
    assert_eq!(hub.next().await.unwrap(), Some(ShokoEvent::FileLocationDeleted { file_id: 503, location_id: 704 }));
    assert_eq!(hub.next().await.unwrap(), None);
    let received = server.await.unwrap();
    assert_eq!(received[0], "{\"protocol\":\"json\",\"version\":1}\u{1e}");
}

#[tokio::test]
async fn a_refused_handshake_is_an_error() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let _ = ws.next().await;
        ws.send(Message::text("{\"error\":\"Requested protocol 'json' is not available.\"}\u{1e}")).await.unwrap();
    });
    let url: url::Url = format!("ws://{address}/signalr/aggregate").parse().unwrap();
    let error = HubConnection::connect(&url).await.err().unwrap();
    assert!(error.to_string().contains("refused the handshake"), "{error}");
}

#[tokio::test]
async fn searches_anidb_and_asks_shoko_to_fetch() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Series/AniDB/Search"))
        .and(query_param("query", "hoshizora"))
        .and(query_param("pageSize", "25"))
        .and(header("apikey", "key"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("series-anidb-search.json")))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/plugin/sonoko/v1/fetch"))
        .and(query_param("aid", "9005"))
        .respond_with(ResponseTemplate::new(202).set_body_string(fixture("plugin-fetch.json")))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v3/Series/AniDB/9005/Refresh"))
        .and(query_param("downloadRelations", "False"))
        .and(query_param("createSeriesEntry", "False"))
        .respond_with(ResponseTemplate::new(200).set_body_string("false"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v3/Series/AniDB/9006/Refresh"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::ApiKey("key".into()));

    let hits = client.search_anidb("hoshizora", 25).await.unwrap();
    let summary: Vec<_> = hits.iter().map(|hit| (hit.id, hit.shoko_id, hit.kind.as_deref(), hit.air_date.as_deref())).collect();
    assert_eq!(summary, vec![(9001, Some(11), Some("TV"), Some("2026-04-03")), (9005, None, Some("Unknown"), None)]);
    assert_eq!(hits[1].title, "Hoshizora Relay: Afterglow");

    assert!(client.plugin_fetch(9005).await.unwrap());
    client.refresh_anidb(9005).await.unwrap();
    assert!(matches!(client.refresh_anidb(9006).await, Err(ShokoError::Unauthorized { status: 403 })));
}

#[tokio::test]
async fn plugin_fetch_without_the_plugin_is_false() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/api/plugin/sonoko/v1/fetch")).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    let client = client(&server, ShokoAuth::ApiKey("key".into()));
    assert!(!client.plugin_fetch(1).await.unwrap());
}

#[tokio::test]
async fn notifies_shoko_of_placed_files_and_deletes_locations() {
    use wiremock::matchers::body_json;
    let server = MockServer::start().await;
    // Shoko's ManagedFolderController: 204, or a validation problem for a path outside every managed folder.
    Mock::given(method("POST"))
        .and(path("/api/v3/ManagedFolder/NotifyChangeDetected"))
        .and(header("apikey", "key"))
        .and(body_json(serde_json::json!({ "path": "/anime/drop/7 Show/x.mkv", "updateMylist": true })))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v3/ManagedFolder/NotifyChangeDetected"))
        .respond_with(ResponseTemplate::new(400).set_body_string(r#"{"errors":{"Path":["The path is outside of every managed folder."]}}"#))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v3/File/Location/78"))
        .and(query_param("deleteFile", "true"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::ApiKey("key".into()));
    client.notify_change_detected("/anime/drop/7 Show/x.mkv").await.unwrap();
    assert!(client.notify_change_detected("/elsewhere/x.mkv").await.is_err());
    client.delete_file_location(78).await.unwrap();
}

/// Shoko 6.0.1's `AiringCalendarDay`, as its model (`Shoko.Server/API/v3/Models/Airing`) serializes it: no recording
/// exists yet, so this is built from the model's property names. Only the parts Sonoko reads are filled in.
#[tokio::test]
async fn reads_the_airing_calendar() {
    let server = MockServer::start().await;
    let day = serde_json::json!([{
        "Date": "2026-12-16",
        "Episodes": [
            { "Lead": { "Time": "2026-12-16T15:30:00+00:00", "IsAllDay": false, "MovedFrom": null, "MovedTo": null,
                        "Airing": { "ID": "7d1d4f1e-0000-0000-0000-000000000001", "IsDateOnly": false, "IsEstimated": true,
                                    "IDs": { "ShokoEpisode": null, "AnidbEpisode": 17789112, "ShokoSeries": null, "AnidbAnime": 17789 } } },
              "Others": [] },
            { "Lead": { "Time": "2026-12-16T00:00:00+00:00", "IsAllDay": true,
                        "Airing": { "IsDateOnly": true, "IDs": { "AnidbEpisode": 500, "AnidbAnime": 5 } } },
              "Others": [] }
        ]
    }]);
    Mock::given(method("GET"))
        .and(path("/api/v3/AiringSchedule/Calendar"))
        .and(query_param("timeZone", "UTC"))
        .and(query_param("kind", "Original,Subtitled"))
        .and(query_param("inCollection", "true"))
        .and(query_param("from", "2026-12-14T00:00:00Z"))
        .respond_with(ResponseTemplate::new(200).set_body_json(day))
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::ApiKey("key".into()));
    let days = client.airing_calendar("2026-12-14T00:00:00Z", "2026-12-21T00:00:00Z").await.unwrap();
    let leads: Vec<_> = days[0].episodes.iter().map(|episode| &episode.lead).collect();
    assert_eq!(leads[0].time, "2026-12-16T15:30:00+00:00");
    assert_eq!((leads[0].airing.ids.anidb_episode, leads[0].airing.ids.anidb_anime), (Some(17789112), Some(17789)));
    assert!(leads[0].airing.is_estimated && !leads[0].is_all_day);
    assert!(leads[1].is_all_day && leads[1].airing.is_date_only);
}

#[tokio::test]
async fn reads_which_tmdb_episodes_an_anime_is() {
    let server = MockServer::start().await;
    for (route, name) in [
        ("/api/v3/Series/11/TMDB/Show/CrossReferences/Episode", "series-11-tmdb-episode-links.json"),
        ("/api/v3/TMDB/Show/4400", "tmdb-show-4400.json"),
    ] {
        let answer = ResponseTemplate::new(200).set_body_json(json(name));
        Mock::given(method("GET")).and(path(route)).respond_with(answer).mount(&server).await;
    }
    // In TMDB's own order, whatever Shoko prefers.
    for (route, name) in
        [("/api/v3/TMDB/Show/4400/Season", "tmdb-show-4400-season.json"), ("/api/v3/TMDB/Show/4400/Episode", "tmdb-show-4400-episode.json")]
    {
        let answer = ResponseTemplate::new(200).set_body_json(json(name));
        let ask = Mock::given(method("GET")).and(path(route)).and(query_param("alternateOrderingID", "default"));
        ask.respond_with(answer).expect(1).mount(&server).await;
    }
    let shoko = client(&server, ShokoAuth::ApiKey("key".into()));
    let links = shoko.series_tmdb_episode_links(11).await.unwrap();
    assert_eq!(links.iter().map(|link| link.episode).collect::<Vec<_>>(), [440011, 440012, 440021, 0]);
    assert_eq!(shoko.tmdb_show(4400).await.unwrap().unwrap().tvdb_id, Some(990400));
    let seasons = shoko.tmdb_show_seasons(4400).await.unwrap();
    assert_eq!(
        seasons.iter().map(|season| (season.number, season.title.as_str())).collect::<Vec<_>>(),
        [(1, "Season 1"), (2, "Second Harvest")]
    );
    assert_eq!(shoko.tmdb_show_episodes(4400).await.unwrap()[2].season_number, 2);
    assert!(shoko.series_tmdb_episode_links(99).await.unwrap().is_empty());
}

#[tokio::test]
async fn an_episode_is_read_in_tmdbs_own_order() {
    let server = MockServer::start().await;
    let body = |name: &str| ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json");
    Mock::given(method("GET"))
        .and(path("/api/v3/Episode/103/TMDB/Episode"))
        .respond_with(body("episode-103-tmdb-episode.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v3/TMDB/Episode/440013"))
        .and(query_param("alternateOrderingID", "default"))
        .respond_with(body("tmdb-episode-440013.json"))
        .mount(&server)
        .await;
    let shoko = client(&server, ShokoAuth::ApiKey("key".into()));
    let linked = shoko.episode_tmdb_episodes(103).await.unwrap();
    assert_eq!((linked[0].id, linked[0].season_number, linked[0].episode_number), (440013, 2, 15));
    let episode = shoko.tmdb_episode(440013).await.unwrap().unwrap();
    assert_eq!((episode.season_number, episode.episode_number, episode.season_id.as_str()), (1, 3, "44001"));
}

#[tokio::test]
async fn whether_shoko_renames_or_moves_on_import() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v3/Settings"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("settings.json")))
        .mount(&server)
        .await;
    let client = client(&server, ShokoAuth::ApiKey("key".into()));
    assert_eq!(client.relocates_on_import().await.unwrap(), (true, false));
}

/// Release records are read whole and sent back whole; a file without one answers 204, a file Shoko lacks 404.
#[tokio::test]
async fn reads_saves_and_removes_a_files_release_record() {
    use wiremock::matchers::body_json;
    let server = MockServer::start().await;
    let route = "/api/v3/ReleaseInfo/File/502";
    let record = json("release-info-file-502.json");
    let saved = json("release-info-file-502-saved.json");
    for (at, answer) in [
        (route, ResponseTemplate::new(200).set_body_json(record.clone())),
        ("/api/v3/ReleaseInfo/File/503", ResponseTemplate::new(204)),
        ("/api/v3/User/Current", ResponseTemplate::new(200).set_body_json(json("user-current.json"))),
    ] {
        Mock::given(method("GET")).and(path(at)).and(header("apikey", "key")).respond_with(answer).mount(&server).await;
    }
    let created = ResponseTemplate::new(201).set_body_json(saved.clone());
    Mock::given(method("POST")).and(path(route)).and(body_json(saved.clone())).respond_with(created).expect(1).mount(&server).await;
    Mock::given(method("DELETE")).and(path(route)).respond_with(ResponseTemplate::new(200)).expect(1).mount(&server).await;
    let forbidden = ResponseTemplate::new(403);
    Mock::given(method("POST")).and(path("/api/v3/ReleaseInfo/File/503")).respond_with(forbidden).mount(&server).await;
    let shoko = client(&server, ShokoAuth::ApiKey("key".into()));
    assert_eq!(shoko.release_info(502).await.unwrap(), Some(record));
    assert_eq!(shoko.release_info(503).await.unwrap(), None);
    assert!(matches!(shoko.release_info(999).await, Err(ShokoError::Status { status: 404, .. })));
    shoko.save_release_info(502, &saved).await.unwrap();
    shoko.delete_release_info(502).await.unwrap();
    assert!(matches!(shoko.save_release_info(503, &saved).await, Err(ShokoError::Unauthorized { status: 403 })));
    assert!(shoko.is_admin().await.unwrap());
}

/// Shoko deletes files by itself only with both settings on.
#[tokio::test]
async fn reads_whether_shoko_deletes_redundant_files() {
    for (on, allowed, deletes) in [(false, false, false), (true, false, false), (false, true, false), (true, true, true)] {
        let server = MockServer::start().await;
        let mut settings = json("settings.json");
        settings["ReleaseComparisonPreferences"]["AutoDeleteOnImport"] = on.into();
        settings["ReleaseComparisonPreferences"]["AllowDeletion"] = allowed.into();
        let answer = ResponseTemplate::new(200).set_body_json(settings);
        Mock::given(method("GET")).and(path("/api/v3/Settings")).respond_with(answer).mount(&server).await;
        let shoko = client(&server, ShokoAuth::ApiKey("key".into()));
        assert_eq!(shoko.deletes_redundant_files().await.unwrap(), deletes, "{on} {allowed}");
    }
}

/// A file is found by the end of its path, and an episode's files by its AniDB ID.
#[tokio::test]
async fn finds_files_by_path_and_by_episode() {
    let server = MockServer::start().await;
    let end = "Hoshizora Relay/[Kobo] Hoshizora Relay - 01 [1A2B3C4D].mkv";
    let found = ResponseTemplate::new(200).set_body_json(json("file-path-ends-with.json"));
    Mock::given(method("GET"))
        .and(path("/api/v3/File/PathEndsWith"))
        .and(query_param("path", end))
        .respond_with(found)
        .mount(&server)
        .await;
    let episode = ResponseTemplate::new(200).set_body_json(json("episode-anidb-90011-episode.json"));
    Mock::given(method("GET")).and(path("/api/v3/Episode/AniDB/90011/Episode")).respond_with(episode).mount(&server).await;
    let shoko = client(&server, ShokoAuth::ApiKey("key".into()));
    let files = shoko.files_at(end).await.unwrap();
    assert_eq!(files.iter().map(|file| file.id).collect::<Vec<_>>(), [501]);
    assert!(!shoko.episode_files(90011).await.unwrap().is_empty());
    assert!(shoko.episode_files(90099).await.unwrap().is_empty(), "an episode Shoko does not have has no files");
}

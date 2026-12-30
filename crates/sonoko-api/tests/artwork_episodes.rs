//! Episodes' pictures and the kinds Shokofin doesn't supply: seeing, choosing and filling them in, against a small Shoko,
//! Jellyfin and TMDB.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use common::api;
use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_shoko::{ShokoAuth, ShokoSettings};
use sonoko_store::{AnimeRow, TitleRow};

const HELD: &str = "00000000-0000-0000-0000-0000000000e2";
const OTHER: &str = "00000000-0000-0000-0000-0000000000e9";
const UPLOADED: &str = "00000000-0000-0000-0000-0000000000dd";

#[derive(Default)]
struct World {
    /// Jellyfin's pictures: (item, kind).
    pictures: BTreeMap<(String, String), Vec<u8>>,
    /// Shoko's preferred backdrop of each episode.
    preferred: BTreeMap<String, String>,
    writes: Vec<String>,
    refuse: bool,
    /// MediUX has the set of the fixtures.
    sets: bool,
    /// Its maker has added to it since.
    grown: bool,
    /// The episode whose link was last read.
    linked: String,
}

type Shared = Arc<Mutex<World>>;

fn jpeg(name: &str) -> Vec<u8> {
    [&[0xFF, 0xD8, 0xFF, 0xE0], name.as_bytes()].concat()
}

fn tag(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `a0` a show, `a01` its season, `e1`.. its episodes, which are Shoko's 1..
fn item(world: &World, id: &str) -> Value {
    let picture = |kind: &str| world.pictures.get(&(id.to_string(), kind.to_string()));
    let tags: serde_json::Map<String, Value> =
        ["Primary", "Thumb", "Banner", "Logo"].iter().filter_map(|kind| Some((kind.to_string(), json!(tag(picture(kind)?))))).collect();
    let mut value = json!({ "Id": id, "Name": format!("Item {id}"), "ImageTags": tags, "BackdropImageTags": [],
                            "ProviderIds": { "Custom": "shoko://series/101", "Shoko Series": "101", "Shoko Group": "7" } });
    match id {
        "a0" => value["Type"] = json!("Series"),
        "a01" => {
            value["Type"] = json!("Season");
            value["SeriesId"] = json!("a0");
            value["IndexNumber"] = json!(1);
        }
        _ => {
            let number: i64 = id[1..].parse().unwrap();
            value["Type"] = json!("Episode");
            value["SeriesId"] = json!("a0");
            value["SeriesName"] = json!("Item a0");
            value["SeasonId"] = json!("a01");
            value["ParentIndexNumber"] = json!(1);
            value["IndexNumber"] = json!(number);
            value["LocationType"] = json!("FileSystem");
            value["ProviderIds"] = json!({ "Shoko Series": "101", "Shoko Episode": number.to_string() });
            value["SeriesPrimaryImageTag"] = json!(world.pictures.get(&("a0".into(), "Primary".into())).map(|bytes| tag(bytes)));
            if let Some(bytes) = picture("Primary") {
                value["PrimaryImageAspectRatio"] = json!(if bytes.ends_with(b"tall") { 0.66 } else { 1.77 });
                value["ImageBlurHashes"] = json!({ "Primary": { tag(bytes): tag(bytes) } });
            }
        }
    }
    value
}

const EPISODES: [&str; 6] = ["e1", "e2", "e3", "e4", "e5", "e6"];

async fn answer(State(world): State<Shared>, method: Method, uri: Uri, body: Bytes) -> Response {
    let mut world = world.lock().unwrap();
    let path = uri.path().to_string();
    let query = uri.query().unwrap_or_default().replace("%2C", ",");
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let ok = |value: Value| axum::Json(value).into_response();
    let picture = |bytes: Vec<u8>| ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response();
    if method != Method::GET {
        world.writes.push(format!("{method} {path}"));
    }
    if path.starts_with("/api/v3/Image/Management") && world.refuse {
        return StatusCode::FORBIDDEN.into_response();
    }
    match (method.as_str(), parts.as_slice()) {
        // ── Shoko ──
        ("GET", ["api", "v3", "Series", "101"]) => {
            ok(json!({ "Name": "", "IDs": { "ID": 101, "ParentGroup": 7, "TopLevelGroup": 7, "AniDB": 1 } }))
        }
        ("GET", ["api", "v3", "Group", _]) => ok(json!({ "Name": "", "IDs": { "ID": 7, "MainSeries": 101, "TopLevelGroup": 7 } })),
        ("GET", ["api", "v3", "Series", "101", "Images"]) => {
            ok(json!({ "Backdrops": [{ "UID": HELD, "Source": "TMDB", "Available": true }] }))
        }
        ("GET", ["api", "v3", "Episode", id, "Images"]) => {
            let uids: Vec<String> = match *id {
                "1" | "2" => vec![HELD.into(), OTHER.into()],
                id => world.preferred.get(id).cloned().into_iter().collect(),
            };
            let preferred = world.preferred.get(*id);
            let images = uids.iter().map(|uid| {
                json!({ "UID": uid, "Source": "TMDB", "ContentType": "image/jpeg", "Available": true, "Preferred": Some(uid) == preferred })
            });
            ok(json!({ "Posters": [], "Backdrops": images.collect::<Vec<_>>() }))
        }
        ("GET", ["api", "v3", "Episode", id]) => ok(json!({ "IDs": { "ID": 0, "AniDB": 9000 + id.parse::<i64>().unwrap() } })),
        ("GET", ["api", "v3", "Episode", id, "TMDB", "Episode"]) => match *id {
            "3" => ok(json!([{ "ID": 440013, "SeasonID": "44001", "ShowID": 4400, "SeasonNumber": 1, "EpisodeNumber": 3 }])),
            _ => ok(json!([])),
        },
        ("GET", ["api", "v3", "Episode", _, "TMDB", "Movie"]) => ok(json!([])),
        ("GET", ["api", "v3", "TMDB", "Episode", "440013"]) => {
            assert!(query.contains("alternateOrderingID=default"), "{query}");
            ok(json!({ "ID": 440013, "SeasonID": "44001", "ShowID": 4400, "SeasonNumber": 1, "EpisodeNumber": 3 }))
        }
        ("GET", ["api", "v3", "Image", uid]) => picture(jpeg(if *uid == HELD { "held" } else { "other" })),
        ("POST", ["api", "v3", "Image", "Management", "Upload"]) => {
            ok(json!({ "UID": UPLOADED, "Source": "User", "ResourceID": "y", "ContentType": "image/jpeg" }))
        }
        (verb, ["api", "v3", "Image", "Management", "CrossReference", "Entity", "Shoko", "Episode", id]) => {
            if verb == "GET" {
                assert!(query.contains("imageType=Backdrop"), "an episode's picture is a backdrop in Shoko: {query}");
                let links = world
                    .preferred
                    .get(*id)
                    .map(|uid| json!({ "ID": 1, "ImageID": uid, "IsEnabled": true, "IsDesired": true, "IsPreferred": true }));
                let links: Vec<Value> = links.into_iter().collect();
                world.linked = id.to_string();
                return ok(json!({ "Total": links.len(), "List": links }));
            }
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["ImageType"], "Backdrop");
            world.preferred.insert(id.to_string(), body["ImageID"].as_str().unwrap().into());
            ok(json!({}))
        }
        ("GET", ["api", "v3", "Series", "101", "TMDB", "Show", "CrossReferences", "Episode"]) => {
            let links: Vec<Value> =
                (1..=3).map(|n| json!({ "AnidbEpisodeID": 9000 + n, "TmdbShowID": 4400, "TmdbEpisodeID": 440010 + n })).collect();
            ok(json!({ "Total": 3, "List": links }))
        }
        ("GET", ["api", "v3", "TMDB", "Show", "4400", "Season"]) => {
            ok(json!({ "Total": 1, "List": [{ "ID": "44001", "ShowID": 4400, "SeasonNumber": 1, "Title": "Season 1" }] }))
        }
        ("GET", ["api", "v3", "TMDB", "Show", "4400", "Episode"]) => {
            let episodes: Vec<Value> =
                (1..=3).map(|n| json!({ "ID": 440010 + n, "ShowID": 4400, "SeasonNumber": 1, "EpisodeNumber": n })).collect();
            ok(json!({ "Total": 3, "List": episodes }))
        }
        // One poster at a time, kept beside the episodes' under a name of its own.
        ("GET", ["api", "v3", "Image", "Management", "CrossReference", "Entity", "Shoko", "Series", "101"]) => {
            let link = world
                .preferred
                .get(if query.contains("imageType=Logo") { "series-logo" } else { "series" })
                .map(|uid| json!({ "ID": 9, "ImageID": uid, "IsEnabled": true, "IsDesired": true, "IsPreferred": true }));
            let links: Vec<Value> = link.into_iter().collect();
            ok(json!({ "Total": links.len(), "List": links }))
        }
        ("POST", ["api", "v3", "Image", "Management", "CrossReference", "Entity", "Shoko", "Series", "101"]) => {
            let body: Value = serde_json::from_slice(&body).unwrap();
            let key = if body["ImageType"] == "Logo" { "series-logo" } else { "series" };
            world.preferred.insert(key.into(), body["ImageID"].as_str().unwrap().into());
            ok(json!({}))
        }
        ("PUT" | "DELETE", ["api", "v3", "Image", "Management", "CrossReference", ..]) => {
            // Undo asks for what is there each time, and unlinks it.
            if parts.last() != Some(&"Preferred") {
                let unlinked = if parts[5] == "9" && world.preferred.contains_key("series-logo") {
                    "series-logo"
                } else if parts[5] == "9" {
                    "series"
                } else {
                    world.linked.clone().leak()
                };
                world.preferred.remove(unlinked);
            }
            ok(json!({}))
        }
        // ── The sites ──
        ("GET", ["api", "v3", "TMDB", "Show", "4400"]) => ok(json!({ "ID": 4400, "TvdbID": 990400, "Title": "Amber Field" })),
        ("GET", ["sites", "mediux", rest @ ..]) if world.sets => {
            let fixture =
                |name: &str| std::fs::read(format!("{}/../../fixtures/artwork-sites/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let set = json!({ "kind": "showSet", "id": 990001 });
            let asset = |n: u32| json!({ "id": format!("00000000-0000-4000-8000-0000000001{n:02}"), "extension": "jpg", "creator": { "username": "madeup" }, "set": set });
            match rest.join("/").as_str() {
                "shows/4400/assets" => ok(json!({ "data": { "posters": [asset(1)], "thumbs": [asset(3)] } })),
                "seasons/44001/assets" => ok(json!({ "data": { "posters": [asset(11)], "episodes": [
                    { "episodeNumber": 1, "titlecards": [asset(21)] }, { "episodeNumber": 2, "titlecards": [asset(22)] },
                    { "episodeNumber": 9, "titlecards": [asset(29)] }] } })),
                "shows/4400/sets" => fixture("mediux-show-sets.json").into_response(),
                "show-set/990001" => {
                    let mut set: Value = serde_json::from_slice(&fixture("mediux-show-set.json")).unwrap();
                    if world.grown {
                        // A better card for episode 1, and one for episode 3.
                        let cards = set["data"]["show"]["seasons"][0]["episodes"].as_array_mut().unwrap();
                        cards[0]["titlecard"] = asset(41);
                        cards[2] = json!({ "id": 440013, "episodeNumber": 3, "titlecard": asset(43) });
                    }
                    ok(set)
                }
                "boxsets/990003" => fixture("mediux-boxset.json").into_response(),
                other => panic!("not expected of MediUX: {other}"),
            }
        }
        ("GET", ["sites", "tmdb", rest @ ..]) => match rest.join("/").as_str() {
            "tv/4400/season/1/episode/3/images" => {
                ok(json!({ "stills": [{ "file_path": "/stillThree.jpg", "iso_639_1": null, "width": 1920, "height": 1080 }] }))
            }
            "tv/4400/images" => ok(json!({
                "logos": [{ "file_path": "/logoJa.jpg", "iso_639_1": "ja", "width": 800, "height": 300 },
                          { "file_path": "/logoEn.jpg", "iso_639_1": "en", "width": 800, "height": 300 }],
                "backdrops": [{ "file_path": "/plain.jpg", "iso_639_1": null, "width": 1920, "height": 1080 },
                              { "file_path": "/titled.jpg", "iso_639_1": "en", "width": 1920, "height": 1080 }] })),
            "tv/4400/season/1/images" => ok(json!({ "posters": [] })),
            other => panic!("not expected of TMDB: {other}"),
        },
        ("GET", ["sites", "mediux", "seasons", "44001", "assets"]) => {
            let card =
                |id: &str| json!([{ "id": id, "extension": "jpg", "width": 1920, "height": 1080, "creator": { "username": "madeup" } }]);
            ok(json!({ "data": { "posters": [], "episodes": [
                { "id": 1, "episodeNumber": 2, "titlecards": card("00000000-0000-4000-8000-000000000002") },
                { "id": 2, "episodeNumber": 3, "titlecards": card("00000000-0000-4000-8000-000000000003") }] } }))
        }
        ("GET", ["sites", "images", ..]) => picture(jpeg(parts.last().unwrap())),
        // ── Jellyfin ──
        ("GET", ["System", "Info"]) => ok(json!({ "ServerName": "Media", "Version": "12.4.0" })),
        ("GET", ["Plugins", ..]) => {
            ok(json!({ "DefaultLibraryStructure": "AniDB_Anime", "Image": { "Default": { "UsePreferred": true } } }))
        }
        ("GET", ["ScheduledTasks"]) => ok(json!([{ "Key": "RefreshLibrary", "State": "Idle" }])),
        ("GET", ["Library", "VirtualFolders"]) => {
            let options = json!({ "TypeOptions": [{ "MetadataFetchers": ["Shoko"] }] });
            ok(json!([{ "Name": "Anime", "ItemId": "aaaa", "Locations": ["/config/data/Shokofin/VFS/aaaa"], "LibraryOptions": options }]))
        }
        ("GET", ["Items"]) => {
            let ids: Vec<&str> = match query.split('&').find_map(|part| part.strip_prefix("Ids=")) {
                Some(ids) => ids.split(',').collect(),
                None if query.contains("IncludeItemTypes=Episode") => EPISODES.into(),
                None if query.contains("BoxSet&") => vec![],
                None => vec!["a0", "a01"],
            };
            let found: Vec<Value> = ids.iter().map(|id| item(&world, id)).collect();
            ok(json!({ "TotalRecordCount": found.len(), "Items": found }))
        }
        ("GET", ["Shows", "a0", "Episodes"]) => ok(json!({ "Items": EPISODES.map(|id| item(&world, id)) })),
        (verb, ["Items", id, "Images", kind, ..]) => {
            let key = (id.to_string(), kind.to_string());
            match verb {
                "GET" => world.pictures.get(&key).cloned().map_or_else(|| StatusCode::NOT_FOUND.into_response(), picture),
                "DELETE" => {
                    world.pictures.remove(&key);
                    StatusCode::NO_CONTENT.into_response()
                }
                _ => {
                    world.pictures.insert(key, base64::engine::general_purpose::STANDARD.decode(&body).unwrap());
                    StatusCode::NO_CONTENT.into_response()
                }
            }
        }
        other => panic!("not expected: {other:?}?{query}"),
    }
}

struct Set {
    state: AppState,
    id: i64,
    world: Shared,
}

impl Set {
    /// Episode 1 has a still, 2 to 4 have nothing, 5 and 6 have the same backdrop.
    async fn new() -> Self {
        let mut world = World::default();
        for (id, name) in [("a0", "show tall"), ("e1", "still one"), ("e5", "backdrop"), ("e6", "backdrop")] {
            world.pictures.insert((id.into(), "Primary".into()), jpeg(name));
        }
        let world: Shared = Arc::new(Mutex::new(world));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new().fallback(answer).with_state(world.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let site = |name: &str| format!("{address}/sites/{name}/").parse().unwrap();
        let sources = sonoko_api::SourcesState::new(sonoko_artwork::Sites {
            tmdb: site("tmdb"),
            tmdb_images: site("images"),
            fanart: site("fanart"),
            mediux: site("mediux"),
            mediux_images: site("images"),
            tvdb: site("tvdb"),
        });
        let state = common::state_with(sources).await;
        let mut tx = state.store.begin().await.unwrap();
        let row = AnimeRow {
            aid: 1,
            kind: "tv_series".into(),
            main_title: "Anime 1".into(),
            eps_regular: Some(6),
            start_date: Some("2011-01-01".into()),
            end_date: None,
            restricted: false,
            description: None,
            poster_url: None,
            shoko_series_id: Some(101),
            titles: vec![TitleRow { kind: "main".into(), lang: "x-jat".into(), title: "Anime 1".into() }],
        };
        sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
        tx.commit().await.unwrap();
        let id = api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 1 }))).await.body["id"].as_i64().unwrap();
        api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": address, "apiKey": "jf-key" }))).await;
        let settings = ShokoSettings { base_url: address.parse().unwrap(), auth: ShokoAuth::ApiKey("key".into()), device: "sonoko".into() };
        state.shoko.connect(Some(settings), false).unwrap();
        Self { state, id, world }
    }

    async fn call(&self, method: &str, route: &str, body: Option<Value>) -> common::Answer {
        api(&self.state, method, &format!("/api/v3/{}", route.replace("{id}", &self.id.to_string())), body).await
    }

    /// Runs the check, and answers its message.
    async fn check(&self, body: Value) -> String {
        let mut command = json!({ "name": "CheckMissingArtwork" });
        body.as_object().unwrap().iter().for_each(|(key, value)| command[key] = value.clone());
        let id = self.call("POST", "command", Some(command)).await.body["id"].as_i64().unwrap();
        let done = common::finished_command(&self.state, id).await;
        done["message"].as_str().unwrap_or_default().to_string()
    }

    async fn run(&self, name: &str, body: Value) -> Value {
        let mut command = json!({ "name": name });
        body.as_object().unwrap().iter().for_each(|(key, value)| command[key] = value.clone());
        let id = self.call("POST", "command", Some(command)).await.body["id"].as_i64().unwrap();
        common::finished_command(&self.state, id).await
    }

    /// The episodes the last check named, and why.
    async fn lacking(&self) -> Vec<(String, String)> {
        let report = self.call("GET", "artwork/missing", None).await.body;
        let text = |value: &Value| value.as_str().unwrap().to_string();
        report["episodes"].as_array().unwrap().iter().map(|row| (text(&row["id"]), text(&row["state"]))).collect()
    }

    fn picture(&self, id: &str, kind: &str) -> Option<Vec<u8>> {
        self.world.lock().unwrap().pictures.get(&(id.to_string(), kind.to_string())).cloned()
    }
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter().map(|(id, state)| (id.to_string(), state.to_string())).collect()
}

#[tokio::test]
async fn the_page_lists_episodes_and_what_their_pictures_are() {
    let set = Set::new().await;
    let page = set.call("GET", "series/{id}/artwork", None).await.body;
    let season = &page["shows"][0]["seasons"][0];
    assert_eq!(season["episodes"], 6);
    let stills = season["stills"].as_array().unwrap();
    let states: Vec<Option<&str>> = stills.iter().map(|row| row["images"]["still"][0]["state"].as_str()).collect();
    assert_eq!(states, [None, None, None, None, Some("repeated"), Some("repeated")]);
    assert_eq!(stills[1]["images"], json!({}));
    assert_eq!(stills[0]["entry"], json!({ "kind": "shokoEpisode", "id": 1 }));
    assert_eq!((stills[0]["slots"].clone(), stills[0]["number"].as_i64()), (json!(["still"]), Some(1)));
    // What Shokofin doesn't supply can be chosen all the same.
    assert_eq!(page["shows"][0]["slots"], json!(["primary", "backdrop", "logo", "thumb", "banner", "art"]));
    assert_eq!(season["slots"], json!(["primary", "logo", "thumb", "banner"]));
}

#[tokio::test]
async fn an_episodes_picture_is_chosen_and_undone() {
    let set = Set::new().await;
    let offered = set.call("GET", "series/{id}/artwork/candidates?itemId=e2&slot=still", None).await.body;
    assert_eq!(offered.as_array().unwrap().len(), 2);
    let made = set.call("PUT", "series/{id}/artwork/choice", Some(json!({ "itemId": "e2", "slot": "still", "uid": OTHER }))).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(set.picture("e2", "Primary"), Some(jpeg("other")));
    assert_eq!(set.world.lock().unwrap().preferred["2"], OTHER);
    assert!(made.body["images"]["e2"]["still"][0]["url"].as_str().unwrap().starts_with("/MediaCover/jellyfin/e2/Primary/0"));
    assert_eq!(set.picture("a0", "Primary"), Some(jpeg("show tall")), "nothing else changed");
    let poster = set.call("PUT", "series/{id}/artwork/choice", Some(json!({ "itemId": "e2", "slot": "primary", "uid": OTHER }))).await;
    assert_eq!(poster.status, StatusCode::BAD_REQUEST, "an episode has no poster");
}

#[tokio::test]
async fn the_sites_offer_pictures_of_that_episode_alone() {
    let set = Set::new().await;
    set.call("PUT", "settings/artwork", Some(json!({ "tmdbToken": "token", "mediux": true }))).await;
    let found = set.call("GET", "series/{id}/artwork/sources?itemId=e3&slot=still", None).await.body;
    let ids: Vec<Vec<&str>> = found["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|site| site["images"].as_array().unwrap().iter().map(|image| image["id"].as_str().unwrap()).collect())
        .collect();
    assert_eq!(ids, [vec!["stillThree.jpg"], vec![], vec!["00000000-0000-4000-8000-000000000003"], vec![]], "{found}");
}

#[tokio::test]
async fn a_thumb_is_kept_by_sonoko_and_can_be_taken_off() {
    let set = Set::new().await;
    let made = set.call("PUT", "series/{id}/artwork/choice", Some(json!({ "itemId": "a0", "slot": "thumb", "uid": HELD }))).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(set.picture("a0", "Thumb"), Some(jpeg("held")));
    assert_eq!(set.picture("a01", "Thumb"), None, "each has its own");
    assert_eq!(made.body["own"]["a0"]["thumb"]["state"], "kept");
    assert!(set.world.lock().unwrap().writes.iter().all(|write| !write.contains("CrossReference")), "Shoko isn't told");
    let off = set.call("DELETE", "series/{id}/artwork/choice?itemId=a0&slot=thumb", None).await;
    assert_eq!(off.status, StatusCode::OK, "{}", off.body);
    assert_eq!(set.picture("a0", "Thumb"), None);
}

#[tokio::test]
async fn the_check_only_reports_until_told_to_fill() {
    let set = Set::new().await;
    assert_eq!(set.check(json!({})).await, "5 of 6 episodes have no picture of their own");
    let all = pairs(&[("e2", "none"), ("e3", "none"), ("e4", "none"), ("e5", "repeated"), ("e6", "repeated")]);
    assert_eq!(set.lacking().await, all);
    assert_eq!(set.world.lock().unwrap().writes, Vec::<String>::new());
    let report = set.call("GET", "artwork/missing", None).await.body;
    assert_eq!(report["episodes"][0]["seriesId"], set.id);
    assert_eq!(report["items"][0]["missing"], json!(["backdrop", "logo", "thumb", "banner"]));
    assert_eq!(report["items"][1]["missing"], json!(["primary"]), "the season");

    // Without TMDB, what Shoko has.
    assert_eq!(set.check(json!({ "fill": true })).await, "Gave 1 episode a picture. 4 of 6 episodes have no picture of their own");
    assert_eq!(set.picture("e2", "Primary"), Some(jpeg("held")));
    assert!(!set.world.lock().unwrap().preferred.contains_key("2"), "Shoko had it already");

    // With it, TMDB's, which Shoko is given.
    set.call("PUT", "settings/artwork", Some(json!({ "tmdbToken": "token" }))).await;
    assert_eq!(
        set.check(json!({ "fill": true, "seriesId": set.id })).await,
        "Gave 1 episode a picture. 3 of 6 episodes have no picture of their own"
    );
    assert_eq!(set.picture("e3", "Primary"), Some(jpeg("stillThree.jpg")));
    assert_eq!(set.world.lock().unwrap().preferred["3"], UPLOADED);
    assert_eq!(set.picture("e1", "Primary"), Some(jpeg("still one")), "one with a still is left alone");
    assert_eq!(set.lacking().await, pairs(&[("e4", "none"), ("e5", "repeated"), ("e6", "repeated")]));
    let report = set.call("GET", "artwork/missing", None).await.body;
    assert_eq!(report["episodes"][0]["tried"], true);

    // Another franchise's episodes are left.
    let writes = set.world.lock().unwrap().writes.len();
    set.world.lock().unwrap().pictures.remove(&("e2".into(), "Primary".into()));
    set.check(json!({ "fill": true, "seriesId": set.id + 1 })).await;
    assert_eq!(set.world.lock().unwrap().writes.len(), writes);
}

#[tokio::test]
async fn a_picture_chosen_for_two_episodes_is_left_alone() {
    let set = Set::new().await;
    {
        let mut world = set.world.lock().unwrap();
        for id in ["5", "6"] {
            world.preferred.insert(id.into(), HELD.into());
            world.pictures.insert((format!("e{id}"), "Primary".into()), jpeg("held"));
        }
    }
    set.check(json!({ "fill": true })).await;
    let lacking: Vec<String> = set.lacking().await.into_iter().map(|(id, _)| id).collect();
    assert_eq!(lacking, ["e3", "e4"], "Shoko's own choice for them is no mistake");
}

#[tokio::test]
async fn a_key_that_isnt_an_administrators_stops_the_filling_and_says_so() {
    let set = Set::new().await;
    set.call("PUT", "settings/artwork", Some(json!({ "tmdbToken": "token" }))).await;
    set.world.lock().unwrap().refuse = true;
    let said = set.check(json!({ "fill": true })).await;
    let report = set.call("GET", "artwork/missing", None).await.body;
    assert!(report["problem"].as_str().unwrap().contains("administrator"), "{said} {report}");
    assert_eq!(report["filled"], 1);
    assert_eq!(set.picture("e3", "Primary"), None);
}

#[tokio::test]
async fn a_whole_set_is_seen_applied_and_undone() {
    let set = Set::new().await;
    let off = set.call("GET", "series/{id}/artwork/sets", None).await;
    assert_eq!(off.status, StatusCode::BAD_REQUEST, "MediUX is off");
    set.call("PUT", "settings/artwork", Some(json!({ "mediux": true }))).await;
    set.world.lock().unwrap().sets = true;

    let found = set.call("GET", "series/{id}/artwork/sets", None).await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    let listed = &found.body["sets"][0];
    assert_eq!((listed["kind"].as_str(), listed["id"].as_i64()), (Some("showSet"), Some(990001)));
    assert_eq!((listed["title"].as_str(), listed["creator"].as_str()), (Some("Amber Field"), Some("madeup")));
    let counts = ["posters", "titleCards", "thumbs"].map(|name| listed[name].as_i64().unwrap());
    assert_eq!(counts, [2, 2, 1], "episode 9 isn't here");
    assert_eq!(found.body["episodes"], 3, "the episodes linked to TMDB");

    let seen = set.call("GET", "series/{id}/artwork/sets/showSet/990001", None).await;
    assert_eq!(seen.status, StatusCode::OK, "{}", seen.body);
    let picks: Vec<(&str, &str, bool)> = seen.body["picks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pick| (pick["itemId"].as_str().unwrap(), pick["slot"].as_str().unwrap(), pick["own"].as_bool().unwrap()))
        .collect();
    let expected =
        [("a0", "primary", true), ("a0", "thumb", true), ("a01", "primary", false), ("e1", "still", false), ("e2", "still", false)];
    assert_eq!(picks, expected, "the show and its season share an entry, so the show's poster is its own");
    assert_eq!(seen.body["picks"][2]["on"], json!(["a01"]));

    let before = set.world.lock().unwrap().pictures.clone();
    let ticked: Vec<Value> =
        expected.iter().filter(|(_, slot, _)| *slot != "thumb").map(|(item, slot, _)| json!({ "itemId": item, "slot": slot })).collect();
    let order = json!({ "seriesId": set.id, "setKind": "showSet", "setId": 990001, "picks": ticked });
    let done = set.run("ApplyArtworkSet", order).await;
    assert_eq!(
        (done["status"].as_str(), done["message"].as_str()),
        (Some("completed"), Some("Applied 4 pictures from Amber Field by madeup"))
    );
    let image = |n: u32| Some(jpeg(&format!("00000000-0000-4000-8000-0000000001{n:02}.jpg")));
    assert_eq!([set.picture("a0", "Primary"), set.picture("a01", "Primary")], [image(1), image(11)]);
    assert_eq!([set.picture("e1", "Primary"), set.picture("e2", "Primary"), set.picture("e3", "Primary")], [image(21), image(22), None]);
    assert_eq!(set.picture("a0", "Thumb"), None, "it wasn't ticked");

    let page = set.call("GET", "series/{id}/artwork", None).await.body;
    let changes = page["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "one line for all of it: {}", page["changes"]);
    assert_eq!((changes[0]["label"].as_str(), changes[0]["canUndo"].as_bool()), (Some("Amber Field by madeup"), Some(true)));
    let history = set.call("GET", "history/series?seriesId={id}", None).await.body;
    let events = history.as_array().unwrap().iter().filter(|row| row["sonokoEvent"] == "artworkChanged").count();
    assert_eq!(events, 1);

    let undone = set.run("UndoArtworkSet", json!({ "batchId": changes[0]["batch"] })).await;
    assert_eq!(undone["status"], "completed", "{undone}");
    assert_eq!(set.world.lock().unwrap().pictures, before, "everything as it was");
    let page = set.call("GET", "series/{id}/artwork", None).await.body;
    assert_eq!((page["changes"][0]["state"].as_str(), page["changes"][0]["canUndo"].as_bool()), (Some("undone"), Some(false)));
}

#[tokio::test]
async fn a_picture_chosen_by_itself_starts_unticked_in_a_set() {
    let set = Set::new().await;
    set.call("PUT", "settings/artwork", Some(json!({ "mediux": true }))).await;
    set.world.lock().unwrap().sets = true;
    let made = set.call("PUT", "series/{id}/artwork/choice", Some(json!({ "itemId": "e2", "slot": "still", "uid": OTHER }))).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    let seen = set.call("GET", "series/{id}/artwork/sets/showSet/990001", None).await.body;
    let picked: Vec<&str> = seen["picks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|pick| pick["picked"] == true)
        .map(|pick| pick["itemId"].as_str().unwrap())
        .collect();
    assert_eq!(picked, ["e2"]);
}

#[tokio::test]
async fn a_followed_set_gives_what_its_maker_adds() {
    let set = Set::new().await;
    set.call("PUT", "settings/artwork", Some(json!({ "mediux": true }))).await;
    set.world.lock().unwrap().sets = true;
    let before = set.world.lock().unwrap().pictures.clone();
    let image = |n: u32| Some(jpeg(&format!("00000000-0000-4000-8000-0000000001{n:02}.jpg")));
    assert_eq!(set.run("FollowArtworkSets", json!({})).await["message"], "No set is followed");

    // Episode 1's card and the posters' places are turned down or left out; episode 2's isn't.
    let picks = json!([{ "itemId": "e1", "slot": "still" }, { "itemId": "e2", "slot": "still" }]);
    let order = json!({ "seriesId": set.id, "setKind": "showSet", "setId": 990001, "picks": picks, "follow": true });
    assert_eq!(set.run("ApplyArtworkSet", order).await["status"], "completed");
    let line = async || set.call("GET", "series/{id}/artwork", None).await.body["changes"][0].clone();
    assert_eq!(line().await["follow"], true);
    let quiet = set.run("FollowArtworkSets", json!({})).await;
    assert_eq!(quiet["message"], "Nothing new in 1 followed set", "{quiet}");

    set.world.lock().unwrap().grown = true;
    let grown = set.run("FollowArtworkSets", json!({})).await;
    assert_eq!(grown["message"], "Added 2 pictures from followed sets", "{grown}");
    assert_eq!(
        [set.picture("e1", "Primary"), set.picture("e2", "Primary"), set.picture("e3", "Primary")],
        [image(41), image(22), image(43)]
    );
    assert_eq!(set.picture("a0", "Primary"), before.get(&("a0".into(), "Primary".into())).cloned(), "posters weren't taken from it");
    assert_eq!(set.run("FollowArtworkSets", json!({})).await["message"], "Nothing new in 1 followed set");

    let undone = set.run("UndoArtworkSet", json!({ "batchId": line().await["batch"] })).await;
    assert_eq!(undone["status"], "completed", "{undone}");
    assert_eq!(set.world.lock().unwrap().pictures, before, "the added ones too, down to what was there first");
    assert_eq!(line().await["follow"], false);
    assert_eq!(set.run("FollowArtworkSets", json!({})).await["message"], "No set is followed");
    let again = set.call("PUT", &format!("artwork/sets/{}/follow", line().await["batch"]), Some(json!({ "follow": true }))).await;
    assert_eq!(again.status, StatusCode::BAD_REQUEST, "nothing of it is in use");
}

#[tokio::test]
async fn following_leaves_other_choices_and_refusals_alone() {
    let set = Set::new().await;
    set.call("PUT", "settings/artwork", Some(json!({ "mediux": true }))).await;
    set.world.lock().unwrap().sets = true;
    // Episode 1's card is left unticked.
    let picks = json!([{ "itemId": "e2", "slot": "still" }]);
    let order = json!({ "seriesId": set.id, "setKind": "showSet", "setId": 990001, "picks": picks, "follow": true });
    assert_eq!(set.run("ApplyArtworkSet", order).await["status"], "completed");
    // And episode 3 is given a picture by hand before the set has one.
    let choice = json!({ "itemId": "e3", "slot": "still", "remote": { "source": "mediux", "id": "00000000-0000-4000-8000-000000000003" } });
    set.world.lock().unwrap().sets = false;
    let made = set.call("PUT", "series/{id}/artwork/choice", Some(choice)).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    let by_hand = set.picture("e3", "Primary");
    {
        let mut world = set.world.lock().unwrap();
        world.sets = true;
        world.grown = true;
    }
    assert_eq!(set.run("FollowArtworkSets", json!({})).await["message"], "Nothing new in 1 followed set");
    assert_eq!((set.picture("e1", "Primary"), set.picture("e3", "Primary")), (Some(jpeg("still one")), by_hand));
}

#[tokio::test]
async fn a_boxset_is_offered_from_its_set_and_seen_like_one() {
    let set = Set::new().await;
    set.call("PUT", "settings/artwork", Some(json!({ "mediux": true }))).await;
    set.world.lock().unwrap().sets = true;
    let one = set.call("GET", "series/{id}/artwork/sets/showSet/990001", None).await.body;
    assert_eq!(one["boxset"], 990003);
    let boxset = set.call("GET", &format!("series/{{id}}/artwork/sets/boxset/{}", one["boxset"]), None).await.body;
    assert_eq!((boxset["sets"].as_i64(), boxset["boxset"].is_null()), (Some(2), true), "{boxset}");
    assert_eq!(boxset["picks"], one["picks"], "the film in it isn't in this franchise");
}

#[tokio::test]
async fn missing_artwork_is_filled_from_what_is_at_hand() {
    let set = Set::new().await;
    assert!(set.run("FillArtwork", json!({})).await["message"].as_str().unwrap().starts_with("No kind of artwork"), "off until chosen");
    let done = set.run("FillArtwork", json!({ "slots": ["primary", "backdrop", "thumb"] })).await;
    assert_eq!(done["message"], "Filled in 2 missing pictures, 2 with what Shoko already had. Nothing fitting was found for 1", "{done}");
    assert_eq!(set.picture("a0", "Backdrop"), Some(jpeg("held")), "Shoko had one");
    assert_eq!(set.picture("a01", "Primary"), Some(jpeg("show tall")), "the season shows what its show does: they share an entry");
    assert_eq!(set.picture("a0", "Primary"), Some(jpeg("show tall")), "which didn't change");
    assert_eq!(set.picture("a0", "Thumb"), None, "a backdrop without the title is no thumb");
    assert!(set.world.lock().unwrap().writes.iter().all(|write| !write.contains("/api/v3/")), "Shoko was told nothing");
}

#[tokio::test]
async fn what_is_brought_in_is_a_line_with_an_undo() {
    let set = Set::new().await;
    set.call("PUT", "settings/artwork", Some(json!({ "tmdbToken": "token", "fillLogos": true }))).await;
    let before = set.world.lock().unwrap().pictures.clone();
    let done = set.run("FillArtwork", json!({ "slots": ["logo", "thumb"], "seriesId": set.id })).await;
    assert_eq!(done["message"], "Filled in 2 missing pictures", "{done}");
    assert_eq!(set.picture("a0", "Logo"), Some(jpeg("logoEn.jpg")), "in the language asked for");
    assert_eq!(set.picture("a01", "Logo"), Some(jpeg("logoEn.jpg")), "it shares the entry");
    assert_eq!(set.picture("a0", "Thumb"), Some(jpeg("titled.jpg")), "a backdrop with the title on it");
    let page = set.call("GET", "series/{id}/artwork", None).await.body;
    let line = &page["changes"][0];
    assert_eq!((line["fill"].as_bool(), line["canUndo"].as_bool()), (Some(true), Some(true)));
    let follow = set.call("PUT", &format!("artwork/sets/{}/follow", line["batch"]), Some(json!({ "follow": true }))).await;
    assert_eq!(follow.status, StatusCode::BAD_REQUEST, "it is no set");
    let undone = set.run("UndoArtworkSet", json!({ "batchId": line["batch"] })).await;
    assert_eq!(undone["status"], "completed", "{undone}");
    assert_eq!(set.world.lock().unwrap().pictures, before);
}

#[tokio::test]
async fn the_page_says_what_was_looked_for_in_vain() {
    let set = Set::new().await;
    set.check(json!({})).await;
    set.run("FillArtwork", json!({ "slots": ["backdrop", "banner"] })).await;
    let report = set.call("GET", "artwork/missing", None).await.body;
    assert_eq!(report["items"][0]["missing"], json!(["logo", "thumb", "banner"]), "the filled one is off the list at once");
    assert_eq!(report["items"][0]["tried"], json!(["banner"]));
}

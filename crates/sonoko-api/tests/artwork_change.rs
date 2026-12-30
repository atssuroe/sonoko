//! Choosing pictures and undoing it, against a small Shoko and Jellyfin that keep what they are told.

mod common;

use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, Request, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use common::{KEY, api};
use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_shoko::{ShokoAuth, ShokoSettings};
use sonoko_store::{AnimeRow, TitleRow};
use tower::ServiceExt;

const OLD: &str = "00000000-0000-0000-0000-0000000000aa";
const NEW: &str = "00000000-0000-0000-0000-0000000000bb";
const REMOTE: &str = "00000000-0000-0000-0000-0000000000cc";
const UPLOADED: &str = "00000000-0000-0000-0000-0000000000dd";

#[derive(Clone, Debug, PartialEq)]
struct Link {
    id: i64,
    uid: String,
    preferred: bool,
    desired: bool,
}

/// Shoko and Jellyfin in one: their routes don't meet.
#[derive(Default)]
struct World {
    /// Whether Shoko has no TVDB ID for the show.
    no_tvdb: bool,
    links: Vec<Link>,
    next_link: i64,
    /// Images Shoko holds, by ID.
    held: Vec<(String, Vec<u8>)>,
    /// Each Jellyfin item's posters and backdrops.
    posters: Vec<(String, Option<Vec<u8>>)>,
    backdrops: Vec<Vec<u8>>,
    /// Not an administrator's key.
    refuse: bool,
    /// An item Jellyfin fails to change.
    broken: Option<String>,
    writes: Vec<String>,
    /// Jellyfin's scans: how many ended, and whether one runs.
    scans: usize,
    scanning: bool,
    /// The library reads the real folders, where this file is.
    beside: Option<String>,
    /// The TMDB season each of the anime's episodes is linked to.
    seasons: Vec<i64>,
    /// What the artwork sites were asked.
    asked: Vec<String>,
}

type Shared = Arc<Mutex<World>>;

fn jpeg(name: &str) -> Vec<u8> {
    [&[0xFF, 0xD8, 0xFF, 0xE0], name.as_bytes()].concat()
}

fn item(world: &World, id: &str) -> Value {
    let poster = world.posters.iter().find(|(known, _)| known == id).and_then(|(_, picture)| picture.as_ref());
    let tags =
        poster.map_or(json!({}), |bytes| json!({ "Primary": format!("{:x}", bytes.iter().map(|byte| u64::from(*byte)).sum::<u64>()) }));
    let backdrops: Vec<String> = if id == "a0" { world.backdrops.iter().map(|b| b.len().to_string()).collect() } else { vec![] };
    let mut value = json!({ "Id": id, "Name": format!("Item {id}"), "ImageTags": tags, "BackdropImageTags": backdrops,
                            "ProviderIds": { "Custom": "shoko://series/101", "Shoko Series": "101", "Shoko Group": "7" } });
    if id.len() == 2 {
        value["Type"] = json!("Series");
    } else {
        value["Type"] = json!("Season");
        value["SeriesId"] = json!(&id[..2]);
        value["IndexNumber"] = json!(1);
    }
    value
}

async fn answer(State(world): State<Shared>, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let mut world = world.lock().unwrap();
    let path = uri.path().to_string();
    let query = uri.query().unwrap_or_default().to_string();
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let ok = |value: Value| axum::Json(value).into_response();
    let list = |list: Vec<Value>| axum::Json(json!({ "Total": list.len(), "List": list })).into_response();
    if method != Method::GET {
        world.writes.push(format!("{method} {path}"));
    }
    if path.starts_with("/api/v3/Image/Management") && world.refuse {
        return StatusCode::FORBIDDEN.into_response();
    }
    match (method.as_str(), parts.as_slice()) {
        // ── Shoko ──
        ("GET", ["api", "v3", "Series", id]) => {
            let id: i64 = id.parse().unwrap();
            ok(json!({ "Name": "", "IDs": { "ID": id, "ParentGroup": 7, "TopLevelGroup": 7, "AniDB": id - 100 } }))
        }
        ("GET", ["api", "v3", "Group", _]) => ok(json!({ "Name": "", "IDs": { "ID": 7, "MainSeries": 101, "TopLevelGroup": 7 } })),
        ("GET", ["api", "v3", "Series", "101", "Images"]) => {
            let image = |uid: &str| json!({ "UID": uid, "Source": "AniDB", "ResourceID": "x", "ContentType": "image/jpeg", "Available": uid != REMOTE });
            ok(json!({ "Posters": [image(OLD), image(NEW), image(REMOTE)], "Backdrops": [image(NEW)] }))
        }
        ("GET", ["api", "v3", "Image", uid]) => match world.held.iter().find(|(known, _)| known == uid) {
            Some((_, bytes)) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes.clone()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        ("POST", ["api", "v3", "Image", "Management", uid, "Download"]) => {
            let uid = uid.to_string();
            world.held.push((uid, jpeg("remote")));
            ok(json!({}))
        }
        ("POST", ["api", "v3", "Image", "Management", "Upload"]) => {
            ok(json!({ "UID": UPLOADED, "Source": "User", "ResourceID": "y", "ContentType": "image/jpeg" }))
        }
        ("GET", ["api", "v3", "Image", "Management", "CrossReference", "Entity", "Shoko", "Series", "101"]) => {
            assert!(query.contains("linkedEntityImages=false"), "{query}");
            // One list serves both slots: the tests use one at a time.
            let rows = world.links.iter().map(|link| {
                json!({ "ID": link.id, "ImageID": link.uid, "IsEnabled": true, "IsDesired": link.desired, "IsPreferred": link.preferred })
            });
            list(rows.collect())
        }
        ("POST", ["api", "v3", "Image", "Management", "CrossReference", "Entity", "Shoko", "Series", "101"]) => {
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["IsPreferred"], true);
            world.links.iter_mut().for_each(|link| link.preferred = false);
            world.next_link += 1;
            let link = Link { id: world.next_link, uid: body["ImageID"].as_str().unwrap().into(), preferred: true, desired: true };
            world.links.push(link);
            ok(json!({}))
        }
        (verb @ ("PUT" | "DELETE"), ["api", "v3", "Image", "Management", "CrossReference", id, "Preferred"]) => {
            let id: i64 = id.parse().unwrap();
            for link in &mut world.links {
                if link.id == id {
                    link.preferred = verb == "PUT";
                    link.desired |= verb == "PUT";
                } else if verb == "PUT" {
                    link.preferred = false;
                }
            }
            ok(json!({}))
        }
        ("PATCH", ["api", "v3", "Image", "Management", "CrossReference", id]) => {
            let (id, body): (i64, Value) = (id.parse().unwrap(), serde_json::from_slice(&body).unwrap());
            world.links.iter_mut().filter(|link| link.id == id).for_each(|link| link.desired = body["IsDesired"].as_bool().unwrap());
            ok(json!({}))
        }
        ("DELETE", ["api", "v3", "Image", "Management", "CrossReference", id]) => {
            let id: i64 = id.parse().unwrap();
            world.links.retain(|link| link.id != id);
            ok(json!({}))
        }
        ("GET", ["api", "v3", "Series", "101", "TMDB", "Show", "CrossReferences", "Episode"]) => list(
            world.seasons.iter().enumerate().map(|(at, season)| {
                json!({ "AnidbEpisodeID": at + 1, "TmdbShowID": 4400, "TmdbEpisodeID": season * 100 + at as i64 })
            }).collect(),
        ),
        ("GET", ["api", "v3", "Series", "101", "TMDB", "Movie"]) => ok(json!([])),
        ("GET", ["api", "v3", "TMDB", "Show", "4400"]) => {
            ok(json!({ "ID": 4400, "TvdbID": (!world.no_tvdb).then_some(990400), "Title": "Amber Field" }))
        }
        ("GET", ["api", "v3", "TMDB", "Show", "4400", "Season"]) => list(
            [1, 2].map(|number| json!({ "ID": format!("4400{number}"), "ShowID": 4400, "SeasonNumber": number, "Title": format!("Season {number}") })).into(),
        ),
        ("GET", ["api", "v3", "TMDB", "Show", "4400", "Episode"]) => list(
            world.seasons.iter().enumerate().map(|(at, season)| json!({ "ID": season * 100 + at as i64, "SeasonNumber": season })).collect(),
        ),
        // ── The artwork sites ──
        ("GET" | "POST", ["sites", rest @ ..]) => {
            world.asked.push(rest.join("/"));
            let fixture = |name: &str| std::fs::read(format!("{}/../../fixtures/artwork-sites/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            match rest {
                ["images", ..] => ([(header::CONTENT_TYPE, "image/jpeg")], jpeg(rest.last().unwrap())).into_response(),
                ["tmdb", .., "season", "2", "images"] => {
                    ok(json!({ "posters": [{ "file_path": "/seasonTwo.jpg", "iso_639_1": "en", "width": 1000, "height": 1500 }] }))
                }
                ["tmdb", "tv", "4400", "images"] => fixture("tmdb-images.json").into_response(),
                ["tmdb", "tv", "4400", "external_ids"] => ok(json!({ "tvdb_id": 990400 })),
                ["tvdb", "login"] => fixture("tvdb-login.json").into_response(),
                ["tvdb", "artwork", "types"] => fixture("tvdb-artwork-types.json").into_response(),
                ["tvdb", "series", "990400", "artworks"] => fixture("tvdb-series-artworks.json").into_response(),
                ["fanart", "tv", "990400"] => fixture("fanart-tv.json").into_response(),
                ["mediux", "shows", "4400", "assets"] => fixture("mediux-show-assets.json").into_response(),
                ["mediux", "seasons", ..] => (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "60")]).into_response(),
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }
        // ── Jellyfin ──
        ("GET", ["System", "Info"]) => ok(json!({ "ServerName": "Media", "Version": "12.4.0" })),
        ("GET", ["Plugins", ..]) => {
            ok(json!({ "DefaultLibraryStructure": "AniDB_Anime", "Image": { "Default": { "UsePreferred": true } } }))
        }
        ("GET", ["ScheduledTasks"]) => ok(json!([{ "Key": "RefreshLibrary", "State": if world.scanning { "Running" } else { "Idle" },
            "LastExecutionResult": { "EndTimeUtc": format!("2026-12-29T00:00:{:02}Z", world.scans) } }])),
        ("GET", ["Items", id, "Images"]) => {
            let path = world.beside.clone().expect("only asked of real folders");
            ok(if *id == "a0" { json!([{ "ImageType": "Primary", "Path": path }]) } else { json!([]) })
        }
        ("GET", ["Library", "VirtualFolders"]) => {
            let folder = if world.beside.is_some() { "/anime" } else { "/config/data/Shokofin/VFS/aaaa" };
            let options = json!({ "TypeOptions": [{ "MetadataFetchers": ["Shoko"] }] });
            ok(json!([{ "Name": "Anime", "ItemId": "aaaa", "Locations": [folder], "LibraryOptions": options }]))
        }
        ("GET", ["Items"]) => {
            let ids: Vec<String> = world.posters.iter().map(|(id, _)| id.clone()).collect();
            let wanted = |id: &str| match query.split('&').find_map(|part| part.strip_prefix("Ids=")) {
                Some(ids) => ids.replace("%2C", ",").split(',').any(|known| known == id),
                None => query.contains("ParentId=aaaa"),
            };
            let found: Vec<Value> = ids.iter().filter(|id| wanted(id)).map(|id| item(&world, id)).collect();
            ok(json!({ "TotalRecordCount": found.len(), "Items": found }))
        }
        ("GET", ["Shows", show, "Episodes"]) => ok(json!({ "Items": [
            { "SeasonId": format!("{show}1"), "LocationType": "FileSystem", "ProviderIds": { "Shoko Series": "101" } }] })),
        ("GET", ["Items", id, "Images", kind]) => {
            let picture = match *kind {
                "Primary" => world.posters.iter().find(|(known, _)| known == id).and_then(|(_, picture)| picture.clone()),
                _ if *id == "a0" => world.backdrops.first().cloned(),
                _ => None,
            };
            match picture {
                Some(bytes) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
        ("POST", ["Items", id, "Images", kind]) => {
            if world.broken.as_deref() == Some(*id) {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            assert_eq!(headers["content-type"], "image/jpeg");
            let bytes = base64::engine::general_purpose::STANDARD.decode(&body).expect("base64 text");
            match *kind {
                "Primary" => world.posters.iter_mut().find(|(known, _)| known == id).unwrap().1 = Some(bytes),
                _ if *id == "a0" => world.backdrops.push(bytes),
                _ => {}
            }
            StatusCode::NO_CONTENT.into_response()
        }
        ("POST", ["Items", "a0", "Images", "Backdrop", index, "Index"]) => {
            let other: usize = query.strip_prefix("newIndex=").unwrap().parse().unwrap();
            world.backdrops.swap(index.parse().unwrap(), other);
            StatusCode::NO_CONTENT.into_response()
        }
        ("DELETE", ["Items", id, "Images", kind, index]) => {
            match *kind {
                "Primary" => world.posters.iter_mut().find(|(known, _)| known == id).unwrap().1 = None,
                _ if *id == "a0" => drop(world.backdrops.remove(index.parse().unwrap())),
                _ => {}
            }
            StatusCode::NO_CONTENT.into_response()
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
    /// One anime in two libraries: a show with a season in each, all four with the same entry.
    async fn new(links: Vec<Link>) -> Self {
        let posters = [("a0", "show"), ("a01", "season"), ("b0", "show again")];
        let mut posters: Vec<(String, Option<Vec<u8>>)> = posters.iter().map(|(id, name)| (id.to_string(), Some(jpeg(name)))).collect();
        posters.push(("b01".into(), None));
        let world: Shared = Arc::new(Mutex::new(World {
            next_link: 10,
            links,
            held: vec![(OLD.into(), jpeg("old")), (NEW.into(), jpeg("new"))],
            posters,
            backdrops: vec![jpeg("first"), jpeg("second one")],
            seasons: vec![2, 2, 2],
            ..Default::default()
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new().fallback(answer).with_state(world.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let mut state = common::state().await;
        let site = |name: &str| format!("{address}/sites/{name}/").parse().unwrap();
        state.artwork_sources = sonoko_api::SourcesState::new(sonoko_artwork::Sites {
            tmdb: site("tmdb"),
            tmdb_images: site("images"),
            fanart: site("fanart"),
            mediux: site("mediux"),
            mediux_images: site("images"),
            tvdb: site("tvdb"),
        });
        let mut tx = state.store.begin().await.unwrap();
        let row = AnimeRow {
            aid: 1,
            kind: "tv_series".into(),
            main_title: "Anime 1".into(),
            eps_regular: Some(1),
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

    async fn choose(&self, item: &str, slot: &str, uid: &str) -> common::Answer {
        self.call("PUT", "series/{id}/artwork/choice", Some(json!({ "itemId": item, "slot": slot, "uid": uid }))).await
    }

    async fn upload(&self, bytes: &[u8]) -> (StatusCode, Value) {
        let mut body =
            b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"p.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n".to_vec();
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n--x--\r\n");
        let request = Request::post(format!("/api/v3/series/{}/artwork/upload?itemId=a0&slot=primary", self.id))
            .header("X-Api-Key", KEY)
            .header("content-type", "multipart/form-data; boundary=x")
            .body(Body::from(body))
            .unwrap();
        let response = sonoko_api::router(self.state.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    fn links(&self) -> Vec<Link> {
        self.world.lock().unwrap().links.clone()
    }

    fn posters(&self) -> Vec<Option<Vec<u8>>> {
        self.world.lock().unwrap().posters.iter().map(|(_, picture)| picture.clone()).collect()
    }

    fn writes(&self) -> usize {
        self.world.lock().unwrap().writes.len()
    }
}

fn link(id: i64, uid: &str, preferred: bool) -> Link {
    Link { id, uid: uid.into(), preferred, desired: preferred }
}

#[tokio::test]
async fn a_choice_reaches_every_library_and_undo_puts_everything_back() {
    let set = Set::new(vec![link(1, OLD, true), link(2, NEW, false)]).await;
    let (links, posters) = (set.links(), set.posters());

    let offered = set.call("GET", "series/{id}/artwork/candidates?itemId=a01&slot=primary", None).await.body;
    let offered: Vec<(&str, bool)> =
        offered.as_array().unwrap().iter().map(|image| (image["uid"].as_str().unwrap(), image["preferred"].as_bool().unwrap())).collect();
    assert_eq!(offered, [(OLD, true), (NEW, false), (REMOTE, false)]);

    let made = set.choose("a01", "primary", NEW).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(made.body["failed"], json!([]));
    assert_eq!(set.posters(), vec![Some(jpeg("new")); 4], "the show and season, in both libraries");
    assert_eq!(set.links().iter().find(|link| link.preferred).unwrap().uid, NEW);
    let change = &made.body["changes"][0];
    assert_eq!((change["state"].as_str(), change["canUndo"].as_bool()), (Some("applied"), Some(true)));
    assert!(made.body["images"]["b01"]["primary"][0]["url"].as_str().unwrap().starts_with("/MediaCover/jellyfin/b01/"));

    let undone = set.call("POST", &format!("artwork/changes/{}/undo", change["id"]), None).await;
    assert_eq!((undone.status, undone.body["failed"].clone()), (StatusCode::OK, json!([])), "{}", undone.body);
    assert_eq!(set.posters(), posters, "each its own, and none where there was none");
    assert_eq!(set.links(), links, "Shoko as it was, down to the flags");
    let again = set.call("POST", &format!("artwork/changes/{}/undo", change["id"]), None).await;
    assert_eq!(again.status, StatusCode::CONFLICT);

    let history = set.call("GET", "history/series?seriesId={id}", None).await.body;
    let events: Vec<&str> = history.as_array().unwrap().iter().filter_map(|row| row["sonokoEvent"].as_str()).collect();
    assert_eq!(events[..2], ["artworkUndone", "artworkChanged"]);
}

#[tokio::test]
async fn undo_removes_a_link_the_choice_made() {
    let set = Set::new(vec![]).await;
    let made = set.choose("a0", "primary", REMOTE).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(set.posters()[0], Some(jpeg("remote")), "downloaded by Shoko first");
    assert_eq!(set.links().len(), 1);
    set.call("POST", &format!("artwork/changes/{}/undo", made.body["changes"][0]["id"]), None).await;
    assert_eq!(set.links(), []);
}

#[tokio::test]
async fn an_upload_is_chosen_and_kept() {
    let set = Set::new(vec![link(1, OLD, true)]).await;
    let (status, body) = set.upload(&jpeg("mine")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(set.posters()[3], Some(jpeg("mine")));
    assert_eq!(body["changes"][0]["source"], "User");
    let kept: Option<Vec<u8>> = sqlx_data(&set.state).await;
    assert_eq!(kept, Some(jpeg("mine")), "in the database, so backups carry it");

    let writes = set.writes();
    let (status, body) = set.upload(b"<svg onload=alert(1)>").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"].as_str().unwrap().contains("JPEG"), "{body}");
    assert_eq!(set.writes(), writes);
}

async fn sqlx_data(state: &AppState) -> Option<Vec<u8>> {
    sqlx::query_scalar("SELECT data FROM artwork_change ORDER BY id DESC LIMIT 1").fetch_one(state.store.pool()).await.unwrap()
}

#[tokio::test]
async fn a_backdrop_takes_the_first_ones_place() {
    let set = Set::new(vec![]).await;
    let made = set.choose("a0", "backdrop", NEW).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(set.world.lock().unwrap().backdrops, [jpeg("new"), jpeg("second one")]);
    let went: Vec<&str> = made.body["changes"][0]["items"].as_array().unwrap().iter().map(|item| item["id"].as_str().unwrap()).collect();
    assert_eq!(went, ["a0", "b0"], "not the seasons: Jellyfin keeps no backdrop for them");
    assert_eq!(set.choose("a01", "backdrop", NEW).await.status, StatusCode::BAD_REQUEST);
    set.call("POST", &format!("artwork/changes/{}/undo", made.body["changes"][0]["id"]), None).await;
    assert_eq!(set.world.lock().unwrap().backdrops, [jpeg("first"), jpeg("second one")]);
}

#[tokio::test]
async fn only_the_newest_change_is_undone_and_nothing_made_since_is_lost() {
    let set = Set::new(vec![link(1, OLD, true), link(2, NEW, false)]).await;
    let first = set.choose("a0", "primary", NEW).await.body["changes"][0]["id"].clone();
    let second = set.choose("a0", "primary", REMOTE).await.body["changes"][0]["id"].clone();
    let writes = set.writes();
    assert_eq!(set.call("POST", &format!("artwork/changes/{first}/undo"), None).await.status, StatusCode::CONFLICT);
    // Chosen in Shoko itself since.
    set.world.lock().unwrap().links.iter_mut().for_each(|link| link.preferred = link.uid == OLD);
    let undo = set.call("POST", &format!("artwork/changes/{second}/undo"), None).await;
    assert_eq!(undo.status, StatusCode::CONFLICT, "{}", undo.body);
    assert_eq!(set.writes(), writes, "nothing was changed");
    // And back: then both go, newest first.
    set.world.lock().unwrap().links.iter_mut().for_each(|link| link.preferred = link.uid == REMOTE);
    for id in [second, first] {
        assert_eq!(set.call("POST", &format!("artwork/changes/{id}/undo"), None).await.status, StatusCode::OK);
    }
    assert_eq!(
        set.links(),
        [link(1, OLD, true), link(2, NEW, false)].map(|mut link| {
            link.desired = link.uid == OLD;
            link
        })
    );
    assert_eq!(set.posters()[0], Some(jpeg("show")));
}

#[tokio::test]
async fn a_key_that_isnt_an_administrators_changes_nothing() {
    let set = Set::new(vec![]).await;
    set.world.lock().unwrap().refuse = true;
    let refused = set.choose("a0", "primary", NEW).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(refused.body["message"].as_str().unwrap().contains("administrator"), "{}", refused.body);
    assert_eq!(set.writes(), 0);
    let page = set.call("GET", "series/{id}/artwork", None).await.body;
    assert_eq!(page["changes"], json!([]), "a change that never was isn't listed");
}

#[tokio::test]
async fn an_item_jellyfin_refuses_is_named() {
    let set = Set::new(vec![]).await;
    set.world.lock().unwrap().broken = Some("b0".into());
    let made = set.choose("a0", "primary", NEW).await;
    assert_eq!(made.status, StatusCode::OK, "the choice stands: Shokofin brings it at the next refresh");
    assert_eq!(made.body["failed"][0]["id"], "b0");
    assert_eq!(set.posters()[3], Some(jpeg("new")), "the rest got it");
}

#[tokio::test]
async fn bad_requests_change_nothing() {
    let set = Set::new(vec![]).await;
    assert_eq!(set.choose("zz", "primary", NEW).await.status, StatusCode::NOT_FOUND);
    assert_eq!(set.choose("a0", "primary", "../../Series").await.status, StatusCode::BAD_REQUEST);
    assert_eq!(set.choose("a0", "primary", UPLOADED).await.status, StatusCode::BAD_REQUEST, "not offered for this entry");
    assert_eq!(set.call("POST", "artwork/changes/99/undo", None).await.status, StatusCode::NOT_FOUND);
    assert_eq!(set.writes(), 0);
}

impl Set {
    async fn own(&self, item: &str, uid: &str) -> common::Answer {
        self.call("PUT", "series/{id}/artwork/choice", Some(json!({ "itemId": item, "slot": "primary", "uid": uid, "own": true }))).await
    }

    fn poster(&self, id: &str) -> Option<Vec<u8>> {
        self.world.lock().unwrap().posters.iter().find(|(known, _)| known == id).unwrap().1.clone()
    }

    fn lose(&self, id: &str) {
        self.world.lock().unwrap().posters.iter_mut().find(|(known, _)| known == id).unwrap().1 = Some(jpeg("something else"));
    }

    /// Runs the check by hand, and answers its summary.
    async fn check(&self) -> String {
        let started = self.call("POST", "command", Some(json!({ "name": "CheckArtwork" }))).await;
        let done = common::finished_command(&self.state, started.body["id"].as_i64().unwrap()).await;
        assert_eq!(done["status"], "completed", "{done}");
        done["message"].as_str().unwrap().to_string()
    }

    async fn health(&self) -> Vec<String> {
        let health = self.call("GET", "health", None).await.body;
        let ours = health.as_array().unwrap().iter().filter(|finding| finding["source"] == "Artwork");
        ours.map(|finding| finding["message"].as_str().unwrap().to_string()).collect()
    }
}

#[tokio::test]
async fn a_show_has_a_picture_of_its_own() {
    let set = Set::new(vec![link(1, OLD, true)]).await;
    let made = set.own("a0", NEW).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(set.posters(), [Some(jpeg("new")), Some(jpeg("season")), Some(jpeg("new")), None], "the show in both libraries, no season");
    assert!(set.world.lock().unwrap().writes.iter().all(|write| write.starts_with("POST /Items/")), "Shoko isn't told");
    assert_eq!(made.body["own"]["b0"]["primary"]["state"], "kept");
    assert_eq!(made.body["own"]["a01"], json!({}));

    // The shared picture changes around it, and not through it.
    assert_eq!(set.choose("a0", "primary", REMOTE).await.status, StatusCode::BAD_REQUEST);
    let shared = set.choose("a01", "primary", REMOTE).await;
    assert_eq!(set.posters(), [Some(jpeg("new")), Some(jpeg("remote")), Some(jpeg("new")), Some(jpeg("remote"))]);

    // Undo gives it the picture the seasons have now, not the one it had then.
    let undone = set.call("POST", &format!("artwork/changes/{}/undo", made.body["changes"][0]["id"]), None).await;
    assert_eq!(undone.status, StatusCode::OK, "{}", undone.body);
    assert_eq!(set.poster("a0"), Some(jpeg("remote")));
    assert_eq!(undone.body["own"]["a0"], json!({}));
    set.call("POST", &format!("artwork/changes/{}/undo", shared.body["changes"][0]["id"]), None).await;
    assert_eq!(set.poster("a01"), Some(jpeg("season")));
}

#[tokio::test]
async fn undoing_the_shared_picture_leaves_an_own_one() {
    let set = Set::new(vec![]).await;
    let shared = set.choose("a0", "primary", NEW).await;
    set.own("a0", OLD).await;
    let undone = set.call("POST", &format!("artwork/changes/{}/undo", shared.body["changes"][0]["id"]), None).await;
    assert_eq!(undone.status, StatusCode::OK, "{}", undone.body);
    assert_eq!((set.poster("a0"), set.poster("a01")), (Some(jpeg("old")), Some(jpeg("season"))));
}

#[tokio::test]
async fn own_pictures_step_back_one_by_one_or_all_at_once() {
    let set = Set::new(vec![]).await;
    set.own("a0", OLD).await;
    let second = set.own("a0", NEW).await.body["changes"][0]["id"].clone();
    set.call("POST", &format!("artwork/changes/{second}/undo"), None).await;
    assert_eq!(set.poster("a0"), Some(jpeg("old")), "the one before stands again");
    assert_eq!(set.check().await, "All chosen artwork is in place");
    set.own("a0", NEW).await;
    let shared = set.call("DELETE", "series/{id}/artwork/choice?itemId=a0&slot=primary", None).await;
    assert_eq!(shared.status, StatusCode::OK, "{}", shared.body);
    assert_eq!(set.poster("a0"), Some(jpeg("season")));
    set.lose("a0");
    assert_eq!(set.check().await, "No artwork was chosen, so there is nothing to keep");
}

#[tokio::test]
async fn a_lost_picture_is_put_back_once_a_day_and_new_items_get_it() {
    let set = Set::new(vec![]).await;
    set.own("a0", NEW).await;
    let writes = set.writes();
    assert_eq!(set.check().await, "All chosen artwork is in place");
    assert_eq!(set.writes(), writes);

    set.lose("a0");
    set.world.lock().unwrap().scanning = true;
    assert!(set.check().await.contains("is scanning"));
    assert_eq!(set.writes(), writes);
    set.world.lock().unwrap().scanning = false;
    assert_eq!(set.check().await, "Put back the poster of Item a0");
    assert_eq!(set.poster("a0"), Some(jpeg("new")));
    assert_eq!(set.health().await, Vec::<String>::new());

    // Lost again at once: something else is at it.
    set.lose("a0");
    set.check().await;
    assert_eq!(set.poster("a0"), Some(jpeg("something else")));
    assert!(set.health().await[0].contains("twice within a day"), "{:?}", set.health().await);
    let page = set.call("GET", "series/{id}/artwork", None).await.body;
    assert_eq!(page["shows"][0]["own"]["primary"]["state"], "left");

    // A regrouping: new items in place of the old.
    {
        let mut world = set.world.lock().unwrap();
        world.posters[0] = ("c0".into(), Some(jpeg("season")));
        world.posters[1] = ("c01".into(), Some(jpeg("season")));
    }
    assert_eq!(set.check().await, "Put back the poster of Item c0");
    assert_eq!((set.poster("c0"), set.poster("c01")), (Some(jpeg("new")), Some(jpeg("season"))));
    assert_eq!(set.health().await, Vec::<String>::new());
}

#[tokio::test]
async fn a_file_beside_the_videos_is_named() {
    let set = Set::new(vec![]).await;
    set.world.lock().unwrap().beside = Some("/anime/Show/poster.jpg".into());
    let page = set.call("GET", "series/{id}/artwork", None).await.body;
    assert_eq!(page["shows"][0]["inTheWay"], json!({ "primary": "/anime/Show/poster.jpg" }));
    set.own("a0", NEW).await;
    set.lose("a0");
    let writes = set.writes();
    set.check().await;
    assert_eq!(set.writes(), writes, "it would only be lost again");
    assert!(set.health().await[0].starts_with("/anime/Show/poster.jpg is in the way"), "{:?}", set.health().await);
}

#[tokio::test]
async fn a_choice_follows_its_anime_when_its_franchise_goes() {
    let set = Set::new(vec![]).await;
    let made = set.own("a0", NEW).await.body["changes"][0]["id"].as_i64().unwrap();
    sqlx::query("DELETE FROM franchise").execute(set.state.store.pool()).await.unwrap();
    let kept = set.state.store.own_artwork().await.unwrap();
    assert_eq!((kept[0].id, kept[0].aid, kept[0].franchise_id), (made, Some(1), 0));
    set.lose("a0");
    set.check().await;
    assert_eq!(set.poster("a0"), Some(jpeg("new")));
}

impl Set {
    async fn sites_on(&self) {
        let keys = json!({ "tmdbToken": "tmdb-secret", "fanartKey": "fanart-secret", "mediux": true });
        let saved = self.call("PUT", "settings/artwork", Some(keys)).await;
        assert_eq!((saved.body["tmdbToken"].as_str(), saved.body["fanartKey"].as_str()), (Some("********"), Some("********")));
    }

    async fn sources(&self) -> Value {
        let found = self.call("GET", "series/{id}/artwork/sources?itemId=a0&slot=primary", None).await;
        assert_eq!(found.status, StatusCode::OK, "{}", found.body);
        found.body
    }

    async fn take(&self, source: &str, id: &str, own: bool) -> common::Answer {
        let body = json!({ "itemId": "a0", "slot": "primary", "own": own, "remote": { "source": source, "id": id } });
        self.call("PUT", "series/{id}/artwork/choice", Some(body)).await
    }
}

fn ids(site: &Value) -> Vec<&str> {
    site["images"].as_array().unwrap().iter().map(|image| image["id"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn the_sites_are_off_until_turned_on() {
    let set = Set::new(vec![]).await;
    let found = set.sources().await;
    assert!(found["sources"].as_array().unwrap().iter().all(|site| site["state"] == "off"));
    assert_eq!(set.take("mediux", "x", false).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(set.world.lock().unwrap().asked, Vec::<String>::new());
}

#[tokio::test]
async fn every_site_offers_pictures_for_a_matched_anime() {
    let set = Set::new(vec![]).await;
    set.sites_on().await;
    let found = set.sources().await;
    let season = &found["season"];
    assert_eq!((season["number"].as_i64(), season["certain"].as_bool(), season["agreement"].as_f64()), (Some(2), Some(true), Some(100.0)));
    assert_eq!(ids(&found["sources"][0]), ["seasonTwo.jpg", "posterOne.jpg", "posterTwo.jpg"], "the season's first");
    assert_eq!(ids(&found["sources"][1]), ["112", "101"], "season 2's and the show's, not season 1's");
    // A site that asks for a pause is named, isn't asked again, and doesn't take the others with it.
    assert_eq!(found["sources"][2]["state"], "failed");
    assert!(found["sources"][2]["message"].as_str().unwrap().contains("MediUX asks Sonoko to wait"));
    let asked = set.world.lock().unwrap().asked.len();
    set.sources().await;
    assert_eq!(set.world.lock().unwrap().asked.len(), asked, "kept, or paused");

    let url = found["sources"][0]["images"][0]["url"].as_str().unwrap();
    let seen = api(&set.state, "GET", &format!("{url}?apikey={KEY}"), None).await;
    assert_eq!(seen.status, StatusCode::OK);
    assert_eq!(set.world.lock().unwrap().asked.last().unwrap(), "images/w342/seasonTwo.jpg");
}

#[tokio::test]
async fn a_picture_from_a_site_goes_through_shoko() {
    let set = Set::new(vec![]).await;
    set.sites_on().await;
    let made = set.take("tmdb", "seasonTwo.jpg", false).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(set.posters(), vec![Some(jpeg("seasonTwo.jpg")); 4]);
    assert_eq!(set.links().iter().find(|link| link.preferred).unwrap().uid, UPLOADED);
    assert_eq!(made.body["changes"][0]["source"], "TMDB");
    // Only what the site offers for this item, so no address or stray ID gets in.
    let writes = set.writes();
    for (source, id) in [("tmdb", "../../secret.jpg"), ("fanart", "111"), ("elsewhere", "1")] {
        assert_eq!(set.take(source, id, false).await.status, StatusCode::BAD_REQUEST, "{source} {id}");
    }
    assert_eq!(set.writes(), writes);
    // For the show alone it stays out of Shoko.
    let own = set.take("tmdb", "posterOne.jpg", true).await;
    assert_eq!(own.status, StatusCode::OK, "{}", own.body);
    assert_eq!((set.poster("a0"), set.poster("a01")), (Some(jpeg("posterOne.jpg")), Some(jpeg("seasonTwo.jpg"))));
}

#[tokio::test]
async fn an_uncertain_season_is_said_and_can_be_set() {
    let set = Set::new(vec![]).await;
    set.sites_on().await;
    set.world.lock().unwrap().seasons = vec![1, 2];
    let writes = set.writes();
    let found = set.sources().await;
    assert_eq!((found["season"]["number"].as_i64(), found["season"]["certain"].as_bool()), (Some(1), Some(false)));
    assert_eq!(set.writes(), writes, "looking changes nothing");

    assert_eq!(set.call("PUT", "artwork/season/1", Some(json!({ "number": 9 }))).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(set.call("PUT", "artwork/season/1", Some(json!({ "number": 2 }))).await.status, StatusCode::OK);
    let season = set.sources().await["season"].clone();
    assert_eq!((season["number"].as_i64(), season["certain"].as_bool(), season["byHand"].as_bool()), (Some(2), Some(true), Some(true)));
    set.call("PUT", "artwork/season/1", Some(json!({ "number": null }))).await;
    assert_eq!(set.sources().await["season"]["number"], 1);

    // Linked to nothing: nothing to ask for.
    set.world.lock().unwrap().seasons = vec![];
    let none = set.sources().await;
    assert_eq!((none["matched"].as_bool(), none["season"].clone()), (Some(false), Value::Null));
}

#[tokio::test]
async fn tvdb_offers_banners_by_the_id_shoko_or_tmdb_has() {
    for no_tvdb in [false, true] {
        let set = Set::new(vec![]).await;
        set.world.lock().unwrap().no_tvdb = no_tvdb;
        let saved = set.call("PUT", "settings/artwork", Some(json!({ "tvdbKey": "tvdb-secret", "tvdbPin": "1234" }))).await;
        assert_eq!((saved.body["tvdbKey"].as_str(), saved.body["tvdbPin"].as_str()), (Some("********"), Some("********")));
        let banners = async || set.call("GET", "series/{id}/artwork/sources?itemId=a0&slot=banner", None).await.body["sources"][3].clone();
        let found = banners().await;
        assert_eq!(found["name"], "TheTVDB");
        assert_eq!(ids(&found), if no_tvdb { vec![] } else { vec!["7002", "7001"] });
        if no_tvdb {
            // TMDB can say, once it has a token.
            set.sites_on().await;
            assert_eq!(set.call("POST", "artwork/sources/test", None).await.status, StatusCode::OK);
            assert_eq!(ids(&banners().await), ["7002", "7001"]);
        }
    }
}

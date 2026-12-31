//! Franchise collections against a small Jellyfin that keeps its collections as the real one does.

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
use sonoko_store::{AnimeRow, RelationRow};

#[derive(Clone, Default)]
struct BoxSet {
    item: Value,
    inside: Vec<String>,
}

struct World {
    /// Shows and films: (ID, type, Shoko series).
    items: Vec<(&'static str, &'static str, i64)>,
    sets: BTreeMap<String, BoxSet>,
    pictures: BTreeMap<(String, String), Vec<u8>>,
    writes: Vec<String>,
    made: usize,
    shokofin: &'static str,
    scanning: bool,
}

type Shared = Arc<Mutex<World>>;

fn tag(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn with_tags(world: &World, id: &str, mut item: Value) -> Value {
    let picture = |kind: &str| world.pictures.get(&(id.to_string(), kind.to_string())).map(|bytes| tag(bytes));
    item["ImageTags"] = picture("Primary").map_or(json!({}), |tag| json!({ "Primary": tag }));
    item["BackdropImageTags"] = json!(picture("Backdrop").into_iter().collect::<Vec<_>>());
    item
}

fn media(world: &World, (id, kind, series): &(&str, &str, i64)) -> Value {
    let label = if *kind == "Movie" {
        json!({ "Shoko Episode": (series * 10).to_string() })
    } else {
        json!({ "Custom": format!("shoko://series/{series}") })
    };
    let mut ids = label;
    ids["Shoko Series"] = json!(series.to_string());
    with_tags(world, id, json!({ "Id": id, "Name": format!("Item {id}"), "Type": kind, "ProviderIds": ids }))
}

async fn answer(State(world): State<Shared>, method: Method, uri: Uri, body: Bytes) -> Response {
    let mut world = world.lock().unwrap();
    let path = uri.path().to_string();
    let query: BTreeMap<String, String> = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes()).into_owned().collect();
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let ok = |value: Value| axum::Json(value).into_response();
    let done = || StatusCode::NO_CONTENT.into_response();
    let ids = || query["ids"].split(',').map(str::to_string).collect::<Vec<_>>();
    if method != Method::GET {
        world.writes.push(format!("{method} {path}"));
    }
    let has_user = query.get("userId").is_some_and(|user| user == "abcd");
    match (method.as_str(), parts.as_slice()) {
        ("GET", ["Users"]) => ok(json!([{ "Id": "abcd", "Policy": { "IsAdministrator": true } }])),
        // An API key is no user.
        ("GET", ["Items", _]) if !has_user => StatusCode::BAD_REQUEST.into_response(),
        ("GET", ["System", "Info"]) => ok(json!({ "ServerName": "Media", "Version": "12.4.0" })),
        ("GET", ["System", "Configuration"]) => {
            ok(json!({ "EnableGroupingMoviesIntoCollections": true, "EnableGroupingShowsIntoCollections": false }))
        }
        ("GET", ["Plugins", ..]) => ok(json!({ "DefaultLibraryStructure": "AniDB_Anime", "CollectionGrouping": world.shokofin })),
        ("GET", ["ScheduledTasks"]) => ok(json!([{ "Key": "RefreshLibrary", "State": if world.scanning { "Running" } else { "Idle" } }])),
        ("GET", ["Library", "VirtualFolders"]) => {
            let options = json!({ "TypeOptions": [{ "MetadataFetchers": ["Shoko"] }] });
            ok(json!([{ "Name": "Anime", "ItemId": "aaaa", "Locations": [], "LibraryOptions": options }]))
        }
        ("GET", ["Items"]) => {
            let found: Vec<Value> = if let Some(ids) = query.get("Ids") {
                ids.split(',').filter_map(|id| Some(with_tags(&world, id, world.sets.get(id)?.item.clone()))).collect()
            } else if query.get("IncludeItemTypes").is_some_and(|types| types == "BoxSet") {
                world.sets.iter().map(|(id, set)| with_tags(&world, id, set.item.clone())).collect()
            } else if let Some(set) = query.get("ParentId").and_then(|id| world.sets.get(id)) {
                assert_eq!(query["CollapseBoxSetItems"], "false");
                set.inside.iter().filter(|_| has_user).map(|id| json!({ "Id": id })).collect()
            } else {
                assert_eq!(query["CollapseBoxSetItems"], "false");
                world.items.iter().map(|item| media(&world, item)).collect()
            };
            ok(json!({ "TotalRecordCount": found.len(), "Items": found }))
        }
        ("POST", ["Collections"]) => {
            assert_eq!(query["isLocked"], "true");
            world.made += 1;
            let id = format!("cc{}", world.made);
            let name = &query["name"];
            let item = json!({ "Id": id, "Name": name, "Type": "BoxSet", "LockData": true, "Overview": "kept",
                               "Path": format!("/config/data/collections/{name} [boxset]"), "ProviderIds": {} });
            world.sets.insert(id.clone(), BoxSet { item, inside: vec![] });
            ok(json!({ "Id": id }))
        }
        (verb, ["Collections", id, "Items"]) => {
            let set = world.sets.get_mut(*id).unwrap();
            for one in ids() {
                set.inside.retain(|inside| *inside != one);
                if verb == "POST" {
                    set.inside.push(one);
                }
            }
            done()
        }
        ("GET", ["Items", id]) => match world.sets.get(*id) {
            Some(set) => ok(set.item.clone()),
            None => ok(json!({ "Id": id, "Type": "Series" })),
        },
        ("POST", ["Items", id]) => {
            let sent: Value = serde_json::from_slice(&body).unwrap();
            let set = world.sets.get_mut(*id).expect("only collections are changed");
            assert_eq!((&sent["LockData"], &sent["Overview"]), (&json!(true), &json!("kept")), "the rest goes back as it was");
            set.item = sent;
            // On the real one an update can lose what is in it.
            set.inside.clear();
            done()
        }
        ("DELETE", ["Items", id]) => {
            world.sets.remove(*id).expect("only collections are deleted");
            done()
        }
        (verb, ["Items", id, "Images", kind, ..]) => {
            let key = (id.to_string(), kind.to_string());
            match verb {
                "GET" => match world.pictures.get(&key) {
                    Some(bytes) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes.clone()).into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                },
                "POST" => {
                    // One of each is enough here: a later backdrop stands for the swap that follows.
                    if !path.ends_with("/Index") {
                        world.pictures.insert(key, base64::engine::general_purpose::STANDARD.decode(&body).unwrap());
                    }
                    done()
                }
                _ => done(),
            }
        }
        other => panic!("not expected: {other:?} {query:?}"),
    }
}

struct Set {
    state: AppState,
    world: Shared,
}

impl Set {
    /// Franchises: anime 1, 2 and 3 (a film, in two libraries); anime 4 alone; anime 5 and 6. Each has Shoko series
    /// 100 more.
    async fn new() -> Self {
        let items = vec![
            ("a1", "Series", 101),
            ("a2", "Series", 102),
            ("a3", "Movie", 103),
            ("b3", "Movie", 103),
            ("a4", "Series", 104),
            ("a5", "Series", 105),
        ];
        let world =
            World { items, sets: BTreeMap::new(), pictures: BTreeMap::new(), writes: vec![], made: 0, shokofin: "None", scanning: false };
        let world: Shared = Arc::new(Mutex::new(world));
        for (id, kind, bytes) in [("a1", "Primary", "one"), ("a1", "Backdrop", "wide"), ("a2", "Primary", "two")] {
            world.lock().unwrap().pictures.insert((id.into(), kind.into()), bytes.into());
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new().fallback(answer).with_state(world.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = common::state().await;
        let mut tx = state.store.begin().await.unwrap();
        for aid in 1..=6 {
            let row = AnimeRow {
                aid,
                kind: if aid == 3 { "movie" } else { "tv_series" }.into(),
                main_title: format!("Anime {aid}"),
                eps_regular: Some(12),
                start_date: Some(format!("201{aid}-01-01")),
                end_date: None,
                restricted: false,
                description: None,
                poster_url: None,
                shoko_series_id: Some(100 + aid),
                titles: vec![],
            };
            sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
        }
        for (aid, related_aid) in [(1, 2), (1, 3), (5, 6)] {
            for (aid, related_aid, kind) in [(aid, related_aid, "sequel"), (related_aid, aid, "prequel")] {
                sonoko_store::upsert_relation(&mut tx, &RelationRow { aid, related_aid, kind: kind.into() }).await.unwrap();
            }
        }
        tx.commit().await.unwrap();
        state.library.recompute_all().await.unwrap();
        api(&state, "PUT", "/api/v3/settings/jellyfin", Some(json!({ "url": address, "apiKey": "jf-key" }))).await;
        Self { state, world }
    }

    async fn on(self) -> Self {
        assert_eq!(api(&self.state, "PUT", "/api/v3/settings/collections", Some(json!({ "enabled": true }))).await.status, 200);
        self
    }

    async fn sync(&self, body: Value) -> (String, String) {
        let mut command = json!({ "name": "SyncFranchiseCollections" });
        body.as_object().unwrap().iter().for_each(|(key, value)| command[key] = value.clone());
        let id = api(&self.state, "POST", "/api/v3/command", Some(command)).await.body["id"].as_i64().unwrap();
        let done = common::finished_command(&self.state, id).await;
        (done["status"].as_str().unwrap().into(), done["message"].as_str().unwrap_or_default().into())
    }

    async fn preview(&self) -> Value {
        let found = api(&self.state, "GET", "/api/v3/jellyfin/collections", None).await;
        assert_eq!(found.status, 200, "{}", found.body);
        found.body
    }

    /// The collections as (name, what is in them).
    fn sets(&self) -> Vec<(String, Vec<String>)> {
        let world = self.world.lock().unwrap();
        let inside = |set: &BoxSet| {
            let mut inside = set.inside.clone();
            inside.sort();
            inside
        };
        world.sets.values().map(|set| (set.item["Name"].as_str().unwrap().to_string(), inside(set))).collect()
    }

    fn writes(&self) -> Vec<String> {
        std::mem::take(&mut self.world.lock().unwrap().writes)
    }

    fn picture(&self, id: &str, kind: &str) -> Option<Vec<u8>> {
        self.world.lock().unwrap().pictures.get(&(id.into(), kind.into())).cloned()
    }

    fn set_picture(&self, id: &str, kind: &str, bytes: &str) {
        self.world.lock().unwrap().pictures.insert((id.into(), kind.into()), bytes.into());
    }

    async fn franchise(&self, aid: i64) -> i64 {
        self.state.store.franchise_of(aid).await.unwrap().unwrap()
    }
}

fn one(name: &str, inside: &[&str]) -> (String, Vec<String>) {
    (name.into(), inside.iter().map(|id| id.to_string()).collect())
}

#[tokio::test]
async fn a_franchise_with_several_shows_and_films_becomes_a_collection() {
    let set = Set::new().await;
    assert!(set.sync(json!({})).await.1.contains("are off"));
    let shown = set.preview().await;
    assert_eq!(
        shown["create"],
        json!([{ "seriesId": set.franchise(1).await, "title": "Anime 1", "add": ["Item a1", "Item a2", "Item a3", "Item b3"] }])
    );
    let setup =
        json!({ "groupsMovies": true, "groupsShows": false, "structure": "AniDB_Anime", "shokofinCollections": "None", "blocked": false });
    assert_eq!((&shown["setup"], &shown["update"], &shown["delete"], &shown["taken"]), (&setup, &json!([]), &json!([]), &json!([])));
    assert_eq!(set.writes(), [] as [&str; 0], "nothing is changed by looking, or while it is off");

    let set = set.on().await;
    // Not for anime 4, alone in its franchise, nor for 5, whose sequel isn't in Jellyfin.
    assert_eq!(set.sync(json!({})).await, ("completed".into(), "1 collections created, 0 updated, 0 deleted, 1 in all".into()));
    assert_eq!(set.sets(), [one("Anime 1", &["a1", "a2", "a3", "b3"])]);
    assert_eq!(set.world.lock().unwrap().sets["cc1"].item["ProviderIds"], json!({ "SonokoFranchise": "1" }));
    assert_eq!((set.picture("cc1", "Primary"), set.picture("cc1", "Backdrop")), (Some("one".into()), Some("wide".into())));
    set.writes();
    set.sync(json!({})).await;
    assert_eq!(set.writes(), [] as [&str; 0], "nothing to do");
    assert_eq!((set.preview().await["count"].clone(), set.preview().await["create"].clone()), (json!(1), json!([])));
}

#[tokio::test]
async fn it_follows_the_franchise_and_leaves_what_the_user_did() {
    let set = Set::new().await.on().await;
    set.sync(json!({})).await;
    // The user adds a show, and gives the collection a poster. Then anime 2 goes to another franchise, and Jellyfin
    // makes the first show anew, with other pictures.
    {
        let mut world = set.world.lock().unwrap();
        world.sets.get_mut("cc1").unwrap().inside = ["a2", "a3", "b3", "a4"].map(String::from).to_vec();
        world.items[0].0 = "d1";
    }
    set.set_picture("cc1", "Primary", "the user's");
    set.set_picture("d1", "Primary", "newer");
    set.set_picture("d1", "Backdrop", "newer wide");
    let first = set.franchise(1).await;
    set.state.library.move_anime(2, set.franchise(4).await).await.unwrap();
    let edited = sonoko_store::FranchiseEdit { title_override: Some(Some("Renamed: One".into())), ..Default::default() };
    set.state.library.edit(first, edited).await.unwrap();
    let shown = set.preview().await;
    assert_eq!(
        shown["update"],
        json!([{ "seriesId": first, "title": "Anime 1", "newTitle": "Renamed: One", "add": ["Item d1"], "remove": ["Item a2"] }])
    );
    assert_eq!(set.sync(json!({})).await.1, "1 collections created, 1 updated, 0 deleted, 2 in all");
    let other = set.sets().into_iter().find(|(name, _)| name != "Renamed: One").unwrap();
    assert_eq!(other.1, ["a2", "a4"]);
    assert_eq!(set.sets()[0], one("Renamed: One", &["a3", "a4", "b3", "d1"]), "a4 is the user's doing");
    assert_eq!(set.picture("cc1", "Primary"), Some("the user's".into()));
    assert_eq!(set.picture("cc1", "Backdrop"), Some("newer wide".into()), "still Sonoko's, so it follows");

    // Named by the user since.
    set.world.lock().unwrap().sets.get_mut("cc1").unwrap().item["Name"] = json!("Mine");
    set.sync(json!({})).await;
    assert_eq!(set.sets()[0].0, "Mine");

    // One film left in the franchise is no collection.
    set.world.lock().unwrap().items.retain(|(id, _, _)| *id != "d1");
    assert_eq!(set.preview().await["delete"], json!(["Mine"]));
    set.sync(json!({})).await;
    assert_eq!(set.sets().len(), 1);
}

#[tokio::test]
async fn other_collections_are_never_touched() {
    let set = Set::new().await.on().await;
    let theirs = |id: &str, name: &str, ids: Value| {
        let item = json!({ "Id": id, "Name": name, "Type": "BoxSet", "Path": format!("/config/data/collections/{name} [boxset]"), "ProviderIds": ids });
        set.world.lock().unwrap().sets.insert(id.into(), BoxSet { item, inside: vec!["a1".into()] });
    };
    theirs("e1", "anime 1", json!({}));
    theirs("e2", "Shokofin's", json!({ "ShokoGroup": "7" }));
    let (_, message) = set.sync(json!({})).await;
    assert!(message.contains("Left out, as another collection has the name: Anime 1"), "{message}");
    assert_eq!(set.preview().await["taken"], json!(["Anime 1"]));
    set.world.lock().unwrap().sets.remove("e1");
    set.sync(json!({})).await;
    assert_eq!(set.sets().len(), 2);

    // Known by its mark when the database is another; and taken away on request, alone, whether it is on or off.
    set.state.store.forget_franchise_collection("cc1").await.unwrap();
    assert_eq!(set.sync(json!({})).await.1, "0 collections created, 0 updated, 0 deleted, 1 in all");
    api(&set.state, "PUT", "/api/v3/settings/collections", Some(json!({ "enabled": false }))).await;
    assert_eq!(set.sync(json!({ "remove": true })).await.1, "0 collections created, 0 updated, 1 deleted");
    assert_eq!(set.sets(), [one("Shokofin's", &["a1"])]);
    assert_eq!(set.state.store.franchise_collections().await.unwrap(), []);
}

#[tokio::test]
async fn it_waits_where_a_sync_would_go_wrong() {
    let set = Set::new().await.on().await;
    set.sync(json!({})).await;
    set.writes();
    set.world.lock().unwrap().shokofin = "Shared";
    let (status, message) = set.sync(json!({})).await;
    assert_eq!(status, "failed");
    assert!(message.contains("Do not create collections"), "{message}");
    assert_eq!(set.preview().await["setup"]["blocked"], true);
    // A library that answers with nothing isn't one without shows.
    set.world.lock().unwrap().shokofin = "Movies";
    let items = std::mem::take(&mut set.world.lock().unwrap().items);
    let (status, message) = set.sync(json!({})).await;
    assert_eq!((status.as_str(), message.contains("nothing was changed")), ("failed", true), "{message}");
    set.world.lock().unwrap().items = items;
    assert_eq!(set.writes(), [] as [&str; 0]);
}

#[tokio::test]
async fn only_a_collection_can_be_deleted() {
    let set = Set::new().await;
    let settings = api(&set.state, "GET", "/api/v3/settings/jellyfin", None).await.body;
    let client = sonoko_jellyfin::JellyfinClient::new(settings["url"].as_str().unwrap(), "jf-key").unwrap();
    assert!(client.delete_collection("a1").await.is_err());
    assert!(client.label_collection("a1", "x", "y", "z").await.is_err());
    assert_eq!(set.writes(), [] as [&str; 0]);
}

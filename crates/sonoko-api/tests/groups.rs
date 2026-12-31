//! Shoko group sync against a stand-in Shoko, in each direction: franchises drive groups, groups drive franchises, and
//! franchises place new series while groups win afterwards; and a round trip from one Shoko through a fresh Sonoko to a
//! fresh Shoko, against a stand-in that keeps its groups as Shoko does.

mod common;

use common::{api, finished_command};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_store::{AnimeRow, EpisodeRow, TitleRow};
use wiremock::matchers::{any, body_partial_json, method, path, path_regex, query_param};
use wiremock::{Mock, MockGuard, MockServer, Request, ResponseTemplate};

/// Anime in the mirror with one episode each; anime 1 and 2 are sequel and prequel.
async fn seed(state: &AppState, aids: &[i64]) {
    let mut tx = state.store.begin().await.unwrap();
    for aid in aids {
        let row = AnimeRow {
            aid: *aid,
            kind: "tv_series".into(),
            main_title: format!("Anime {aid}"),
            eps_regular: Some(1),
            start_date: Some(format!("20{:02}-01-01", 10 + aid)),
            end_date: Some(format!("20{:02}-03-01", 10 + aid)),
            restricted: false,
            description: None,
            poster_url: None,
            // Anime 9 is in Shoko but not collected in the mirror, so it gets no franchise of its own.
            shoko_series_id: (*aid != 9).then_some(100 + aid),
            titles: vec![TitleRow { kind: "main".into(), lang: "x-jat".into(), title: format!("Anime {aid}") }],
        };
        sonoko_store::upsert_anime(&mut tx, &row).await.unwrap();
        let episode = EpisodeRow {
            eid: aid * 10,
            aid: *aid,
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
}

async fn add_franchise(state: &AppState, aid: i64) -> i64 {
    let added = api(state, "POST", "/api/v3/series", Some(json!({ "aid": aid }))).await;
    assert_eq!(added.status, 201, "{}", added.body);
    added.body["id"].as_i64().unwrap()
}

/// Three franchises: anime 1 and 2; anime 3; anime 4. Anime 9 is in Shoko but in no franchise.
async fn library() -> (AppState, MockServer, [i64; 3]) {
    let shoko = MockServer::start().await;
    let state = common::state().await;
    seed(&state, &[1, 2, 3, 4, 9]).await;
    let franchises = [add_franchise(&state, 1).await, add_franchise(&state, 3).await, add_franchise(&state, 4).await];
    state
        .shoko
        .connect(
            Some(sonoko_shoko::ShokoSettings {
                base_url: shoko.uri().parse().unwrap(),
                auth: sonoko_shoko::ShokoAuth::ApiKey("shoko-key".into()),
                device: "sonoko".into(),
            }),
            false,
        )
        .unwrap();
    (state, shoko, franchises)
}

/// Shoko's series as `(series ID, AniDB anime, top-level group)`, and its groups as `(ID, name, custom name, main
/// series)`, served until the guards are dropped.
async fn shoko_has(shoko: &MockServer, series: &[(i64, i64, i64)], groups: &[(i64, &str, bool, i64)]) -> Vec<MockGuard> {
    let series: Vec<Value> = series
        .iter()
        .map(|(id, aid, group)| json!({ "Name": format!("Anime {aid}"), "IDs": { "ID": id, "ParentGroup": group, "TopLevelGroup": group, "AniDB": aid } }))
        .collect();
    let groups: Vec<Value> = groups
        .iter()
        .map(|(id, name, custom, main)| json!({ "Name": name, "HasCustomName": custom, "IDs": { "ID": id, "MainSeries": main } }))
        .collect();
    vec![
        Mock::given(method("GET"))
            .and(path("/api/v3/Series"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Total": series.len(), "List": series })))
            .mount_as_scoped(shoko)
            .await,
        Mock::given(method("GET"))
            .and(path("/api/v3/Group"))
            .and(query_param("topLevelOnly", "false"))
            .and(query_param("includeEmpty", "true"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Total": groups.len(), "List": groups })))
            .mount_as_scoped(shoko)
            .await,
        Mock::given(method("GET"))
            .and(path_regex(r"^/api/v3/Group/\d+/UserData$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "UserTags": [] })))
            .mount_as_scoped(shoko)
            .await,
        Mock::given(method("GET"))
            .and(path_regex(r"^/api/v3/Group/\d+/Images$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount_as_scoped(shoko)
            .await,
    ]
}

/// Shoko grouped anime 1 with anime 3 (another franchise), anime 2 alone, and anime 4 with anime 9 (no franchise).
async fn tangled(shoko: &MockServer) -> Vec<MockGuard> {
    shoko_has(
        shoko,
        &[(101, 1, 501), (103, 3, 501), (102, 2, 502), (104, 4, 503), (109, 9, 503)],
        &[(501, "Show One", false, 101), (502, "Show Two", false, 102), (503, "Mixed", false, 109)],
    )
    .await
}

async fn writes(shoko: &MockServer) -> Vec<(String, String, Value)> {
    shoko
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|request: &Request| request.method.as_str() != "GET")
        .map(|request| (request.method.to_string(), request.url.path().to_string(), serde_json::from_slice(&request.body).unwrap()))
        .collect()
}

async fn sync(state: &AppState) -> Value {
    let started = api(state, "POST", "/api/v3/command", Some(json!({ "name": "SyncShokoGroups" }))).await;
    let done = finished_command(state, started.body["id"].as_i64().unwrap()).await;
    assert_eq!(done["status"], "completed", "{done}");
    done
}

async fn set_mode(state: &AppState, mode: &str) {
    let saved = api(state, "PUT", "/api/v3/settings/groups", Some(json!({ "groupSync": mode }))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
}

/// `(franchise, action, group, series moved, new name)` of each group change.
type Summary = (i64, String, Option<i64>, Vec<i64>, Option<String>);

fn group_changes(preview: &Value) -> Vec<Summary> {
    preview["groupChanges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            (
                change["franchiseId"].as_i64().unwrap(),
                change["action"].as_str().unwrap().to_string(),
                change["groupId"].as_i64(),
                change["series"].as_array().unwrap().iter().map(|id| id.as_i64().unwrap()).collect(),
                change["newName"].as_str().map(str::to_string),
            )
        })
        .collect()
}

#[tokio::test]
async fn franchises_drive_groups_without_touching_other_series() {
    let (state, shoko, [first, second, third]) = library().await;
    let _layout = tangled(&shoko).await;
    let answer = |id: i64| ResponseTemplate::new(200).set_body_json(json!({ "Name": "x", "IDs": { "ID": id } }));
    for id in [501, 502] {
        Mock::given(method("PUT")).and(path(format!("/api/v3/Group/{id}"))).respond_with(answer(id)).mount(&shoko).await;
    }
    Mock::given(method("POST"))
        .and(path("/api/v3/Group"))
        .and(body_partial_json(json!({ "SeriesIDs": [104] })))
        .respond_with(answer(777))
        .mount(&shoko)
        .await;

    // Off by default: a sync does nothing, and a preview of any direction changes nothing.
    assert_eq!(api(&state, "GET", "/api/v3/settings/groups", None).await.body["groupSync"], "off");
    assert!(sync(&state).await["message"].as_str().unwrap().contains("off"));
    let preview = api(&state, "GET", "/api/v3/shoko/groups/preview?mode=franchises", None).await;
    assert_eq!(preview.status, 200, "{}", preview.body);
    assert_eq!(
        group_changes(&preview.body),
        [
            // Group 502 holds only the franchise's anime 2: anime 1 joins it, and it takes the franchise's name.
            (first, "update".into(), Some(502), vec![101], Some("Anime 1".into())),
            // Once anime 1 has left, group 501 holds only anime 3: it is kept and renamed.
            (second, "update".into(), Some(501), vec![], Some("Anime 3".into())),
            // Group 503 also holds anime 9, which is in no franchise: anime 4 gets a group of its own.
            (third, "create".into(), None, vec![104], Some("Anime 4".into())),
        ],
        "{}",
        preview.body
    );
    assert_eq!(preview.body["groupChanges"][0]["mainSeries"], 101, "the group shows the franchise's first anime");
    assert!(writes(&shoko).await.is_empty());

    set_mode(&state, "franchises").await;
    let done = sync(&state).await;
    assert!(done["message"].as_str().unwrap().contains("1 group(s) created, 2 updated, 2 series moved"), "{done}");
    let sent = writes(&shoko).await;
    assert_eq!(sent.len(), 3);
    assert_eq!(
        sent[0],
        (
            "PUT".into(),
            "/api/v3/Group/502".into(),
            json!({ "SeriesIDs": [101], "Name": "Anime 1", "HasCustomName": true, "PreferredSeriesID": 101 })
        )
    );
    assert!(!sent.iter().any(|(_, _, body)| body.to_string().contains("109")), "anime 9 is never moved");
    let links = state.store.shoko_group_links().await.unwrap();
    assert_eq!((links[&first], links[&second], links[&third]), (502, 501, 777));

    // Without names, a sync only moves series.
    api(&state, "PUT", "/api/v3/settings/groups", Some(json!({ "nameGroupsAfterFranchises": false }))).await;
    let unnamed = api(&state, "GET", "/api/v3/shoko/groups/preview", None).await.body;
    assert!(unnamed["groupChanges"].as_array().unwrap().iter().all(|change| change["newName"].is_null()), "{unnamed}");
}

#[tokio::test]
async fn groups_drive_franchises_and_shoko_is_not_written() {
    let (state, shoko, [first, second, third]) = library().await;
    let _layout = tangled(&shoko).await;
    let preview = api(&state, "GET", "/api/v3/shoko/groups/preview?mode=groups", None).await.body;
    let changes = preview["franchiseChanges"].as_array().unwrap();
    // Group 501 goes to the franchise of anime 3 (all of it is there), so anime 1 joins it; group 502 is left to the
    // franchise of anime 1 and 2; group 503 to anime 4's. Anime 9 is in no franchise and takes no part.
    assert_eq!(changes.len(), 1, "{preview}");
    assert_eq!((changes[0]["aid"].as_i64(), changes[0]["fromFranchiseId"].as_i64()), (Some(1), Some(first)));
    assert_eq!((changes[0]["to"]["kind"].as_str(), changes[0]["to"]["franchiseId"].as_i64()), (Some("franchise"), Some(second)));

    set_mode(&state, "groups").await;
    let done = sync(&state).await;
    assert!(done["message"].as_str().unwrap().contains("1 anime moved"), "{done}");
    assert_eq!(state.store.franchise_of(1).await.unwrap(), Some(second), "pinned to the group's franchise");
    assert_eq!(state.store.franchise_of(2).await.unwrap(), Some(first), "its old franchise keeps the rest");
    assert_eq!(state.store.franchise_of(4).await.unwrap(), Some(third));
    assert!(writes(&shoko).await.is_empty(), "Shoko is only read");
    let again = api(&state, "GET", "/api/v3/shoko/groups/preview", None).await.body;
    assert!(again["franchiseChanges"].as_array().unwrap().is_empty(), "in step afterwards: {again}");
}

#[tokio::test]
async fn hybrid_follows_moves_made_in_shoko_and_ignores_a_regroup() {
    let (state, shoko, [first, second, third]) = library().await;
    // Synced before: each franchise in its own named group. Since then, the user moved anime 3's series into group 502.
    let before: HashMap<i64, (i64, i64)> = [(1, (101, 502)), (2, (102, 502)), (3, (103, 501)), (4, (104, 777))].into_iter().collect();
    state.store.set_shoko_series_placements(&before).await.unwrap();
    for (franchise, group) in [(first, 502), (second, 501), (third, 777)] {
        state.store.set_shoko_group_link(franchise, group).await.unwrap();
    }
    let layout = shoko_has(
        &shoko,
        &[(101, 1, 502), (102, 2, 502), (103, 3, 502), (104, 4, 777), (109, 9, 503)],
        &[(502, "Anime 1", true, 101), (777, "Anime 4", true, 104), (503, "Mixed", false, 109)],
    )
    .await;
    set_mode(&state, "hybrid").await;
    let preview = api(&state, "GET", "/api/v3/shoko/groups/preview", None).await.body;
    let changes = preview["franchiseChanges"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{preview}");
    assert_eq!((changes[0]["aid"].as_i64(), changes[0]["to"]["franchiseId"].as_i64()), (Some(3), Some(first)));
    assert!(preview["groupChanges"].as_array().unwrap().is_empty(), "nothing new to place: {preview}");

    let done = sync(&state).await;
    assert!(done["message"].as_str().unwrap().contains("1 anime followed"), "{done}");
    assert_eq!(state.store.franchise_of(3).await.unwrap(), Some(first), "the franchise followed the series");
    assert!(writes(&shoko).await.is_empty(), "the user's move stands: {:?}", writes(&shoko).await);
    let after = state.store.shoko_series_placements().await.unwrap();
    assert_eq!(after.get(&3), Some(&(103, 502)), "the move is remembered");
    drop(layout);

    // Every series in another group at once is Shoko regrouping, not the user: franchises stay as they are.
    let _regrouped = shoko_has(
        &shoko,
        &[(101, 1, 901), (102, 2, 902), (103, 3, 903), (104, 4, 904)],
        &[(901, "A", false, 101), (902, "B", false, 102), (903, "C", false, 103), (904, "D", false, 104)],
    )
    .await;
    let preview = api(&state, "GET", "/api/v3/shoko/groups/preview", None).await.body;
    assert_eq!(preview["regrouped"], true, "{preview}");
    assert!(preview["franchiseChanges"].as_array().unwrap().is_empty(), "{preview}");
    assert_eq!(state.store.franchise_of(1).await.unwrap(), Some(first));
}

// ── A stand-in Shoko that keeps its groups ─────────────────────────────────────

/// A Shoko group as the stand-in keeps it.
#[derive(Debug, Clone, Default)]
struct FakeGroup {
    parent: Option<i64>,
    name: Option<String>,
    description: Option<String>,
    preferred: Option<i64>,
    tags: Vec<String>,
    /// Preferred image of each type (Primary, Backdrop, …) by image ID.
    images: BTreeMap<String, String>,
}

/// A Shoko's series (ID to AniDB anime and own group), groups, and images (ID to source and bytes).
#[derive(Debug, Default)]
struct World {
    series: BTreeMap<i64, (i64, i64)>,
    groups: BTreeMap<i64, FakeGroup>,
    images: HashMap<String, (String, Vec<u8>)>,
    next_group: i64,
    writes: Vec<String>,
}

/// Shoko gives an uploaded image an ID made from its bytes, so the same image uploaded again has the same ID.
fn user_image_id(bytes: &[u8]) -> String {
    let sum = bytes.iter().fold(0u64, |sum, byte| sum.wrapping_mul(31).wrapping_add(u64::from(*byte)));
    format!("user-{sum:016x}")
}

impl World {
    fn top(&self, mut group: i64) -> i64 {
        while let Some(parent) = self.groups.get(&group).and_then(|group| group.parent) {
            group = parent;
        }
        group
    }

    fn subtree(&self, group: i64) -> Vec<i64> {
        self.series.iter().filter(|(_, (_, of))| self.in_tree(*of, group)).map(|(id, _)| *id).collect()
    }

    fn in_tree(&self, mut group: i64, root: i64) -> bool {
        loop {
            if group == root {
                return true;
            }
            match self.groups.get(&group).and_then(|group| group.parent) {
                Some(parent) => group = parent,
                None => return false,
            }
        }
    }

    fn group_json(&self, id: i64) -> Value {
        let group = &self.groups[&id];
        let main = group.preferred.or_else(|| self.subtree(id).into_iter().min()).unwrap_or(0);
        let auto = self.series.get(&main).map(|(aid, _)| format!("Anime {aid}")).unwrap_or_default();
        json!({
            "Name": group.name.clone().unwrap_or(auto),
            "HasCustomName": group.name.is_some(),
            "Description": group.description.clone().unwrap_or_default(),
            "HasCustomDescription": group.description.is_some(),
            "IDs": { "ID": id, "MainSeries": main, "PreferredSeries": group.preferred, "ParentGroup": group.parent, "TopLevelGroup": self.top(id) },
        })
    }

    /// Shoko removes groups left without series.
    fn remove_empty(&mut self) {
        loop {
            let empty: Vec<i64> = self.groups.keys().copied().filter(|id| self.subtree(*id).is_empty()).collect();
            if empty.is_empty() {
                return;
            }
            for id in empty {
                self.groups.remove(&id);
            }
        }
    }

    fn write_group(&mut self, id: Option<i64>, body: &Value) -> Value {
        let id = id.unwrap_or_else(|| {
            self.next_group += 1;
            assert!(!self.groups.contains_key(&self.next_group), "the stand-in numbers groups past its own");
            self.groups.insert(self.next_group, FakeGroup::default());
            self.next_group
        });
        for series in body["SeriesIDs"].as_array().into_iter().flatten() {
            if let Some(entry) = self.series.get_mut(&series.as_i64().unwrap()) {
                entry.1 = id;
            }
        }
        let group = self.groups.get_mut(&id).unwrap();
        if let (Some(name), Some(true)) = (body["Name"].as_str(), body["HasCustomName"].as_bool()) {
            group.name = Some(name.into());
        }
        if let (Some(description), Some(true)) = (body["Description"].as_str(), body["HasCustomDescription"].as_bool()) {
            group.description = Some(description.into());
        }
        if let Some(preferred) = body["PreferredSeriesID"].as_i64() {
            group.preferred = (preferred > 0).then_some(preferred);
        }
        if let Some(parent) = body["ParentGroupID"].as_i64() {
            group.parent = (parent > 0).then_some(parent);
        }
        self.remove_empty();
        self.group_json(id)
    }

    fn respond(&mut self, request: &Request) -> ResponseTemplate {
        let path: Vec<&str> = request.url.path().trim_start_matches("/api/v3/").split('/').collect();
        let method = request.method.as_str();
        if method != "GET" {
            self.writes.push(format!("{method} {}", request.url.path()));
        }
        let body = || serde_json::from_slice::<Value>(&request.body).unwrap_or(Value::Null);
        let ok = |value: Value| ResponseTemplate::new(200).set_body_json(value);
        let group_id = |text: &str| text.parse::<i64>().ok();
        match (method, path.as_slice()) {
            ("GET", ["Series"]) => {
                let list: Vec<Value> = self
                    .series
                    .iter()
                    .map(|(id, (aid, group))| {
                        json!({ "Name": format!("Anime {aid}"), "IDs": { "ID": id, "ParentGroup": group, "TopLevelGroup": self.top(*group), "AniDB": aid } })
                    })
                    .collect();
                ok(json!({ "Total": list.len(), "List": list }))
            }
            ("GET", ["Group"]) => {
                let list: Vec<Value> = self.groups.keys().map(|id| self.group_json(*id)).collect();
                ok(json!({ "Total": list.len(), "List": list }))
            }
            ("POST", ["Group"]) => ok(self.write_group(None, &body())),
            ("PUT", ["Group", id]) if self.groups.contains_key(&group_id(id).unwrap_or(0)) => ok(self.write_group(group_id(id), &body())),
            ("GET", ["Group", id, "UserData"]) => ok(json!({ "UserTags": self.groups[&group_id(id).unwrap()].tags })),
            ("PUT", ["Group", id, "UserData"]) => {
                let tags = body()["UserTags"].as_array().unwrap().iter().map(|tag| tag.as_str().unwrap().to_string()).collect();
                self.groups.get_mut(&group_id(id).unwrap()).unwrap().tags = tags;
                ok(json!({}))
            }
            ("GET", ["Group", id, "Images"]) => {
                let mut out = json!({ "Posters": [], "Backdrops": [], "Banners": [], "Logos": [], "Discs": [] });
                for (kind, uid) in &self.groups[&group_id(id).unwrap()].images {
                    let list = match kind.as_str() {
                        "Primary" => "Posters",
                        "Backdrop" => "Backdrops",
                        "Banner" => "Banners",
                        "Logo" => "Logos",
                        _ => "Discs",
                    };
                    let source = &self.images[uid].0;
                    out[list]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({ "UID": uid, "Source": source, "ResourceID": uid, "ContentType": "image/png", "Preferred": true }));
                }
                ok(out)
            }
            ("PUT", ["Group", id, "Images", kind, "Default"]) => {
                let uid = body()["ID"].as_str().unwrap().to_string();
                if !self.images.contains_key(&uid) {
                    return ResponseTemplate::new(404);
                }
                self.groups.get_mut(&group_id(id).unwrap()).unwrap().images.insert(kind.to_string(), uid);
                ok(json!({}))
            }
            ("POST", ["Group", id, "Images", kind, "Upload"]) => {
                // The file is the part's content, between its headers and the closing boundary.
                let raw = &request.body;
                let start = raw.windows(4).position(|window| window == b"\r\n\r\n").unwrap() + 4;
                let end = raw.windows(4).rposition(|window| window == b"\r\n--").unwrap();
                let bytes = raw[start..end].to_vec();
                let uid = user_image_id(&bytes);
                self.images.insert(uid.clone(), ("User".into(), bytes));
                self.groups.get_mut(&group_id(id).unwrap()).unwrap().images.insert(kind.to_string(), uid);
                ResponseTemplate::new(201).set_body_json(json!({}))
            }
            ("GET", ["Image", uid]) => match self.images.get(*uid) {
                Some((_, bytes)) => ResponseTemplate::new(200).set_body_raw(bytes.clone(), "image/png"),
                None => ResponseTemplate::new(404),
            },
            _ => ResponseTemplate::new(404),
        }
    }
}

struct FakeShoko(Arc<Mutex<World>>);

impl wiremock::Respond for FakeShoko {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        self.0.lock().unwrap().respond(request)
    }
}

async fn fake_shoko(world: World) -> (MockServer, Arc<Mutex<World>>) {
    let server = MockServer::start().await;
    let world = Arc::new(Mutex::new(world));
    Mock::given(any()).respond_with(FakeShoko(world.clone())).mount(&server).await;
    (server, world)
}

#[tokio::test]
async fn a_round_trip_through_a_fresh_sonoko_to_a_fresh_shoko_loses_no_group_detail() {
    let artwork = b"artwork the user uploaded".to_vec();
    let artwork_id = user_image_id(&artwork);
    // Shoko A: anime 1 directly in the group "My Saga"; anime 2 and 3 in its subgroup "Movies". Sonoko, installed
    // afresh, has anime 1 and 2 as one franchise (AniDB's sequel relation) and anime 3 as another.
    let groups = BTreeMap::from([
        (
            501,
            FakeGroup {
                name: Some("My Saga".into()),
                description: Some("My own words".into()),
                preferred: Some(102),
                tags: vec!["favourite".into(), "rewatch".into()],
                images: BTreeMap::from([("Primary".into(), "tmdb-poster-9".into()), ("Backdrop".into(), artwork_id.clone())]),
                ..FakeGroup::default()
            },
        ),
        (601, FakeGroup { parent: Some(501), name: Some("Movies".into()), tags: vec!["films".into()], ..FakeGroup::default() }),
    ]);
    let images = HashMap::from([
        ("tmdb-poster-9".to_string(), ("TMDB".to_string(), b"poster".to_vec())),
        (artwork_id.clone(), ("User".into(), artwork.clone())),
    ]);
    let (shoko_a, world_a) = fake_shoko(World {
        series: BTreeMap::from([(101, (1, 501)), (102, (2, 601)), (103, (3, 601))]),
        groups,
        images,
        next_group: 900,
        writes: Vec::new(),
    })
    .await;
    let state = common::state().await;
    seed(&state, &[1, 2, 3]).await;
    let first = add_franchise(&state, 1).await;
    add_franchise(&state, 3).await;
    let connect = |url: String| json!({ "url": url, "username": "", "password": "", "apiKey": "shoko-key", "device": "sonoko" });
    let saved = api(&state, "PUT", "/api/v3/config/shoko", Some(connect(shoko_a.uri()))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);

    // Shoko A to Sonoko: groups lead.
    set_mode(&state, "groups").await;
    let done = sync(&state).await;
    assert!(done["message"].as_str().unwrap().contains("details of 1 group(s) recorded"), "{done}");
    assert!(world_a.lock().unwrap().writes.is_empty(), "Shoko A is only read");
    assert_eq!(state.store.franchise_of(3).await.unwrap(), Some(first), "anime 3 joined the group's franchise");
    let franchise = state.store.franchise(first).await.unwrap().unwrap();
    assert_eq!(franchise.title_override.as_deref(), Some("My Saga"), "the group's name is the franchise's title");
    let meta = state.store.group_meta(first).await.unwrap().unwrap();
    assert_eq!(
        (meta.description.as_deref(), meta.preferred_aid, meta.user_tags.clone()),
        (Some("My own words"), Some(2), vec!["favourite".into(), "rewatch".into()])
    );
    assert_eq!(meta.images.len(), 2);
    let kept = meta.images.iter().find(|image| image.image_type == "Backdrop").unwrap();
    assert_eq!(kept.data.as_deref(), Some(&artwork[..]), "the uploaded artwork is kept, in the database");
    assert_eq!((meta.children.len(), meta.children[0].name.as_deref(), meta.children[0].members.clone()), (1, Some("Movies"), vec![2, 3]));

    // Sonoko to Shoko B, installed afresh: its own numbers, every series in an automatic group of its own, and the
    // TMDB poster fetched with its metadata (not the artwork, which was only ever uploaded to Shoko A).
    let (shoko_b, world_b) = fake_shoko(World {
        series: BTreeMap::from([(201, (1, 701)), (202, (2, 702)), (203, (3, 703))]),
        groups: BTreeMap::from([(701, FakeGroup::default()), (702, FakeGroup::default()), (703, FakeGroup::default())]),
        images: HashMap::from([("tmdb-poster-9".to_string(), ("TMDB".to_string(), b"poster".to_vec()))]),
        next_group: 800,
        writes: Vec::new(),
    })
    .await;
    let saved = api(&state, "PUT", "/api/v3/config/shoko", Some(connect(shoko_b.uri()))).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
    set_mode(&state, "franchises").await;
    let preview = api(&state, "GET", "/api/v3/shoko/groups/preview", None).await.body;
    assert_eq!(preview["groupChanges"].as_array().unwrap().len(), 1, "{preview}");
    let done = sync(&state).await;
    assert!(!done["message"].as_str().unwrap().contains("Refused"), "{done}");

    let writes = {
        let world = world_b.lock().unwrap();
        let tops: Vec<i64> = world.groups.iter().filter(|(_, group)| group.parent.is_none()).map(|(id, _)| *id).collect();
        assert_eq!(tops.len(), 1, "one group for the franchise: {:?}", world.groups);
        let top = &world.groups[&tops[0]];
        assert_eq!((top.name.as_deref(), top.description.as_deref(), top.preferred), (Some("My Saga"), Some("My own words"), Some(202)));
        assert_eq!(top.tags, ["favourite", "rewatch"]);
        assert_eq!(top.images["Primary"], "tmdb-poster-9");
        assert_eq!(top.images["Backdrop"], artwork_id, "the artwork was uploaded again, the same image");
        assert_eq!(world.images[&artwork_id].1, artwork);
        assert_eq!(world.series[&201].1, tops[0], "anime 1 directly in the group");
        let (sub_id, sub) = world.groups.iter().find(|(_, group)| group.parent == Some(tops[0])).expect("the subgroup");
        assert_eq!((sub.name.as_deref(), sub.tags.clone()), (Some("Movies"), vec!["films".to_string()]));
        assert_eq!((world.series[&202].1, world.series[&203].1), (*sub_id, *sub_id), "anime 2 and 3 in the subgroup");
        world.writes.len()
    };

    // In step afterwards: nothing more is written.
    sync(&state).await;
    let after = world_b.lock().unwrap().writes.clone();
    assert_eq!(after.len(), writes, "{after:?}");
    let preview = api(&state, "GET", "/api/v3/shoko/groups/preview", None).await.body;
    assert!(preview["groupChanges"].as_array().unwrap().is_empty() && preview["detailChanges"].as_array().unwrap().is_empty(), "{preview}");
}

// ── The Franchise Audit ─────────────────────────────────────────────────────

#[tokio::test]
async fn the_audit_lists_moves_back_and_keeps() {
    let (state, _shoko, [first, third, fourth]) = library().await;
    let audit = async || {
        let answer = api(&state, "GET", "/api/v3/franchise/audit", None).await;
        assert_eq!(answer.status, 200, "{}", answer.body);
        answer.body
    };
    let whole = audit().await;
    assert_eq!(
        (&whole["franchises"], &whole["anime"], &whole["missing"], &whole["groupSync"]),
        (&json!(3), &json!(4), &json!(0), &json!("off"))
    );
    assert_eq!(whole["misplaced"], json!([]));

    // Anime 2 is the sequel of 1; 4 has no relation.
    state.library.move_anime(2, third).await.unwrap();
    state.library.move_anime(4, first).await.unwrap();
    assert!(state.store.franchise(fourth).await.unwrap().is_none());
    let found = audit().await["misplaced"].clone();
    let listed: Vec<Value> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|one| json!([one["aid"], one["to"]["title"], one["path"][0]["relation"], one["reason"], one["kept"], one["kind"]]))
        .collect();
    assert_eq!(json!(listed), json!([[4, null, null, "placed", false, "tv"], [2, "Anime 1", "prequel", "placed", false, "tv"]]));
    assert_eq!(found[1]["from"], json!({ "franchiseId": third, "title": "Anime 2" }));

    let aids: Vec<i64> = found.as_array().unwrap().iter().map(|one| one["aid"].as_i64().unwrap()).collect();
    let kept = api(&state, "PUT", "/api/v3/franchise/audit/keep", Some(json!({ "aids": aids, "keep": true }))).await;
    assert_eq!(kept.status, 200, "{}", kept.body);
    assert!(audit().await["misplaced"].as_array().unwrap().iter().all(|one| one["kept"] == true));

    // Where Shoko's groups lead, it is theirs to say.
    let lead = async |mode: &str| api(&state, "PUT", "/api/v3/settings/groups", Some(json!({ "groupSync": mode }))).await;
    assert_eq!(lead("groups").await.status, 200);
    let refused = api(&state, "POST", "/api/v3/franchise/audit/restore", Some(json!({ "aids": aids }))).await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert_eq!(audit().await["groupSync"], "groups");
    assert_eq!(lead("off").await.status, 200);

    let moved = api(&state, "POST", "/api/v3/franchise/audit/restore", Some(json!({ "aids": aids }))).await;
    assert_eq!(moved.body, json!({ "moved": aids.len() }));
    assert_eq!(audit().await["misplaced"], json!([]));
}

//! Wrong links, the dump folder, and files going out of the library and back, against a Shoko that keeps what it is told:
//! files by what they hold, release records by hash, as Shoko 6.0.1 does.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{api, finished_command};
use serde_json::{Value, json};
use sonoko_api::AppState;
use sonoko_store::{AnimeRow, DownloadClientRow, EpisodeRow, FileEpisodeRow, FileRow, FolderRow, GrabRow, LocationRow, TitleRow};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SIZE: i64 = 1024 * 1024;

// ── A Shoko that remembers ──────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct ShokoFile {
    path: PathBuf,
    hash: String,
}

#[derive(Debug)]
struct Shoko {
    files: BTreeMap<i64, ShokoFile>,
    /// Release records by hash: they outlive the files.
    releases: HashMap<String, Value>,
    next: i64,
    admin: bool,
    deletes: bool,
    /// Shoko does not list files it is told of.
    deaf: bool,
    /// Saves are answered, but the link goes to this episode instead.
    links_to: Option<i64>,
    saves: usize,
}

#[derive(Clone)]
struct FakeShoko(Arc<Mutex<Shoko>>);

fn hash_of(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    bytes[..16].iter().map(|byte| format!("{byte:02X}")).collect()
}

fn release(hash: &str, aid: i64, eid: i64) -> Value {
    json!({
        "ID": hash, "ProviderName": "AniDB", "ReleaseURI": format!("https://anidb.net/file/{}", hash.len()), "Version": 1,
        "FileSize": SIZE, "OriginalFilename": null, "IsCorrupted": false, "IsDeprecated": false, "Source": "BluRay",
        "Group": { "ID": "7", "Name": "Group", "ShortName": "Grp", "Source": "AniDB" }, "PreventRescan": false,
        "CrossReferences": [{ "AnidbEpisodeID": eid, "AnidbAnimeID": aid, "PercentageStart": 0, "PercentageEnd": 100,
            "IDs": [format!("anidb://episode/{eid}")] }],
    })
}

impl Shoko {
    fn file(&self, id: i64) -> Option<Value> {
        let file = self.files.get(&id)?;
        let release = self.releases.get(&file.hash);
        let links: Vec<Value> = release
            .and_then(|release| release["CrossReferences"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|link| {
                let eid = &link["AnidbEpisodeID"];
                json!({ "SeriesID": { "ID": 11, "AniDB": link["AnidbAnimeID"] }, "EpisodeIDs": [{ "ID": eid, "AniDB": eid,
                    "Percentage": { "Start": 0, "End": 100, "Size": 100 } }] })
            })
            .collect();
        Some(json!({
            "ID": id, "Size": SIZE, "SeriesIDs": links, "Hashes": [{ "Type": "ED2K", "Value": file.hash.to_lowercase() }],
            "Locations": [{ "ID": id + 1000, "FileID": id, "ManagedFolderID": 1, "IsAccessible": true,
                "RelativePath": file.path.file_name().unwrap().to_string_lossy(), "AbsolutePath": file.path.display().to_string() }],
            "Release": release,
        }))
    }
}

impl wiremock::Respond for FakeShoko {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let mut shoko = self.0.lock().unwrap();
        let path = request.url.path().to_string();
        let query = |name: &str| request.url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.to_string());
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let gone = ResponseTemplate::new(404);
        let id = path.rsplit('/').next().and_then(|last| last.parse::<i64>().ok()).unwrap_or(0);
        match (request.method.as_str(), path.as_str()) {
            ("GET", "/api/v3/User/Current") => ok(json!({ "ID": 1, "IsAdmin": shoko.admin })),
            ("GET", "/api/v3/Settings") => {
                ok(json!({ "ReleaseComparisonPreferences": { "AutoDeleteOnImport": shoko.deletes, "AllowDeletion": true } }))
            }
            ("GET", "/api/v3/File/PathEndsWith") => {
                let asked = query("path").unwrap();
                let found = shoko.files.iter().filter(|(_, file)| file.path.to_string_lossy().ends_with(&asked));
                ok(json!(found.filter_map(|(id, _)| shoko.file(*id)).collect::<Vec<_>>()))
            }
            ("POST", "/api/v3/ManagedFolder/NotifyChangeDetected") => {
                let path = PathBuf::from(request.body_json::<Value>().unwrap()["path"].as_str().unwrap());
                if !shoko.deaf && path.is_file() && !shoko.files.values().any(|file| file.path == path) {
                    shoko.next += 1;
                    let (id, hash) = (shoko.next, hash_of(&path));
                    shoko.files.insert(id, ShokoFile { path, hash });
                }
                ResponseTemplate::new(200)
            }
            ("DELETE", path) if path.starts_with("/api/v3/File/Location/") => {
                assert_eq!(query("deleteFile").as_deref(), Some("false"), "nothing here may delete a video");
                shoko.files.remove(&(id - 1000)).map_or(gone, |_| ResponseTemplate::new(200))
            }
            (method, path) if path.starts_with("/api/v3/ReleaseInfo/File/") => {
                let Some(hash) = shoko.files.get(&id).map(|file| file.hash.clone()) else { return gone };
                match method {
                    "GET" => shoko.releases.get(&hash).cloned().map_or(ResponseTemplate::new(204), ok),
                    "DELETE" => {
                        shoko.releases.remove(&hash);
                        ResponseTemplate::new(200)
                    }
                    _ => {
                        let mut body: Value = request.body_json().unwrap();
                        if let Some(eid) = shoko.links_to {
                            body["CrossReferences"][0]["AnidbEpisodeID"] = json!(eid);
                            shoko.links_to = None;
                        }
                        shoko.saves += 1;
                        shoko.releases.insert(hash, body.clone());
                        ResponseTemplate::new(201).set_body_json(body)
                    }
                }
            }
            ("GET", path) if path.starts_with("/api/v3/Episode/AniDB/") => {
                let eid: i64 = path.split('/').nth(5).unwrap().parse().unwrap();
                let has = |file: &&ShokoFile| {
                    let links = shoko.releases.get(&file.hash).map(|release| release["CrossReferences"].clone()).unwrap_or_default();
                    links.as_array().into_iter().flatten().any(|link| link["AnidbEpisodeID"] == eid)
                };
                let files: Vec<Value> = shoko.files.iter().filter(|(_, file)| has(file)).map(|(id, _)| json!({ "ID": id })).collect();
                ok(json!({ "IDs": { "ID": eid, "AniDB": eid }, "Files": files }))
            }
            ("GET", path) if path.starts_with("/api/v3/File/") => shoko.file(id).map_or(gone, ok),
            _ => gone,
        }
    }
}

// ── A library ───────────────────────────────────────────────────────────────

struct World {
    state: AppState,
    dir: PathBuf,
    shoko: FakeShoko,
    /// Held so that it goes on answering.
    server: MockServer,
    series: i64,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Strike Witches 2 (aid 7, episodes 701 to 712), with a Shoko folder at `{dir}/anime`, and the two folders beside it.
async fn world(name: &str) -> World {
    let dir = std::env::temp_dir().join(format!("sonoko-links-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for folder in ["anime/Strike Witches 2", "dump", "duplicates", "downloads"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    let state = common::state_tuned(|state| {
        state.links.poll = Duration::from_millis(30);
        state.links.grace = Duration::ZERO;
    })
    .await;
    let mut tx = state.store.begin().await.unwrap();
    let anime = AnimeRow {
        aid: 7,
        kind: "tv_series".into(),
        main_title: "Strike Witches 2".into(),
        eps_regular: Some(12),
        start_date: Some("2010-07-08".into()),
        end_date: Some("2010-09-23".into()),
        restricted: false,
        description: None,
        poster_url: None,
        shoko_series_id: Some(17),
        titles: vec![TitleRow { kind: "official".into(), lang: "en".into(), title: "Strike Witches 2".into() }],
    };
    sonoko_store::upsert_anime(&mut tx, &anime).await.unwrap();
    for number in 1..=12 {
        let episode = EpisodeRow {
            eid: 700 + number,
            aid: 7,
            ep_type: 1,
            ep_number: number,
            title_en: Some(format!("Episode {number}")),
            title_romaji: None,
            air_date: Some("2010-08-01".into()),
        };
        sonoko_store::upsert_episode(&mut tx, &episode).await.unwrap();
    }
    let folder =
        FolderRow { id: 1, name: "Anime".into(), path: dir.join("anime").display().to_string(), drop_source: true, drop_destination: true };
    sonoko_store::replace_folders(&mut tx, &[folder]).await.unwrap();
    tx.commit().await.unwrap();
    let added = api(&state, "POST", "/api/v3/series", Some(json!({ "aid": 7 }))).await;
    assert_eq!(added.status, 201, "{}", added.body);
    let server = MockServer::start().await;
    let shoko = FakeShoko(Arc::new(Mutex::new(Shoko {
        files: BTreeMap::new(),
        releases: HashMap::new(),
        next: 500,
        admin: true,
        deletes: false,
        deaf: false,
        links_to: None,
        saves: 0,
    })));
    Mock::given(wiremock::matchers::any()).respond_with(shoko.clone()).mount(&server).await;
    api(&state, "PUT", "/api/v3/config/shoko", Some(json!({ "url": server.uri(), "apiKey": "shoko-key" }))).await;
    let world = World { state, series: added.body["id"].as_i64().unwrap(), dir, shoko, server };
    world
        .set_handoff(json!({
            "dumpFolder": world.dir.join("dump").display().to_string(),
            "duplicatesFolder": world.dir.join("duplicates").display().to_string(),
        }))
        .await;
    world
}

/// A video with contents of its own, last changed long ago.
fn video(path: &Path) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::fs::write(path, format!("{n:016}")).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_len(u64::try_from(SIZE).unwrap()).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_600_000_000 + n)).unwrap();
}

impl World {
    async fn set_handoff(&self, changes: Value) {
        let mut section = api(&self.state, "GET", "/api/v3/settings/handoff", None).await.body;
        for (key, value) in changes.as_object().unwrap() {
            section[key] = value.clone();
        }
        let saved = api(&self.state, "PUT", "/api/v3/settings/handoff", Some(section)).await;
        assert_eq!(saved.status, 200, "{}", saved.body);
    }

    fn library(&self, name: &str) -> PathBuf {
        self.dir.join("anime/Strike Witches 2").join(name)
    }

    /// A file in the library that Shoko links to an episode.
    async fn file(&self, id: i64, name: &str, eid: i64) -> PathBuf {
        let path = self.library(name);
        video(&path);
        let hash = hash_of(&path);
        {
            let mut shoko = self.shoko.0.lock().unwrap();
            shoko.releases.insert(hash.clone(), release(&hash, 7, eid));
            shoko.files.insert(id, ShokoFile { path: path.clone(), hash: hash.clone() });
        }
        let mut tx = self.state.store.begin().await.unwrap();
        let file = FileRow {
            shoko_file_id: id,
            size: SIZE,
            release_group: None,
            group: None,
            crc32: None,
            ed2k: Some(hash),
            original_filename: None,
            version: Some(1),
            locations: vec![LocationRow {
                location_id: id + 1000,
                managed_folder_id: 1,
                relative_path: name.into(),
                path: path.display().to_string(),
            }],
            episodes: vec![FileEpisodeRow { eid, aid: 7, percent: 100, shoko_episode_id: Some(eid) }],
        };
        sonoko_store::upsert_file(&mut tx, &file).await.unwrap();
        tx.commit().await.unwrap();
        self.state.library.refresh_status().await.unwrap();
        path
    }

    /// Episodes 1 to 12 but the given, rightly linked; file IDs are the episodes' numbers.
    async fn season(&self, without: &[i64]) {
        for number in (1..=12).filter(|number| !without.contains(number)) {
            self.file(number, &format!("[Grp] Strike Witches 2 - {number:02} [BD 720p].mkv"), 700 + number).await;
        }
    }

    async fn get(&self, route: &str) -> Value {
        let answer = api(&self.state, "GET", route, None).await;
        assert_eq!(answer.status, 200, "{}", answer.body);
        answer.body
    }

    async fn send(&self, method: &str, route: &str, body: Value) -> common::Answer {
        api(&self.state, method, route, Some(body)).await
    }

    async fn command(&self, body: Value) -> Value {
        let queued = self.send("POST", "/api/v3/command", body).await;
        finished_command(&self.state, queued.body["id"].as_i64().unwrap()).await
    }

    /// Checks both folders, and answers the page's rows by file name.
    async fn check(&self) -> HashMap<String, Value> {
        let queued = self.send("POST", "/api/v3/dumpfolder/check", json!({})).await;
        let done = finished_command(&self.state, queued.body["id"].as_i64().unwrap()).await;
        assert_eq!(done["status"], "completed", "{done}");
        self.rows().await
    }

    async fn rows(&self) -> HashMap<String, Value> {
        let page = self.get("/api/v3/dumpfolder").await;
        page["records"].as_array().unwrap().iter().map(|row| (row["name"].as_str().unwrap().to_string(), row.clone())).collect()
    }

    /// Brings a listed file back, and waits until its change has settled one way or another.
    async fn restore(&self, row: &Value) -> sonoko_store::LinkChange {
        let item = json!({ "id": row["id"], "eid": row["episode"]["eid"] });
        let started = self.send("POST", "/api/v3/dumpfolder/restore", json!({ "items": [item] })).await;
        assert_eq!(started.body[0]["ok"], true, "{}", started.body);
        self.settled().await
    }

    async fn settled(&self) -> sonoko_store::LinkChange {
        for _ in 0..250 {
            let change = self.state.store.link_changes(1).await.unwrap().remove(0);
            if matches!(change.state.as_str(), "done" | "failed" | "undone") || change.error.is_some() {
                return change;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the change did not settle");
    }

    fn release_of(&self, path: &Path) -> Option<Value> {
        self.shoko.0.lock().unwrap().releases.get(&hash_of(path)).cloned()
    }

    /// A finished download in the client, as the queue holds it.
    async fn grab(&self, title: &str, eids: &[i64], state: &str) -> i64 {
        let client = DownloadClientRow { name: "None".into(), implementation: "Sabnzbd".into(), ..DownloadClientRow::default() };
        let client = match self.state.store.download_clients().await.unwrap().first() {
            Some(client) => client.id,
            None => self.state.store.save_download_client(&client).await.unwrap().unwrap(),
        };
        let grab = GrabRow {
            franchise_id: Some(self.series),
            eids: eids.to_vec(),
            release_title: title.into(),
            protocol: "usenet".into(),
            guid: Some(format!("guid-{title}")),
            size: SIZE,
            client_id: client,
            version: 1,
            trigger: "manual".into(),
            ..GrabRow::default()
        };
        let id = self.state.store.insert_grab(&grab).await.unwrap();
        self.state.store.set_grab_client_removed(id).await.unwrap();
        sqlx::query("UPDATE grab SET state = ?, output_path = ? WHERE id = ?")
            .bind(state)
            .bind(self.dir.join("downloads").join(title).display().to_string())
            .bind(id)
            .execute(self.state.store.pool())
            .await
            .unwrap();
        id
    }

    async fn dump(&self, body: Value) -> Value {
        let queued = self.send("POST", "/api/v3/queue/dump", body).await;
        assert_eq!(queued.status, 200, "{}", queued.body);
        finished_command(&self.state, queued.body["id"].as_i64().unwrap()).await
    }

    async fn grab_state(&self, id: i64) -> String {
        self.state.store.grab(id).await.unwrap().unwrap().state
    }
}

/// Everything under a folder: path, size, modified time.
fn listing(folder: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(folder) = stack.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let data = std::fs::metadata(&path).unwrap();
            if data.is_dir() { stack.push(path) } else { out.push((path, data.len(), data.modified().unwrap())) }
        }
    }
    out.sort();
    out
}

// ── The guard and the report ────────────────────────────────────────────────

/// Episode 10 linked to episode 1: both files stay, whoever asks, until the link is settled.
#[tokio::test]
async fn a_wrongly_linked_file_is_never_moved_or_deleted_as_a_duplicate() {
    let world = world("guard").await;
    world.season(&[10]).await;
    let wrong = world.file(50, "[Grp] Strike Witches 2 - 10 [BD 720p].mkv", 701).await;
    let right = world.library("[Grp] Strike Witches 2 - 01 [BD 720p].mkv");
    let refused = [
        ("POST", "/api/v3/duplicates/location/1050/move"),
        ("POST", "/api/v3/duplicates/location/1001/move"),
        ("DELETE", "/api/v3/duplicates/location/1050"),
        ("DELETE", "/api/v3/duplicates/location/1001"),
    ];
    for (method, route) in refused {
        let answer = api(&world.state, method, route, None).await;
        assert_eq!(answer.status, 409, "{method} {route}: {}", answer.body);
    }
    let done = world.command(json!({ "name": "MoveDuplicates" })).await;
    assert_eq!(done["message"], "Nothing to move", "{done}");
    world.set_handoff(json!({ "moveDuplicates": true })).await;
    let done = world.command(json!({ "name": "CheckLibraryFiles" })).await;
    assert!(done["message"].as_str().unwrap().contains("moved 0 duplicate file(s)"), "{done}");
    assert!(wrong.is_file() && right.is_file());

    let report = world.get("/api/v3/links/suspects").await;
    let found = &report["records"][0];
    assert_eq!(report["records"].as_array().unwrap().len(), 1, "{report}");
    assert_eq!(
        (found["fileId"].as_i64(), found["episode"]["number"].as_i64(), found["proposed"]["number"].as_i64()),
        (Some(50), Some(1), Some(10))
    );
    assert_eq!((found["confidence"].as_str(), report["counts"]["wholeEpisodes"].as_i64()), (Some("high"), Some(1)));
    let listed = world.get("/api/v3/duplicates").await;
    assert_eq!(listed[0]["checkLink"], true, "{listed}");

    // The user says the link is right: then it is a duplicate like any other, and the mark can be taken back.
    assert_eq!(world.send("PUT", "/api/v3/links/50", json!({ "correct": true })).await.status, 200);
    let report = world.get("/api/v3/links/suspects").await;
    assert_eq!((report["records"].as_array().unwrap().len(), report["marked"][0]["fileId"].as_i64()), (0, Some(50)), "{report}");
    assert_eq!(world.get("/api/v3/duplicates").await[0]["checkLink"], false);
    world.send("PUT", "/api/v3/links/50", json!({ "correct": false })).await;
    assert_eq!(world.get("/api/v3/links/suspects").await["records"].as_array().unwrap().len(), 1);
}

/// Shoko calls a v2 version 1; its name says otherwise, and it is the one that stays.
#[tokio::test]
async fn a_second_version_is_kept_over_its_original() {
    let world = world("version").await;
    world.season(&[3]).await;
    let old = world.file(31, "[Grp] Strike Witches 2 - 03 [BD 720p].mkv", 703).await;
    let new = world.file(32, "[Grp] Strike Witches 2 - 03v2 [BD 720p].mkv", 703).await;
    let listed = world.get("/api/v3/duplicates").await;
    let kept = listed[0]["files"].as_array().unwrap().iter().find(|file| file["keep"] == true).unwrap();
    assert_eq!((kept["shokoFileId"].as_i64(), kept["version"].as_i64()), (Some(32), Some(2)), "{listed}");
    world.command(json!({ "name": "MoveDuplicates" })).await;
    assert!(new.is_file() && !old.exists());
}

// ── Relinking ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_link_is_put_right_and_back() {
    let world = world("relink").await;
    world.season(&[10]).await;
    let path = world.file(50, "[Grp] Strike Witches 2 - 10 [BD 720p].mkv", 701).await;
    let before = world.release_of(&path).unwrap();
    let body = json!({ "eid": 710, "currentEid": 701, "size": SIZE, "ed2k": hash_of(&path) });

    // Nothing changes without an administrator's key, while Shoko deletes by itself, or when it is not what the user saw.
    world.shoko.0.lock().unwrap().admin = false;
    assert!(world.send("POST", "/api/v3/links/50/fix", body.clone()).await.body["message"].as_str().unwrap().contains("administrator"));
    world.shoko.0.lock().unwrap().admin = true;
    world.shoko.0.lock().unwrap().deletes = true;
    assert!(world.send("POST", "/api/v3/links/50/fix", body.clone()).await.body["message"].as_str().unwrap().contains("delete redundant"));
    world.shoko.0.lock().unwrap().deletes = false;
    let mut stale = body.clone();
    stale["currentEid"] = json!(702);
    assert_eq!(world.send("POST", "/api/v3/links/50/fix", stale).await.status, 409);
    assert_eq!(world.shoko.0.lock().unwrap().saves, 0);
    assert_eq!(world.release_of(&path), Some(before.clone()));

    // Shoko linking it elsewhere all the same is no success: the old record goes back.
    world.shoko.0.lock().unwrap().links_to = Some(705);
    let failed = world.send("POST", "/api/v3/links/50/fix", body.clone()).await;
    assert_eq!(failed.status, 400);
    assert!(failed.body["message"].as_str().unwrap().contains("old link was put back"), "{}", failed.body);
    assert_eq!(world.release_of(&path), Some(before.clone()));

    let fixed = world.send("POST", "/api/v3/links/50/fix", body).await;
    assert_eq!(fixed.status, 200, "{}", fixed.body);
    let now = world.release_of(&path).unwrap();
    assert_eq!(now["CrossReferences"], json!([{ "AnidbEpisodeID": 710, "AnidbAnimeID": 7, "PercentageStart": 0, "PercentageEnd": 100 }]));
    assert_eq!((&now["PreventRescan"], &now["Group"], &now["Source"]), (&json!(true), &before["Group"], &before["Source"]));
    assert_eq!(world.get("/api/v3/links/suspects").await["records"], json!([]));
    assert_eq!(world.get("/api/v3/duplicates").await, json!([]));
    assert_eq!(world.state.store.whole_files(710).await.unwrap(), [50]);
    let history = world.get("/api/v3/history?page=1&pageSize=20").await;
    let event = history["records"].as_array().unwrap().iter().find(|row| row["eventType"] == "fileRelinked").unwrap().clone();
    let undo = format!("/api/v3/links/changes/{}/undo", event["data"]["changeId"].as_str().unwrap());

    // Undone only while the link is the one the change made.
    let hash = hash_of(&path);
    world.shoko.0.lock().unwrap().releases.insert(hash.clone(), release(&hash, 7, 704));
    let refused = api(&world.state, "POST", &undo, None).await;
    assert_eq!((refused.status.as_u16(), refused.body["saved"].is_object()), (409, true), "{}", refused.body);
    world.shoko.0.lock().unwrap().releases.insert(hash, now);
    assert_eq!(api(&world.state, "POST", &undo, None).await.status, 200);
    assert_eq!(world.release_of(&path), Some(before));
    assert_eq!(world.state.store.whole_files(710).await.unwrap(), Vec::<i64>::new());
    assert_eq!(api(&world.state, "POST", &undo, None).await.status, 400, "once");
}

// ── The two folders ─────────────────────────────────────────────────────────

/// Both folders are listed whole and checked, and nothing in them changes.
#[tokio::test]
async fn files_are_listed_and_checked_without_touching_them() {
    let world = world("check").await;
    world.season(&[4, 10]).await;
    // Episode 4 has no air date, and a file linked to it by mistake holds episode 1.
    sqlx::query("UPDATE anidb_episode SET air_date = NULL WHERE eid = 704").execute(world.state.store.pool()).await.unwrap();
    world.state.library.refresh_status().await.unwrap();
    let put = |path: &str| video(&world.dir.join(path));
    put("duplicates/Strike Witches 2/[Grp] Strike Witches 2 - 10 [BD 720p].mkv");
    put("duplicates/Strike Witches 2/[Grp] Strike Witches 2 - 02 [BD 720p].mkv");
    put("dump/by hand/[Oth] Strike Witches 2 - 10 [BD 1080p].mkv");
    put("dump/[Oth] Strike Witches 2 - 04 [BD 1080p].m4v");
    put("dump/Holiday video.mkv");
    std::fs::write(world.dir.join("dump/notes.txt"), "no video").unwrap();
    std::os::unix::fs::symlink(world.dir.join("anime"), world.dir.join("dump/link")).unwrap();
    let before = (listing(&world.dir.join("dump/by hand")), listing(&world.dir.join("duplicates")));

    let page = world.get("/api/v3/dumpfolder").await;
    assert_eq!((page["folders"]["dump"]["count"].as_i64(), page["folders"]["duplicates"]["count"].as_i64()), (Some(3), Some(2)), "{page}");
    assert!(page["records"].as_array().unwrap().iter().all(|row| row["result"].is_null()), "not checked yet");

    let rows = world.check().await;
    let result = |rows: &HashMap<String, Value>, name: &str| {
        (rows[name]["result"].as_str().unwrap_or("").to_string(), rows[name]["episode"]["number"].as_i64())
    };
    let ten = "[Grp] Strike Witches 2 - 10 [BD 720p].mkv";
    let other = "[Oth] Strike Witches 2 - 10 [BD 1080p].mkv";
    assert_eq!(result(&rows, ten), ("wanted".into(), Some(10)), "{}", rows[ten]);
    assert_eq!(result(&rows, other), ("wanted".into(), Some(10)), "{}", rows[other]);
    assert_eq!(result(&rows, "[Grp] Strike Witches 2 - 02 [BD 720p].mkv"), ("inLibrary".into(), Some(2)));
    assert_eq!(result(&rows, "[Oth] Strike Witches 2 - 04 [BD 1080p].m4v"), ("wanted".into(), Some(4)), "no air date");
    assert_eq!(result(&rows, "Holiday video.mkv"), ("unidentified".into(), None));
    // One episode in both folders is one group, with the better file marked.
    assert_eq!((&rows[ten]["group"], &rows[other]["group"]), (&json!(710), &json!(710)));
    assert_eq!((&rows[ten]["best"], &rows[other]["best"]), (&json!(false), &json!(true)));
    assert_eq!(before, (listing(&world.dir.join("dump/by hand")), listing(&world.dir.join("duplicates"))));

    // "Already on disk" for one episode's search.
    let found = world.get("/api/v3/dumpfolder?episodeId=710").await;
    assert_eq!(found["records"].as_array().unwrap().len(), 2);

    // The library's episode 2 goes: the spare is wanted, without being identified again.
    let identified = |rows: Vec<sonoko_store::DumpFile>| rows.into_iter().find(|row| row.eid == Some(702)).unwrap().identified_at;
    let first = identified(world.state.store.dump_files().await.unwrap());
    world.shoko.0.lock().unwrap().files.remove(&2);
    world.state.store.forget_location(2, 1002).await.unwrap();
    world.state.library.refresh_status().await.unwrap();
    let rows = world.check().await;
    assert_eq!(result(&rows, "[Grp] Strike Witches 2 - 02 [BD 720p].mkv"), ("wanted".into(), Some(2)));
    assert_eq!(identified(world.state.store.dump_files().await.unwrap()), first);

    // Shoko has it, and the mirror does not know yet: it is in the library.
    let path = world.library("new.mkv");
    video(&path);
    let hash = hash_of(&path);
    {
        let mut shoko = world.shoko.0.lock().unwrap();
        shoko.releases.insert(hash.clone(), release(&hash, 7, 702));
        shoko.files.insert(77, ShokoFile { path, hash });
    }
    assert_eq!(result(&world.check().await, "[Grp] Strike Witches 2 - 02 [BD 720p].mkv"), ("inLibrary".into(), Some(2)));

    // A file that goes drops off; an unset folder leaves the other working.
    std::fs::remove_file(world.dir.join("duplicates/Strike Witches 2").join(ten)).unwrap();
    assert!(!world.rows().await.contains_key(ten));
    world.set_handoff(json!({ "duplicatesFolder": "" })).await;
    let page = world.get("/api/v3/dumpfolder").await;
    assert_eq!(
        (page["folders"]["duplicates"]["state"].as_str(), page["folders"]["dump"]["count"].as_i64()),
        (Some("unset"), Some(3)),
        "{page}"
    );
    world.set_handoff(json!({ "duplicatesFolder": "/not/there" })).await;
    assert_eq!(world.get("/api/v3/dumpfolder").await["folders"]["duplicates"]["state"], "missing");
}

/// The only file of an episode is linked there by mistake: the file outside waits for that link.
#[tokio::test]
async fn an_episode_held_by_a_wrong_link_is_wanted_after_the_fix() {
    let world = world("afterfix").await;
    world.season(&[1, 10]).await;
    world.file(50, "[Grp] Strike Witches 2 - 10 [BD 720p].mkv", 701).await;
    video(&world.dir.join("dump/[Grp] Strike Witches 2 - 01 [BD 720p].mkv"));
    let rows = world.check().await;
    let row = &rows["[Grp] Strike Witches 2 - 01 [BD 720p].mkv"];
    assert_eq!(row["result"], "afterLinkFix", "{row}");
    let refused = world.send("POST", "/api/v3/dumpfolder/restore", json!({ "items": [{ "id": row["id"], "eid": 701 }] })).await;
    assert_eq!(refused.body[0]["ok"], false, "{}", refused.body);

    // The link put right, it is wanted at once; and of two files for it, one coming back makes the other a spare.
    video(&world.dir.join("duplicates/[Oth] Strike Witches 2 - 01 [BD 480p].mkv"));
    world.check().await;
    let fixed = world.send("POST", "/api/v3/links/50/fix", json!({ "eid": 710, "currentEid": 701, "size": SIZE })).await;
    assert_eq!(fixed.status, 200, "{}", fixed.body);
    let rows = world.rows().await;
    assert!(rows.values().all(|row| row["result"] == "wanted"), "{rows:?}");
    let change = world.restore(&rows["[Grp] Strike Witches 2 - 01 [BD 720p].mkv"]).await;
    assert_eq!(change.state, "done", "{:?}", change.error);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(world.rows().await["[Oth] Strike Witches 2 - 01 [BD 480p].mkv"]["result"], "inLibrary");
}

#[tokio::test]
async fn a_dump_folder_that_overlaps_is_refused_when_set_and_when_used() {
    let world = world("overlap").await;
    let section = world.get("/api/v3/settings/handoff").await;
    for bad in ["anime/dump", "anime", ".", "duplicates/dump", "dump/../anime/x"] {
        let mut changed = section.clone();
        changed["dumpFolder"] = json!(world.dir.join(bad).display().to_string());
        let answer = world.send("PUT", "/api/v3/settings/handoff", changed).await;
        assert_eq!((answer.status.as_u16(), answer.body[0]["propertyName"].as_str()), (400, Some("dumpFolder")), "{bad}: {}", answer.body);
    }
    // Shoko takes the folder up later: nothing goes there any more.
    let id = world.grab("Strike.Witches.2.E10.mkv", &[710], "needs_target").await;
    video(&world.dir.join("downloads/Strike.Witches.2.E10.mkv"));
    let mut tx = world.state.store.begin().await.unwrap();
    let folder = FolderRow {
        id: 2,
        name: "New".into(),
        path: world.dir.join("dump").display().to_string(),
        drop_source: false,
        drop_destination: false,
    };
    sonoko_store::replace_folders(&mut tx, &[folder]).await.unwrap();
    tx.commit().await.unwrap();
    let refused = world.send("POST", "/api/v3/queue/dump", json!({ "ids": [id] })).await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert!(world.dir.join("downloads/Strike.Witches.2.E10.mkv").is_file());
}

// ── Back into the library ───────────────────────────────────────────────────

/// Strike Witches 2x10 was moved out as a second file of episode 1. It comes back with that link, under a new ID, and ends up
/// on episode 10. Undone, it is where it was, with the link it had.
#[tokio::test]
async fn a_file_comes_back_to_its_episode_and_can_go_again() {
    let world = world("restore").await;
    world.season(&[10]).await;
    let name = "[Grp] Strike Witches 2 - 10 [BD 720p].mkv";
    let home = world.file(50, name, 701).await;
    // Moved out the way 0.1.35 would have.
    world.send("PUT", "/api/v3/links/50", json!({ "correct": true })).await;
    assert_eq!(api(&world.state, "POST", "/api/v3/duplicates/location/1050/move", None).await.status, 200);
    world.send("PUT", "/api/v3/links/50", json!({ "correct": false })).await;
    let away = world.dir.join("duplicates/Strike Witches 2").join(name);
    let old = world.release_of(&away).unwrap();
    let row = world.check().await.remove(name).unwrap();
    assert_eq!(
        (row["result"].as_str(), row["episode"]["number"].as_i64(), row["originalPath"].as_str()),
        (Some("wanted"), Some(10), home.to_str())
    );

    let change = world.restore(&row).await;
    assert_eq!((change.state.as_str(), change.old_eids.clone()), ("done", vec![701]), "{:?}", change.error);
    assert!(home.is_file() && !away.exists());
    let id = change.shoko_file_id.unwrap();
    assert!(id > 500, "a new ID");
    assert_eq!(world.state.store.whole_files(710).await.unwrap(), [id]);
    assert_eq!(world.state.store.whole_files(701).await.unwrap(), [1]);
    assert!(world.rows().await.is_empty());

    let undo = format!("/api/v3/links/changes/{}/undo", change.id);
    let refused = api(&world.state, "POST", &undo, None).await;
    assert_eq!((refused.status.as_u16(), refused.body["onlyCopy"].as_bool()), (409, Some(true)), "{}", refused.body);
    assert!(home.is_file());
    // It cannot go back where a file has its folder's name. Then it also keeps the link that was put right.
    let folder = away.parent().unwrap();
    std::fs::remove_dir(folder).unwrap();
    std::fs::write(folder, "").unwrap();
    let stays = world.send("POST", &undo, json!({ "onlyCopy": true })).await;
    assert_eq!(stays.status, 400, "{}", stays.body);
    assert!(home.is_file());
    assert_eq!(world.release_of(&home).unwrap()["CrossReferences"][0]["AnidbEpisodeID"], 710);
    std::fs::remove_file(folder).unwrap();
    let undone = world.send("POST", &undo, json!({ "onlyCopy": true })).await;
    assert_eq!(undone.status, 200, "{}", undone.body);
    assert!(away.is_file() && !home.exists());
    assert_eq!(world.release_of(&away), Some(old));
    assert_eq!(world.state.store.whole_files(710).await.unwrap(), Vec::<i64>::new());
    assert_eq!(world.rows().await[name]["episode"]["number"], 10);
}

/// Cut off anywhere, a return goes on from where it was, with one copy of the file.
#[tokio::test]
async fn a_restart_goes_on_with_a_file_on_its_way() {
    let world = world("resume").await;
    world.season(&[10]).await;
    let name = "[Grp] Strike Witches 2 - 10 [BD 720p].mkv";
    let away = world.dir.join("duplicates/Strike Witches 2").join(name);
    video(&away);
    let row = world.check().await.remove(name).unwrap();
    // Shoko does not list it, and Sonoko stops right after the move.
    world.shoko.0.lock().unwrap().deaf = true;
    let item = json!({ "id": row["id"], "eid": 710 });
    world.send("POST", "/api/v3/dumpfolder/restore", json!({ "items": [item] })).await;
    let home = world.library(name);
    for _ in 0..250 {
        if home.is_file() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(home.is_file() && !away.exists());
    // As if it had been copied, and stopped before the original went and before the move was written down.
    std::fs::copy(&home, &away).unwrap();
    let time = std::fs::metadata(&home).unwrap().modified().unwrap();
    std::fs::File::options().write(true).open(&away).unwrap().set_modified(time).unwrap();
    sqlx::query("UPDATE link_change SET state = 'started'").execute(world.state.store.pool()).await.unwrap();
    assert_eq!(world.rows().await[name]["change"]["state"], "started");
    world.shoko.0.lock().unwrap().deaf = false;
    let change = world.settled().await;
    assert_eq!(change.state, "done", "{:?}", change.error);
    assert!(home.is_file() && !away.exists());
    assert_eq!(std::fs::read_dir(home.parent().unwrap()).unwrap().count(), 12, "one copy");
}

/// Shoko takes too long: the file stays in the library, waiting, and can be waited for again.
#[tokio::test]
async fn a_file_shoko_does_not_list_waits_and_can_be_tried_again() {
    let world = world("waiting").await;
    world.season(&[10]).await;
    let name = "[Grp] Strike Witches 2 - 10 [BD 720p].mkv";
    video(&world.dir.join("dump").join(name));
    let row = world.check().await.remove(name).unwrap();
    world.shoko.0.lock().unwrap().deaf = true;
    let item = json!({ "id": row["id"], "eid": 710 });
    world.send("POST", "/api/v3/dumpfolder/restore", json!({ "items": [item] })).await;
    for _ in 0..250 {
        if world.state.store.link_changes(1).await.unwrap()[0].state == "waiting" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    sqlx::query("UPDATE link_change SET moved_at = '2020-01-01T00:00:00Z'").execute(world.state.store.pool()).await.unwrap();
    let change = world.settled().await;
    assert_eq!(change.state, "waiting");
    let path = PathBuf::from(change.target_path.clone().unwrap());
    assert!(path.is_file(), "it stays in the library");
    assert!(world.rows().await[name]["change"]["error"].is_string());
    world.shoko.0.lock().unwrap().deaf = false;
    let again = world.send("POST", "/api/v3/dumpfolder/restore", json!({ "retry": [change.id] })).await;
    assert_eq!(again.body[0]["ok"], true, "{}", again.body);
    let change = world.settled().await;
    assert_eq!(change.state, "done", "{:?}", change.error);
    // Shoko knew nothing of it, so it got a record of its own; undone, it has none again.
    assert_eq!(world.release_of(&path).unwrap()["CrossReferences"][0]["AnidbEpisodeID"], 710);
    let undone = world.send("POST", &format!("/api/v3/links/changes/{}/undo", change.id), json!({ "onlyCopy": true })).await;
    assert_eq!(undone.status, 200, "{}", undone.body);
    assert_eq!(world.release_of(&world.dir.join("dump").join(name)), None);
}

/// A name that is taken, a changed file, and a Shoko that is away: nothing is lost, and nothing is written over.
#[tokio::test]
async fn nothing_is_lost_when_a_return_goes_wrong() {
    let world = world("trouble").await;
    world.season(&[9, 10]).await;
    let ten = "[Grp] Strike Witches 2 - 10 [BD 720p].mkv";
    let nine = "[Grp] Strike Witches 2 - 09 [BD 720p].mkv";
    for name in [nine, ten] {
        video(&world.dir.join("duplicates/Strike Witches 2").join(name));
    }
    let rows = world.check().await;
    // Something Shoko does not list has the name already.
    std::fs::write(world.library(ten), b"something else").unwrap();
    let change = world.restore(&rows[ten]).await;
    assert_eq!(change.state, "done", "{:?}", change.error);
    assert_eq!(std::fs::read(world.library(ten)).unwrap(), b"something else");
    assert!(world.library("[Grp] Strike Witches 2 - 10 [BD 720p] (2).mkv").is_file());
    // Changed since the check.
    let away = world.dir.join("duplicates/Strike Witches 2").join(nine);
    video(&away);
    let item = json!({ "items": [{ "id": rows[nine]["id"], "eid": 709 }] });
    let refused = world.send("POST", "/api/v3/dumpfolder/restore", item.clone()).await;
    assert!(refused.body[0]["message"].as_str().unwrap().contains("changed"), "{}", refused.body);
    world.check().await;
    // Shoko away.
    world.server.reset().await;
    let refused = world.send("POST", "/api/v3/dumpfolder/restore", item).await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert!(away.is_file() && !world.library(nine).exists());
}

// ── From the queue ──────────────────────────────────────────────────────────

/// Each state of the queue moves or skips as it should, and automatic search leaves the episodes alone.
#[tokio::test]
async fn downloads_are_set_aside_by_their_state() {
    let world = world("queue").await;
    world.season(&[4, 10, 11]).await;
    let finished = world.grab("Strike.Witches.2.S02E10.720p-GRP.mkv", &[710], "needs_target").await;
    video(&world.dir.join("downloads/Strike.Witches.2.S02E10.720p-GRP.mkv"));
    let (placed, verified) = (world.grab("placed", &[711], "placed").await, world.grab("verified", &[702], "verified").await);
    let downloading = world.grab("downloading", &[711], "downloading").await;
    sqlx::query("UPDATE grab SET client_removed = 0, client_status = 'downloading' WHERE id = ?")
        .bind(downloading)
        .execute(world.state.store.pool())
        .await
        .unwrap();
    // In Shoko's folder, linked to others than it was for: one file is its episode's only copy.
    let other = world.grab("other", &[711], "verified_other").await;
    let only = world.file(60, "Strike Witches 2 - 04 mystery.mkv", 704).await;
    let spare = world.file(61, "Strike Witches 2 - 05 mystery.mkv", 705).await;
    world.state.store.set_grab_shoko_files(other, &[60, 61]).await.unwrap();

    let ids = json!([finished, placed, verified, downloading, other]);
    let before = listing(&world.dir);
    let preview = world.send("POST", "/api/v3/queue/dump", json!({ "ids": ids, "preview": true })).await.body;
    let skips: Vec<Option<&str>> = preview["items"].as_array().unwrap().iter().map(|item| item["skip"].as_str()).collect();
    assert_eq!(
        skips,
        [None, Some("Shoko is still identifying it"), Some("Already imported"), Some("Still downloading"), None],
        "{preview}"
    );
    assert_eq!(
        (preview["items"][4]["kept"][0].as_str(), preview["size"].as_i64()),
        (Some("Strike Witches 2 - 04 mystery.mkv"), Some(2 * SIZE))
    );
    assert_eq!(listing(&world.dir), before, "a preview changes nothing");

    let done = world.dump(json!({ "ids": ids })).await;
    assert_eq!(done["status"], "completed", "{done}");
    let set_aside = world.dir.join("dump/Strike Witches 2");
    assert!(set_aside.join("Strike.Witches.2.S02E10.720p-GRP.mkv").is_file());
    assert!(only.is_file() && !spare.exists() && set_aside.join("Strike Witches 2 - 05 mystery.mkv").is_file());
    assert!(!world.shoko.0.lock().unwrap().files.contains_key(&61), "Shoko forgot it");
    let mut states = Vec::new();
    for id in [finished, placed, verified, downloading, other] {
        states.push(world.grab_state(id).await);
    }
    assert_eq!(states, ["dumped", "placed", "verified", "downloading", "dumped"]);
    let held = world.state.store.held_episodes().await.unwrap();
    assert_eq!(held, [710, 711].into());
    let history = world.get("/api/v3/history?page=1&pageSize=50").await.to_string();
    assert!(history.contains("sentToDump"), "{history}");

    // The hold goes with the user's word, or when the file is in the library.
    let rows = world.check().await;
    let row = &rows["Strike.Witches.2.S02E10.720p-GRP.mkv"];
    assert_eq!((row["result"].as_str(), row["searchHeld"].as_bool()), (Some("wanted"), Some(true)), "{row}");
    let change = world.restore(row).await;
    assert_eq!((change.kind.as_str(), change.state.as_str()), ("import", "done"), "{:?}", change.error);
    assert_eq!(world.state.store.held_episodes().await.unwrap(), [711].into());
    let id = &rows["Strike Witches 2 - 05 mystery.mkv"]["id"];
    world.send("PUT", &format!("/api/v3/dumpfolder/{id}"), json!({ "searchHeld": false })).await;
    assert!(world.state.store.held_episodes().await.unwrap().is_empty());
}

/// A batch whose files cannot all go: those that went are listed, the rest are where they were, and it stays in the queue.
#[tokio::test]
async fn a_batch_that_fails_half_way_stays_in_the_queue() {
    let world = world("batch").await;
    world.season(&[9, 10, 11]).await;
    let batch = "[Grp] Strike Witches 2 - 09-10 [BD 720p]";
    let id = world.grab(batch, &[709, 710], "needs_target").await;
    let folder = world.dir.join("downloads").join(batch);
    // The second name is as long as names get, and taken: the number added to it makes it too long to write.
    let long = format!("[Grp] Strike Witches 2 - 10 [BD 720p] [{}].mkv", "a".repeat(255 - 44));
    let (nine, ten) = (folder.join("[Grp] Strike Witches 2 - 09 [BD 720p].mkv"), folder.join(&long));
    video(&nine);
    video(&ten);
    let taken = world.dir.join("dump/Strike Witches 2").join(&long);
    std::fs::create_dir_all(taken.parent().unwrap()).unwrap();
    std::fs::write(&taken, b"taken").unwrap();
    let done = world.dump(json!({ "ids": [id] })).await;
    assert_eq!(done["status"], "failed", "{done}");
    assert_eq!(world.grab_state(id).await, "needs_target");
    assert!(ten.is_file() && !nine.exists() && world.rows().await.contains_key("[Grp] Strike Witches 2 - 09 [BD 720p].mkv"));
    assert_eq!(std::fs::read(&taken).unwrap(), b"taken");
    std::fs::remove_file(&taken).unwrap();
    world.dump(json!({ "ids": [id] })).await;
    assert_eq!(world.grab_state(id).await, "dumped");
    assert_eq!(world.rows().await.len(), 2);
    // Each holds back its own episode.
    let holds: Vec<Vec<i64>> = world.state.store.dump_files().await.unwrap().into_iter().map(|row| row.hold_eids).collect();
    assert!(holds.iter().flatten().collect::<std::collections::BTreeSet<_>>().len() == 2, "{holds:?}");
}

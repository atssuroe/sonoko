//! The job queue as the UI sees it: commands, scheduled tasks and backups.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{api, finished_command, state};
use serde_json::json;
use sonoko_api::{router, ui};
use tower::ServiceExt;

#[tokio::test]
async fn scheduled_tasks_are_listed_and_editable() {
    let state = state().await;
    let tasks = api(&state, "GET", "/api/v3/system/task", None).await.body;
    let names: Vec<&str> = tasks.as_array().unwrap().iter().map(|task| task["taskName"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "ShokoFullResync",
            "Housekeeping",
            "Backup",
            "RefreshIndexers",
            "CheckHealth",
            "MissingEpisodeSearch",
            "ClientPoll",
            "RssSync",
            "DeletedEpisodeSearch",
            "CheckLibraryFiles",
            "SyncShokoGroups",
            "CheckArtwork",
            "CheckMissingArtwork",
            "FollowArtworkSets",
            "FillArtwork",
            "SyncFranchiseCollections",
            "RefreshReleaseTimes"
        ]
    );
    assert_eq!(tasks[3]["interval"], 15);
    let resync = &tasks[0];
    assert_eq!((resync["name"].as_str(), resync["interval"].as_i64()), (Some("Shoko Full Re-sync"), Some(1440)));
    assert!(resync["nextExecution"].as_str().unwrap().contains("T04:00:00"));
    assert_eq!(tasks[2]["interval"], 7 * 1440);
    assert_eq!((tasks[5]["enabled"].as_bool(), tasks[5]["interval"].as_i64()), (Some(false), Some(1440)));

    // Only the optional tasks can be switched off; the others can still change their interval.
    let optional: Vec<&str> =
        tasks.as_array().unwrap().iter().filter(|task| task["canDisable"] == true).map(|task| task["taskName"].as_str().unwrap()).collect();
    assert_eq!(
        optional,
        [
            "Backup",
            "MissingEpisodeSearch",
            "RssSync",
            "DeletedEpisodeSearch",
            "CheckLibraryFiles",
            "SyncShokoGroups",
            "CheckArtwork",
            "CheckMissingArtwork",
            "FollowArtworkSets",
            "FillArtwork",
            "SyncFranchiseCollections"
        ]
    );
    let edited = api(&state, "PUT", "/api/v3/system/task/3", Some(json!({ "interval": 720, "enabled": false }))).await;
    assert_eq!(edited.status, StatusCode::OK);
    assert_eq!((edited.body["interval"].as_i64(), edited.body["enabled"].as_bool()), (Some(720), Some(false)));
    assert!(edited.body["nextExecution"].is_null());
    let refused = api(&state, "PUT", "/api/v3/system/task/2", Some(json!({ "interval": 720, "enabled": false }))).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(refused.body["message"], "Housekeeping keeps Sonoko working and cannot be switched off");
    let edited = api(&state, "PUT", "/api/v3/system/task/2", Some(json!({ "interval": 720 }))).await;
    assert_eq!((edited.status, edited.body["interval"].as_i64()), (StatusCode::OK, Some(720)));
    // Switching Missing Episode Search on gives it a next run.
    let on = api(&state, "PUT", "/api/v3/system/task/6", Some(json!({ "interval": 1440, "enabled": true }))).await.body;
    assert_eq!(
        (on["taskName"].as_str(), on["enabled"].as_bool(), on["nextExecution"].is_string()),
        (Some("MissingEpisodeSearch"), Some(true), true)
    );
    assert_eq!(api(&state, "PUT", "/api/v3/system/task/2", Some(json!({ "interval": 1 }))).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(api(&state, "GET", "/api/v3/system/task/99", None).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn commands_run_as_jobs_and_tasks_run_now() {
    let state = state().await;
    // Housekeeping is a task: running it by hand records the task's last run.
    let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "Housekeeping" }))).await;
    assert_eq!(started.status, StatusCode::CREATED);
    assert_eq!(started.body["commandName"], "Housekeeping");
    let done = finished_command(&state, started.body["id"].as_i64().unwrap()).await;
    assert_eq!((done["status"].as_str(), done["result"].as_str()), (Some("completed"), Some("successful")), "{done}");
    assert!(done["message"].as_str().unwrap().starts_with("Removed 0 old jobs"));
    assert!(done["duration"].as_str().unwrap().starts_with("00:00:"));
    let task = api(&state, "GET", "/api/v3/system/task/2", None).await.body;
    assert!(task["lastExecution"].is_string(), "{task}");

    // Without Shoko the re-sync fails for now and waits to be tried again.
    let resync = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "ShokoFullResync" }))).await.body;
    let mut retrying = json!(null);
    for _ in 0..100 {
        retrying = api(&state, "GET", &format!("/api/v3/command/{}", resync["id"]), None).await.body;
        if retrying["attempts"] == 1 && retrying["status"] == "queued" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(retrying["message"], "Will retry: Shoko is not configured", "{retrying}");
    // A queued command can be cancelled; a finished one cannot.
    let cancelled = api(&state, "DELETE", &format!("/api/v3/command/{}", resync["id"]), None).await.body;
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/command/{}", done["id"]), None).await.status, StatusCode::BAD_REQUEST);

    let unknown = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "RenameFiles" }))).await.body;
    assert_eq!(
        (unknown["status"].as_str(), unknown["message"].as_str()),
        (Some("failed"), Some("RenameFiles is not available in Sonoko yet"))
    );
    let listed = api(&state, "GET", "/api/v3/command", None).await.body;
    assert_eq!(listed.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn backups_are_made_listed_downloaded_and_deleted() {
    let state = state().await;
    for _ in 0..2 {
        let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "Backup" }))).await.body;
        let done = finished_command(&state, started["id"].as_i64().unwrap()).await;
        assert_eq!(done["status"], "completed", "{done}");
        // Backup names carry the time to the second.
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    }
    let backups = api(&state, "GET", "/api/v3/system/backup", None).await.body;
    let backups = backups.as_array().unwrap();
    assert_eq!(backups.len(), 2);
    assert_eq!(backups[0]["type"], "manual");
    let path = backups[0]["path"].as_str().unwrap().to_string();
    assert!(path.starts_with("/backup/manual/sonoko_backup_v0.2.0_") && path.ends_with(".db"));

    // The download needs the session cookie, and is a SQLite database.
    let get = |cookie: Option<String>| {
        let mut request = Request::builder().uri(&path);
        if let Some(cookie) = cookie {
            request = request.header("Cookie", cookie);
        }
        router(state.clone()).oneshot(request.body(Body::empty()).unwrap())
    };
    assert_eq!(get(None).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let response = get(Some(format!("{}={}", ui::COOKIE, sonoko_api::auth::key_session_token(&state)))).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 26).await.unwrap();
    assert!(bytes.starts_with(b"SQLite format 3\0"));

    let id = backups[0]["id"].as_i64().unwrap();
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/system/backup/{id}"), None).await.status, StatusCode::OK);
    assert_eq!(api(&state, "GET", "/api/v3/system/backup", None).await.body.as_array().unwrap().len(), 1);
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/system/backup/{id}"), None).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_backup_is_restored_through_a_staged_file_and_a_restart() {
    let state = state().await;
    let started = api(&state, "POST", "/api/v3/command", Some(json!({ "name": "Backup" }))).await.body;
    finished_command(&state, started["id"].as_i64().unwrap()).await;
    let backup = api(&state, "GET", "/api/v3/system/backup", None).await.body[0].clone();
    let staged = std::path::PathBuf::from(&state.info.app_data).join("sonoko.db.restore");

    let restored = api(&state, "POST", &format!("/api/v3/system/backup/restore/{}", backup["id"]), None).await;
    assert_eq!(restored.status, StatusCode::OK, "{}", restored.body);
    assert_eq!(restored.body["restartRequired"], true);
    assert!(staged.exists());
    assert_eq!(api(&state, "POST", "/api/v3/system/backup/restore/1", None).await.status, StatusCode::NOT_FOUND);

    // Uploads: a real backup is staged, anything else refused.
    let upload = |bytes: Vec<u8>| {
        let boundary = "sonoko-boundary";
        let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"restore\"; filename=\"b.db\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        body.extend(bytes);
        body.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
        let request = Request::builder()
            .method("POST")
            .uri("/api/v3/system/backup/restore/upload")
            .header("X-Api-Key", common::KEY)
            .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
            .body(Body::from(body))
            .unwrap();
        router(state.clone()).oneshot(request)
    };
    assert_eq!(upload(b"not a database".to_vec()).await.unwrap().status(), StatusCode::BAD_REQUEST);
    std::fs::remove_file(&staged).unwrap();
    let file =
        std::path::Path::new(&state.info.app_data).join("Backups").join(backup["path"].as_str().unwrap().trim_start_matches("/backup/"));
    assert_eq!(upload(std::fs::read(&file).unwrap()).await.unwrap().status(), StatusCode::OK);
    assert!(staged.exists());

    assert!(!state.control.restart_requested());
    assert_eq!(api(&state, "POST", "/api/v3/system/restart", None).await.status, StatusCode::OK);
    tokio::time::timeout(std::time::Duration::from_secs(2), state.control.restarting()).await.unwrap();
    assert!(state.control.restart_requested());
}

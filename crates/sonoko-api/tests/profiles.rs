//! Profiles and custom formats as Sonarr's settings pages use them.

mod common;

use axum::http::StatusCode;
use common::{api, state};
use serde_json::{Value, json};

#[tokio::test]
async fn a_new_database_has_the_default_profiles_and_formats() {
    let state = state().await;
    let profiles = api(&state, "GET", "/api/v3/qualityprofile", None).await.body;
    let names: Vec<&str> = profiles.as_array().unwrap().iter().map(|profile| profile["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Any", "HD-1080p"]);
    assert_eq!(profiles[0]["id"], 1);
    let formats = api(&state, "GET", "/api/v3/customformat", None).await.body;
    assert_eq!(formats.as_array().unwrap().len(), 10);
    // Every format is scored in every profile; the negative defaults keep their releases out.
    let raw = formats.as_array().unwrap().iter().find(|format| format["name"] == "Raw/Hardsub").unwrap();
    let score = profiles[1]["formatItems"].as_array().unwrap().iter().find(|item| item["format"] == raw["id"]).unwrap();
    assert_eq!((score["name"].as_str(), score["score"].as_i64()), (Some("Raw/Hardsub"), Some(-10000)));
    assert_eq!(profiles[1]["formatItems"].as_array().unwrap().len(), 10);
    // A seeded release-title condition carries Sonarr's field schema.
    let field = &raw["specifications"][0]["fields"][0];
    assert_eq!((field["name"].as_str(), field["type"].as_str()), (Some("value"), Some("textbox")));
    assert_eq!(field["label"], "Regular Expression");
    let delays = api(&state, "GET", "/api/v3/delayprofile", None).await.body;
    assert_eq!(delays.as_array().unwrap().len(), 1);
    // Seeding twice adds nothing.
    sonoko_api::seed_defaults(&state.store).await.unwrap();
    assert_eq!(api(&state, "GET", "/api/v3/qualityprofile", None).await.body.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn quality_definitions_follow_the_bibles_ladder_and_save_sizes() {
    let state = state().await;
    let definitions = api(&state, "GET", "/api/v3/qualitydefinition", None).await.body;
    let definitions = definitions.as_array().unwrap();
    assert_eq!(definitions.len(), 22);
    let position = |name: &str| definitions.iter().position(|definition| definition["quality"]["name"] == name).unwrap();
    assert!(position("WEBDL-720p") < position("HDTV-1080p"), "the bible puts WEB-720p below HDTV-1080p");
    assert!(position("Bluray-1080p Remux") < position("WEBDL-2160p"));
    assert_eq!(definitions[0]["quality"], json!({ "id": 0, "name": "Unknown", "source": "unknown", "resolution": 0 }));
    assert_eq!(api(&state, "GET", "/api/v3/qualitydefinition/limits", None).await.body, json!({ "min": 0.0, "max": 1000.0 }));

    let mut changed = definitions.to_vec();
    let bd = position("Bluray-1080p");
    changed[bd]["title"] = json!("BD 1080p");
    changed[bd]["minSize"] = json!(10);
    // Sonarr's Quality page saves every row with PUT /qualitydefinition; older UIs use /qualitydefinition/update.
    let saved = api(&state, "PUT", "/api/v3/qualitydefinition", Some(json!(changed))).await;
    assert_eq!(saved.status, StatusCode::ACCEPTED);
    let saved = api(&state, "PUT", "/api/v3/qualitydefinition/update", Some(json!(changed))).await;
    assert_eq!(saved.status, StatusCode::ACCEPTED);
    let one = api(&state, "GET", &format!("/api/v3/qualitydefinition/{}", bd + 1), None).await.body;
    assert_eq!((one["title"].as_str(), one["minSize"].as_f64()), (Some("BD 1080p"), Some(10.0)));
    let bad =
        api(&state, "PUT", &format!("/api/v3/qualitydefinition/{}", bd + 1), Some(json!({ "id": 0, "minSize": 50, "maxSize": 20 }))).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert!(bad.body[0]["errorMessage"].is_string());
}

#[tokio::test]
async fn quality_profiles_are_made_from_the_schema_validated_and_guarded() {
    let state = state().await;
    let mut profile = api(&state, "GET", "/api/v3/qualityprofile/schema", None).await.body;
    profile["name"] = json!("Anime BD");
    // Nothing allowed yet.
    assert_eq!(api(&state, "POST", "/api/v3/qualityprofile", Some(profile.clone())).await.status, StatusCode::BAD_REQUEST);
    for item in profile["items"].as_array_mut().unwrap() {
        if item["quality"]["name"] == "Bluray-1080p" {
            item["allowed"] = json!(true);
        }
    }
    profile["cutoff"] = json!(7);
    let created = api(&state, "POST", "/api/v3/qualityprofile", Some(profile.clone())).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = created.body["id"].as_i64().unwrap();
    assert_eq!(created.body["formatItems"].as_array().unwrap().len(), 10);
    // Names are unique, ignoring case.
    profile["name"] = json!("anime bd");
    let duplicate = api(&state, "POST", "/api/v3/qualityprofile", Some(profile)).await;
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);

    let mut edited = created.body.clone();
    edited["upgradeAllowed"] = json!(true);
    edited["formatItems"][0]["score"] = json!(25);
    let saved = api(&state, "PUT", &format!("/api/v3/qualityprofile/{id}"), Some(edited)).await;
    assert_eq!(saved.status, StatusCode::ACCEPTED);
    let read = api(&state, "GET", &format!("/api/v3/qualityprofile/{id}"), None).await.body;
    assert_eq!((read["upgradeAllowed"].as_bool(), read["formatItems"][0]["score"].as_i64()), (Some(true), Some(25)));

    // A franchise can use it, and then it cannot be deleted.
    let franchise = seed_franchise(&state).await;
    let moved = api(&state, "PUT", &format!("/api/v3/series/{franchise}"), Some(json!({ "qualityProfileId": id }))).await;
    assert_eq!(moved.body["qualityProfileId"], id, "{}", moved.body);
    assert_eq!(
        api(&state, "PUT", &format!("/api/v3/series/{franchise}"), Some(json!({ "qualityProfileId": 99 }))).await.status,
        StatusCode::BAD_REQUEST
    );
    let refused = api(&state, "DELETE", &format!("/api/v3/qualityprofile/{id}"), None).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(refused.body["message"].as_str().unwrap().contains("used by 1"));
    api(&state, "PUT", &format!("/api/v3/series/{franchise}"), Some(json!({ "qualityProfileId": 1 }))).await;
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/qualityprofile/{id}"), None).await.status, StatusCode::OK);
}

async fn seed_franchise(state: &sonoko_api::AppState) -> i64 {
    let mut tx = state.store.begin().await.unwrap();
    let anime = sonoko_store::AnimeRow {
        aid: 1,
        kind: "tv_series".into(),
        main_title: "Hoshizora Relay".into(),
        eps_regular: Some(12),
        start_date: Some("2010-01-01".into()),
        end_date: None,
        restricted: false,
        description: None,
        poster_url: None,
        shoko_series_id: None,
        titles: vec![],
    };
    sonoko_store::upsert_anime(&mut tx, &anime).await.unwrap();
    tx.commit().await.unwrap();
    match state.library.add(1, sonoko_library::AddOptions::default()).await.unwrap() {
        sonoko_library::Added::Created(outcome) => outcome.franchise_id,
        other => panic!("not added: {other:?}"),
    }
}

#[tokio::test]
async fn custom_formats_import_trash_json_and_offer_a_schema() {
    let state = state().await;
    let schema = api(&state, "GET", "/api/v3/customformat/schema", None).await.body;
    let kinds: Vec<&str> = schema.as_array().unwrap().iter().map(|kind| kind["implementation"].as_str().unwrap()).collect();
    assert_eq!(kinds.len(), 10);
    assert!(kinds.contains(&"AnidbGroupSpecification") && kinds.contains(&"GroupCrcKnownSpecification"));
    let title = &schema[0];
    assert_eq!(title["implementation"], "ReleaseTitleSpecification");
    let presets: Vec<&str> = title["presets"].as_array().unwrap().iter().map(|preset| preset["name"].as_str().unwrap()).collect();
    assert!(presets.contains(&"x265") && presets.contains(&"HEVC: HEVC"), "{presets:?}");
    let source = schema.as_array().unwrap().iter().find(|kind| kind["implementation"] == "SourceSpecification").unwrap();
    assert_eq!(source["fields"][0]["selectOptions"][6], json!({ "value": 6, "name": "Bluray", "order": 6 }));

    // A TRaSH Guides export, pasted as it is.
    let trash = json!({
        "trash_id": "abc",
        "name": "Anime Web Tier 01",
        "includeCustomFormatWhenRenaming": false,
        "specifications": [
            { "name": "SubsPlease", "implementation": "ReleaseGroupSpecification", "negate": false, "required": false, "fields": { "value": "^(SubsPlease)$" } },
            { "name": "Not 720p", "implementation": "ResolutionSpecification", "negate": true, "required": true, "fields": { "value": 720 } },
        ],
    });
    let created = api(&state, "POST", "/api/v3/customformat", Some(trash.clone())).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = created.body["id"].as_i64().unwrap();
    assert_eq!(created.body["specifications"][1]["fields"][0]["value"], 720);
    assert_eq!(created.body["specifications"][1]["negate"], true);
    assert_eq!(api(&state, "POST", "/api/v3/customformat", Some(trash)).await.status, StatusCode::BAD_REQUEST);
    // It joins every profile at score 0.
    let profile = api(&state, "GET", "/api/v3/qualityprofile/1", None).await.body;
    let scored = |profile: &Value| profile["formatItems"].as_array().unwrap().iter().any(|item| item["format"] == id);
    assert!(scored(&profile));

    // Sonarr's API shape works for edits; a broken regex is refused.
    let mut edited = created.body.clone();
    edited["specifications"][0]["fields"][0]["value"] = json!("(");
    let refused = api(&state, "PUT", &format!("/api/v3/customformat/{id}"), Some(edited.clone())).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(refused.body[0]["errorMessage"].as_str().unwrap().contains("does not compile"));
    edited["specifications"][0]["fields"][0]["value"] = json!("^(SubsPlease|Erai-raws)$");
    assert_eq!(api(&state, "PUT", &format!("/api/v3/customformat/{id}"), Some(edited)).await.status, StatusCode::ACCEPTED);

    let bulk = api(&state, "PUT", "/api/v3/customformat/bulk", Some(json!({ "ids": [id], "includeCustomFormatWhenRenaming": true }))).await;
    assert_eq!(bulk.body[0]["includeCustomFormatWhenRenaming"], true);
    assert_eq!(api(&state, "DELETE", &format!("/api/v3/customformat/{id}"), None).await.status, StatusCode::OK);
    assert!(!scored(&api(&state, "GET", "/api/v3/qualityprofile/1", None).await.body));
}

#[tokio::test]
async fn release_and_delay_profiles() {
    let state = state().await;
    let release = api(&state, "POST", "/api/v3/releaseprofile", Some(json!({ "name": "No dubs", "ignored": ["Dub"], "tags": [] }))).await;
    assert_eq!(release.status, StatusCode::CREATED);
    assert_eq!(release.body["ignored"], json!(["Dub"]));
    assert_eq!(api(&state, "POST", "/api/v3/releaseprofile", Some(json!({ "name": "Empty" }))).await.status, StatusCode::BAD_REQUEST);

    let tag = api(&state, "POST", "/api/v3/tag", Some(json!({ "label": "slow" }))).await.body["id"].as_i64().unwrap();
    let mut ids = Vec::new();
    for delay in [60, 120] {
        let added = api(&state, "POST", "/api/v3/delayprofile", Some(json!({ "usenetDelay": delay, "tags": [tag] }))).await;
        assert_eq!(added.status, StatusCode::CREATED, "{}", added.body);
        ids.push(added.body["id"].as_i64().unwrap());
    }
    // Untagged extra profiles are refused; the default stays last and cannot go.
    assert_eq!(api(&state, "POST", "/api/v3/delayprofile", Some(json!({ "usenetDelay": 5 }))).await.status, StatusCode::BAD_REQUEST);
    let order = |profiles: &Value| profiles.as_array().unwrap().iter().map(|profile| profile["id"].as_i64().unwrap()).collect::<Vec<_>>();
    assert_eq!(order(&api(&state, "GET", "/api/v3/delayprofile", None).await.body), [ids[0], ids[1], 1]);
    let moved = api(&state, "PUT", &format!("/api/v3/delayprofile/reorder/{}", ids[1]), None).await.body;
    assert_eq!(order(&moved), [ids[1], ids[0], 1]);
    let back = api(&state, "PUT", &format!("/api/v3/delayprofile/reorder/{}?after={}", ids[1], ids[0]), None).await.body;
    assert_eq!(order(&back), [ids[0], ids[1], 1]);
    assert_eq!(api(&state, "DELETE", "/api/v3/delayprofile/1", None).await.status, StatusCode::BAD_REQUEST);
    let default =
        api(&state, "PUT", "/api/v3/delayprofile/1", Some(json!({ "torrentDelay": 30, "preferredProtocol": "torrent" }))).await.body;
    assert_eq!((default["torrentDelay"].as_i64(), default["order"].as_i64()), (Some(30), Some(i64::from(i32::MAX))));
}

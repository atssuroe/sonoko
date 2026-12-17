//! Connect: webhook and Discord notifications, their settings and their test sends.

mod common;

use common::{api, state};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn webhook(server: &MockServer, name: &str) -> Value {
    json!({
        "name": name,
        "implementation": "Webhook",
        "onGrab": true,
        "onDownload": true,
        "onHealthIssue": true,
        "tags": [],
        "fields": [
            { "name": "url", "value": format!("{}/hook", server.uri()) },
            { "name": "method", "value": 1 },
            { "name": "username", "value": "sonoko" },
            { "name": "password", "value": "hunter2" },
        ],
    })
}

fn field<'a>(resource: &'a Value, name: &str) -> &'a Value {
    &resource["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap()["value"]
}

#[tokio::test]
async fn the_schema_offers_webhook_and_discord_with_sonokos_triggers() {
    let state = state().await;
    let schema = api(&state, "GET", "/api/v3/notification/schema", None).await.body;
    let kinds: Vec<&str> = schema.as_array().unwrap().iter().map(|kind| kind["implementation"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["Webhook", "Discord"]);
    let hook = &schema[0];
    for supported in [
        "supportsOnGrab",
        "supportsOnDownload",
        "supportsOnManualInteractionRequired",
        "supportsOnDownloadFailure",
        "supportsOnHealthIssue",
    ] {
        assert_eq!(hook[supported], true, "{supported}");
    }
    for unsupported in
        ["supportsOnRename", "supportsOnSeriesAdd", "supportsOnHealthRestored", "supportsOnApplicationUpdate", "supportsOnUpgrade"]
    {
        assert_eq!(hook[unsupported], false, "{unsupported}");
    }
    // The UI's path for the same resource.
    assert_eq!(api(&state, "GET", "/api/v3/connection/schema", None).await.body, schema);
}

#[tokio::test]
async fn a_webhook_is_tested_saved_masked_and_deleted() {
    let state = state().await;
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/hook"))
        .and(header("authorization", "Basic c29ub2tvOmh1bnRlcjI="))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    // Saving tests first: the test payload goes out.
    let added = api(&state, "POST", "/api/v3/notification", Some(webhook(&server, "Hook"))).await;
    assert_eq!(added.status, 201, "{}", added.body);
    let sent = server.received_requests().await.unwrap();
    assert_eq!(sent.len(), 1);
    let payload: Value = serde_json::from_slice(&sent[0].body).unwrap();
    assert_eq!((payload["eventType"].as_str(), payload["instanceName"].as_str()), (Some("Test"), Some("Sonoko")));
    assert_eq!(payload["episodes"][0]["anidbEpisodeId"], 123);

    let id = added.body["id"].as_i64().unwrap();
    assert_eq!(field(&added.body, "password"), "********");
    assert_eq!((added.body["onGrab"].as_bool(), added.body["onManualInteractionRequired"].as_bool()), (Some(true), Some(false)));
    let listed = api(&state, "GET", "/api/v3/connection", None).await.body;
    assert_eq!(listed.as_array().unwrap().len(), 1);

    // Saving again with the mask keeps the password (the mock still wants it).
    let mut edit = added.body.clone();
    edit["onDownloadFailure"] = json!(true);
    let edited = api(&state, "PUT", &format!("/api/v3/notification/{id}"), Some(edit.clone())).await;
    assert_eq!(edited.status, 202, "{}", edited.body);
    assert_eq!(edited.body["onDownloadFailure"], true);
    let tested = api(&state, "POST", "/api/v3/notification/test", Some(edit)).await;
    assert_eq!(tested.status, 200, "{}", tested.body);

    // A name is unique, and a failing test is reported on the URL field; forceSave saves anyway.
    let again = api(&state, "POST", "/api/v3/notification", Some(webhook(&server, "hook"))).await;
    assert_eq!((again.status.as_u16(), again.body[0]["propertyName"].as_str()), (400, Some("name")));
    let mut broken = webhook(&server, "Broken");
    broken["fields"][0]["value"] = json!(format!("{}/missing", server.uri()));
    let refused = api(&state, "POST", "/api/v3/notification", Some(broken.clone())).await;
    assert_eq!((refused.status.as_u16(), refused.body[0]["propertyName"].as_str()), (400, Some("url")));
    assert!(refused.body[0]["errorMessage"].as_str().unwrap().contains("HTTP 404"), "{}", refused.body);
    let forced = api(&state, "POST", "/api/v3/notification?forceSave=true", Some(broken)).await;
    assert_eq!(forced.status, 201);
    let all = api(&state, "POST", "/api/v3/notification/testall", None).await.body;
    let valid: Vec<bool> = all.as_array().unwrap().iter().map(|result| result["isValid"].as_bool().unwrap()).collect();
    assert_eq!(valid, [false, true], "{all}");

    let mut bad = webhook(&server, "Nowhere");
    bad["fields"][0]["value"] = json!("not a url");
    let invalid = api(&state, "POST", "/api/v3/notification?forceSave=true", Some(bad)).await;
    assert_eq!((invalid.status.as_u16(), invalid.body[0]["propertyName"].as_str()), (400, Some("url")));
    let mut other = webhook(&server, "Email");
    other["implementation"] = json!("Email");
    assert_eq!(api(&state, "POST", "/api/v3/notification", Some(other)).await.status, 400);

    assert_eq!(api(&state, "DELETE", &format!("/api/v3/notification/{id}"), None).await.status, 200);
    assert_eq!(api(&state, "GET", &format!("/api/v3/notification/{id}"), None).await.status, 404);
}

#[tokio::test]
async fn discord_gets_an_embed() {
    let state = state().await;
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/api/webhooks/1/token")).respond_with(ResponseTemplate::new(204)).mount(&server).await;
    let body = json!({
        "name": "Discord",
        "implementation": "Discord",
        "onGrab": true,
        "tags": [],
        "fields": [
            { "name": "webHookUrl", "value": format!("{}/api/webhooks/1/token", server.uri()) },
            { "name": "username", "value": "Sonoko" },
            { "name": "avatar", "value": "" },
        ],
    });
    let added = api(&state, "POST", "/api/v3/notification", Some(body)).await;
    assert_eq!(added.status, 201, "{}", added.body);
    let sent: Value = serde_json::from_slice(&server.received_requests().await.unwrap()[0].body).unwrap();
    assert_eq!(sent["username"], "Sonoko");
    assert_eq!(sent["embeds"][0]["title"], "Test message");
}

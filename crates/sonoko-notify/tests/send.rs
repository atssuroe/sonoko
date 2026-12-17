use std::time::Duration;

use serde_json::json;
use sonoko_notify::{Discord, Embed, EmbedField, NotifyError, Webhook, WebhookMethod, colors};
use url::Url;
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn url(server: &MockServer, route: &str) -> Url {
    Url::parse(&format!("{}{route}", server.uri())).unwrap()
}

#[tokio::test]
async fn the_webhook_posts_json_with_basic_auth() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/hook"))
        .and(header("authorization", "Basic dXNlcjpwYXNz"))
        .and(body_json(json!({ "eventType": "Test" })))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let hook =
        Webhook { url: url(&server, "/hook"), method: WebhookMethod::Put, username: Some("user".into()), password: Some("pass".into()) };
    hook.send(&json!({ "eventType": "Test" })).await.unwrap();
}

#[tokio::test]
async fn webhook_failures_say_what_the_service_answered() {
    let server = MockServer::start().await;
    Mock::given(path("/bad")).respond_with(ResponseTemplate::new(400).set_body_string("no such hook")).mount(&server).await;
    Mock::given(path("/down")).respond_with(ResponseTemplate::new(503)).mount(&server).await;
    let send = |route: &str| {
        let hook = Webhook { url: url(&server, route), method: WebhookMethod::Post, username: None, password: None };
        async move { hook.send(&json!({})).await.unwrap_err() }
    };
    let bad = send("/bad").await;
    assert!(bad.to_string().ends_with("answered HTTP 400: no such hook"), "{bad}");
    assert!(!bad.is_temporary());
    assert!(send("/down").await.is_temporary());

    let nowhere = Webhook { url: Url::parse("http://127.0.0.1:1/x").unwrap(), method: WebhookMethod::Post, username: None, password: None };
    let error = nowhere.send(&json!({})).await.unwrap_err();
    assert!(matches!(error, NotifyError::Transport { .. }) && error.is_temporary());
}

#[tokio::test]
async fn discord_gets_embeds_and_its_rate_limit_is_read() {
    let server = MockServer::start().await;
    let embed =
        Embed { title: "Grabbed".into(), color: colors::STANDARD, fields: vec![EmbedField::new("Quality", "", true)], ..Embed::default() };
    Mock::given(method("POST"))
        .and(path("/api/webhooks/1/abc"))
        .and(body_json(json!({
            "username": "Sonoko",
            "embeds": [{ "title": "Grabbed", "color": 0x7289DA, "fields": [{ "name": "Quality", "value": "-", "inline": true }] }],
        })))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/webhooks/2/busy"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({ "message": "You are being rate limited.", "retry_after": 1.5 })))
        .mount(&server)
        .await;
    let discord = Discord { url: url(&server, "/api/webhooks/1/abc"), username: Some("Sonoko".into()), avatar: None };
    discord.send(None, std::slice::from_ref(&embed)).await.unwrap();
    let busy = Discord { url: url(&server, "/api/webhooks/2/busy"), username: None, avatar: None };
    match busy.send(None, &[embed]).await.unwrap_err() {
        NotifyError::RateLimited { retry_after, .. } => assert_eq!(retry_after, Duration::from_millis(1500)),
        other => panic!("{other}"),
    }
}

#[test]
fn long_fields_are_cut_to_what_discord_takes() {
    let field = EmbedField::new("Files", "x".repeat(2000), false);
    assert_eq!(field.value.chars().count(), 1024);
    assert!(field.value.ends_with("..."));
}

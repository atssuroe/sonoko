//! Signing in with an account: the first-run setup, bcrypt sign-in, signed cookies, password changes, local
//! addresses and regenerating the API key.

mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use common::{api, state};
use serde_json::json;
use sonoko_api::{AppState, UiSource, router};
use tower::ServiceExt;

struct Answer {
    status: StatusCode,
    location: String,
    cookie: Option<String>,
}

async fn send(state: &AppState, method: &str, uri: &str, cookie: Option<&str>, form: Option<&str>, peer: Option<&str>) -> Answer {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let body = match form {
        Some(form) => {
            request = request.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
            Body::from(form.to_string())
        }
        None => Body::empty(),
    };
    let mut request = request.body(body).unwrap();
    if let Some(peer) = peer {
        request.extensions_mut().insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
    }
    let response = router(state.clone()).oneshot(request).await.unwrap();
    let headers = response.headers().clone();
    Answer {
        status: response.status(),
        location: headers.get(header::LOCATION).and_then(|value| value.to_str().ok()).unwrap_or("").to_string(),
        cookie: headers
            .get(header::SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.split(';').next().unwrap().to_string()),
    }
}

/// A state that serves a front-end build, so pages need a session.
async fn ui_state() -> AppState {
    let mut state = state().await;
    let dir = std::path::PathBuf::from(&state.info.app_data).join("ui");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "<html>app</html>").unwrap();
    std::fs::write(dir.join("login.html"), "<html>needs account: __NEEDS_ACCOUNT__</html>").unwrap();
    state.ui = UiSource::Dir(dir);
    state
}

#[tokio::test]
async fn the_first_visit_makes_the_account_and_later_ones_sign_in_with_it() {
    let state = ui_state().await;
    assert_eq!(send(&state, "GET", "/series", None, None, None).await.location, "/login?returnUrl=/series");

    // Too short a password, or two different ones, make no account.
    assert!(
        send(&state, "POST", "/login/setup", None, Some("username=ayaka&password=short&confirm=short"), None)
            .await
            .location
            .contains("setupFailed")
    );
    assert!(
        send(&state, "POST", "/login/setup", None, Some("username=ayaka&password=long+enough&confirm=other+one"), None)
            .await
            .location
            .contains("setupMismatch")
    );
    let made =
        send(&state, "POST", "/login/setup?returnUrl=/series", None, Some("username=ayaka&password=long+enough&confirm=long+enough"), None)
            .await;
    assert_eq!(made.location, "/series");
    let session = made.cookie.unwrap();
    assert_eq!(send(&state, "GET", "/series", Some(&session), None, None).await.status, StatusCode::OK);
    // Once there is an account, setup is refused, and the stored password is a bcrypt hash.
    assert!(
        send(&state, "POST", "/login/setup", None, Some("username=x&password=long+enough&confirm=long+enough"), None)
            .await
            .location
            .contains("setupFailed")
    );
    assert!(state.store.user().await.unwrap().unwrap().password_hash.starts_with("$2"));

    // Signing in: a wrong password is refused; the right one (any case of the username) works.
    let wrong = send(&state, "POST", "/login", None, Some("username=ayaka&password=nope&rememberMe=true"), None).await;
    assert!(wrong.location.contains("loginFailed") && wrong.cookie.is_none());
    let signed_in = send(&state, "POST", "/login", None, Some("username=Ayaka&password=long+enough&rememberMe=true"), None).await;
    let cookie = signed_in.cookie.unwrap();
    assert_eq!(send(&state, "GET", "/initialize.json", Some(&cookie), None, None).await.status, StatusCode::OK);
    // A forged or altered cookie is not a session.
    let forged = format!("{}0", cookie);
    assert_eq!(send(&state, "GET", "/initialize.json", Some(&forged), None, None).await.status, StatusCode::UNAUTHORIZED);
    // The API key still signs a browser in.
    let by_key = send(&state, "POST", "/login", None, Some(&format!("apiKey={}", common::KEY)), None).await;
    assert!(by_key.cookie.is_some());
}

#[tokio::test]
async fn a_new_password_ends_other_sessions_and_local_addresses_can_skip_sign_in() {
    let state = ui_state().await;
    send(&state, "POST", "/login/setup", None, Some("username=ayaka&password=long+enough&confirm=long+enough"), None).await;
    let old = send(&state, "POST", "/login", None, Some("username=ayaka&password=long+enough"), None).await.cookie.unwrap();

    let refused =
        api(&state, "PUT", "/api/v3/config/auth", Some(json!({ "currentPassword": "wrong", "password": "brand new pass" }))).await;
    assert_eq!((refused.status, refused.body[0]["propertyName"].as_str()), (StatusCode::BAD_REQUEST, Some("currentPassword")));
    let changed =
        api(&state, "PUT", "/api/v3/config/auth", Some(json!({ "currentPassword": "long enough", "password": "brand new pass" }))).await;
    assert_eq!(changed.status, StatusCode::ACCEPTED, "{}", changed.body);
    assert_eq!(send(&state, "GET", "/initialize.json", Some(&old), None, None).await.status, StatusCode::UNAUTHORIZED);
    assert!(send(&state, "POST", "/login", None, Some("username=ayaka&password=brand+new+pass"), None).await.cookie.is_some());

    // Local addresses: only when allowed, and only local ones.
    assert_eq!(send(&state, "GET", "/series", None, None, Some("192.168.1.20:5000")).await.status, StatusCode::SEE_OTHER);
    let auth = api(&state, "PUT", "/api/v3/config/auth", Some(json!({ "authenticationRequired": "disabledForLocalAddresses" }))).await;
    assert_eq!(auth.body["authenticationRequired"], "disabledForLocalAddresses");
    assert_eq!(send(&state, "GET", "/series", None, None, Some("192.168.1.20:5000")).await.status, StatusCode::OK);
    assert_eq!(send(&state, "GET", "/series", None, None, Some("203.0.113.9:5000")).await.status, StatusCode::SEE_OTHER);
    // The API still needs the key, wherever the request comes from.
    assert_eq!(send(&state, "GET", "/api/v3/tag", None, None, Some("127.0.0.1:5000")).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn regenerating_the_api_key_saves_it_and_keeps_browsers_signed_in() {
    let mut state = ui_state().await;
    let saved = Arc::new(Mutex::new(String::new()));
    let keep = saved.clone();
    state.save_api_key = Some(Arc::new(move |key: &str| {
        *keep.lock().unwrap() = key.to_string();
        Ok(())
    }));
    send(&state, "POST", "/login/setup", None, Some("username=ayaka&password=long+enough&confirm=long+enough"), None).await;
    let cookie = send(&state, "POST", "/login", None, Some("username=ayaka&password=long+enough"), None).await.cookie.unwrap();

    let answer = api(&state, "POST", "/api/v3/config/auth/apikey", None).await;
    let key = answer.body["apiKey"].as_str().unwrap().to_string();
    assert_eq!((key.len(), key.as_str() != common::KEY), (32, true));
    assert_eq!(*saved.lock().unwrap(), key);
    // The old key no longer opens the API; the new one does; the browser is still signed in.
    assert_eq!(api(&state, "GET", "/api/v3/tag", None).await.status, StatusCode::UNAUTHORIZED);
    assert!(state.api_key.matches(&key));
    assert_eq!(send(&state, "GET", "/series", Some(&cookie), None, None).await.status, StatusCode::OK);
}

#[tokio::test]
async fn other_origins_get_no_cors_access() {
    // Bible, "Security": strict CORS (same origin). No route answers another origin's preflight or request.
    let state = state().await;
    for method in ["OPTIONS", "GET"] {
        let request = Request::builder()
            .method(method)
            .uri("/api/v3/system/status")
            .header("X-Api-Key", common::KEY)
            .header(header::ORIGIN, "http://evil.example")
            .header("access-control-request-method", "DELETE")
            .body(Body::empty())
            .unwrap();
        let response = router(state.clone()).oneshot(request).await.unwrap();
        assert!(response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none(), "{method}");
        assert!(response.headers().get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS).is_none(), "{method}");
    }
}

//! The web UI: the built front-end (`ui/dist`, embedded in the binary), the sign-in page, the session cookie,
//! `initialize.json` and posters.
//!
//! The API itself still needs the API key on every call. Signing in with that key sets a session cookie, which only
//! opens the app's pages, `initialize.json` (which hands the page the key) and poster images, as in Sonarr's forms
//! authentication.

use std::net::IpAddr;
use std::path::{Path as FsPath, PathBuf};

use axum::Form;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::json;

use crate::AppState;

/// The built front-end. Empty when `ui/dist` did not exist at build time; then the M1 page is served instead.
#[derive(RustEmbed)]
#[folder = "$CARGO_MANIFEST_DIR/../../ui/dist"]
#[allow_missing = true]
struct Embedded;

/// Where the front-end's files come from.
#[derive(Debug, Clone, Default)]
pub enum UiSource {
    /// Built into the binary (debug builds read `ui/dist` from disk instead).
    #[default]
    Embedded,
    /// A folder holding a build, for development and tests.
    Dir(PathBuf),
}

/// One file of the front-end.
struct Asset {
    bytes: Vec<u8>,
    mime: String,
}

impl UiSource {
    fn get(&self, path: &str) -> Option<Asset> {
        let path = path.trim_start_matches('/');
        if path.is_empty() || path.split('/').any(|part| part == ".." || part.is_empty()) {
            return None;
        }
        let mime = mime_guess::from_path(path).first_or_octet_stream().essence_str().to_string();
        match self {
            UiSource::Embedded => Embedded::get(path).map(|file| Asset { bytes: file.data.into_owned(), mime }),
            UiSource::Dir(dir) => std::fs::read(dir.join(path)).ok().map(|bytes| Asset { bytes, mime }),
        }
    }

    /// Whether a front-end build is there at all.
    pub fn is_built(&self) -> bool {
        self.get("index.html").is_some()
    }
}

pub use crate::auth::COOKIE;

fn base(state: &AppState) -> &str {
    state.info.url_base.trim_end_matches('/')
}

pub(crate) fn cookie_path(state: &AppState) -> String {
    let base = base(state);
    if base.is_empty() { "/".into() } else { base.to_string() }
}

/// Points the page's root-relative links at the URL base, as Sonarr's HTML mapper does.
fn map_html(state: &AppState, html: &str, theme: &str) -> String {
    let base = base(state);
    html.replace("href=\"/", &format!("href=\"{base}/"))
        .replace("src=\"/", &format!("src=\"{base}/"))
        .replace("content=\"/", &format!("content=\"{base}/"))
        .replace("__URL_BASE__", base)
        .replace("_THEME_", theme)
        .replace("__MINI_PROFILER__", "")
}

fn no_store(mut response: Response) -> Response {
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache, no-store, must-revalidate"));
    response
}

async fn theme(state: &AppState) -> String {
    let stored = state.store.setting("ui").await.ok().flatten();
    stored
        .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok())
        .and_then(|value| value.get("theme").and_then(|theme| theme.as_str()).map(str::to_string))
        .unwrap_or_else(|| "auto".into())
}

// ── Sign-in ─────────────────────────────────────────────────────────────────

/// A small page for when the front-end is not built.
const FALLBACK_LOGIN: &str = r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Sign in - Sonoko</title></head>
<body><form method="POST"><p>Sonoko's API key (in config.yaml). Build the web UI to sign in with an account.</p><input type="password" name="apiKey" autofocus required>
<input type="hidden" name="rememberMe" value="true"><button type="submit">Sign in</button></form></body></html>"#;

pub async fn login_page(State(state): State<AppState>) -> Response {
    let needs_account = state.store.user().await.ok().flatten().is_none();
    let page = match state.ui.get("login.html") {
        Some(asset) => map_html(&state, &String::from_utf8_lossy(&asset.bytes), &theme(&state).await)
            .replace("__NEEDS_ACCOUNT__", if needs_account { "true" } else { "false" }),
        None => FALLBACK_LOGIN.to_string(),
    };
    no_store(Html(page).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginForm {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    /// Signing in with the API key instead of the account.
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    remember_me: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnTo {
    return_url: Option<String>,
}

/// Only a path on this server: never another origin.
fn safe_return(state: &AppState, url: Option<&str>) -> String {
    let base = base(state);
    match url {
        Some(url) if url.starts_with('/') && !url.starts_with("//") && !url.contains('\\') => {
            if url.starts_with(&format!("{base}/")) || base.is_empty() { url.to_string() } else { format!("{base}{url}") }
        }
        _ => format!("{base}/"),
    }
}

fn failed(state: &AppState, query: &ReturnTo, flag: &str) -> Response {
    let mut target = format!("{}/login?{flag}=true", base(state));
    if let Some(url) = &query.return_url {
        target.push_str("&returnUrl=");
        target.push_str(&encode(url));
    }
    Redirect::to(&target).into_response()
}

pub async fn login(State(state): State<AppState>, Query(query): Query<ReturnTo>, Form(form): Form<LoginForm>) -> Response {
    let remember = matches!(form.remember_me.as_deref(), Some("true" | "on"));
    match crate::auth::sign_in(&state, &form.username, &form.password, &form.api_key, remember).await {
        Some(cookie) => crate::auth::with_cookie(Redirect::to(&safe_return(&state, query.return_url.as_deref())).into_response(), &cookie),
        None => {
            tracing::warn!("a sign-in was refused");
            // Slows guessing down.
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            failed(&state, &query, "loginFailed")
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SetupForm {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    confirm: String,
}

/// `POST /login/setup`: makes the account, only while there is none, and signs it in.
pub async fn setup(State(state): State<AppState>, Query(query): Query<ReturnTo>, Form(form): Form<SetupForm>) -> Response {
    if form.password != form.confirm {
        return failed(&state, &query, "setupMismatch");
    }
    match crate::auth::create_first_account(&state, &form.username, &form.password).await {
        Ok(cookie) => {
            tracing::info!("the web UI account was made");
            crate::auth::with_cookie(Redirect::to(&safe_return(&state, query.return_url.as_deref())).into_response(), &cookie)
        }
        Err(problem) => {
            tracing::warn!(%problem, "the account was not made");
            failed(&state, &query, "setupFailed")
        }
    }
}

pub async fn logout(State(state): State<AppState>) -> Response {
    let cookie = format!("{COOKIE}=; Path={}; HttpOnly; SameSite=Lax; Max-Age=0", cookie_path(&state));
    let mut response = Redirect::to(&format!("{}/login", base(&state))).into_response();
    response.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).expect("cookie is ASCII"));
    response
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// `initialize.json`: what the page needs to start, the API key included, so only for a signed-in browser.
pub async fn initialize(State(state): State<AppState>, request: Request) -> Response {
    if !crate::auth::has_session(&state, request.headers(), crate::auth::peer(&request)).await {
        return (StatusCode::UNAUTHORIZED, axum::Json(json!({ "message": "Unauthorized" }))).into_response();
    }
    let base = base(&state);
    no_store(
        axum::Json(json!({
            "apiRoot": format!("{base}/api/v3"),
            "apiKey": state.api_key.get(),
            "release": format!("{}-main", state.info.version),
            "version": state.info.version,
            "instanceName": "Sonoko",
            "theme": theme(&state).await,
            "branch": "main",
            "analytics": false,
            "userHash": "",
            "urlBase": base,
            "isProduction": !cfg!(debug_assertions),
        }))
        .into_response(),
    )
}

// ── The app ─────────────────────────────────────────────────────────────────

/// Static files of the front-end (scripts, styles, images, fonts): open to anyone, as in Sonarr.
pub async fn asset(State(state): State<AppState>, uri: Uri) -> Response {
    let base = base(&state);
    let path = uri.path().strip_prefix(base).unwrap_or(uri.path());
    match state.ui.get(path) {
        Some(asset) => {
            // Vite names bundles by content hash, so they never change.
            let cache = if path.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "public, max-age=3600" };
            // The web manifest and browserconfig name the instance and its URL base.
            let bytes = if path.starts_with("/Content/") && (path.ends_with(".json") || path.ends_with(".xml")) {
                String::from_utf8_lossy(&asset.bytes).replace("__URL_BASE__", base).replace("__INSTANCE_NAME__", "Sonoko").into_bytes()
            } else {
                asset.bytes
            };
            ([(header::CONTENT_TYPE, asset.mime), (header::CACHE_CONTROL, cache.to_string())], bytes).into_response()
        }
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

/// Every other page: the app's shell for a signed-in browser, else the sign-in page. Without a front-end build, the
/// small M1 page (which asks for the key itself).
pub async fn shell(State(state): State<AppState>, request: Request) -> Response {
    let Some(index) = state.ui.get("index.html") else {
        return Html(include_str!("view.html")).into_response();
    };
    if !crate::auth::has_session(&state, request.headers(), crate::auth::peer(&request)).await {
        let base = base(&state);
        let wanted = request.uri().path_and_query().map(|path| path.as_str()).unwrap_or("/");
        let wanted = wanted.strip_prefix(base).unwrap_or(wanted);
        let target = if wanted == "/" || wanted.is_empty() {
            format!("{base}/login")
        } else {
            format!("{base}/login?returnUrl={}", encode(&format!("{base}{wanted}")))
        };
        return Redirect::to(&target).into_response();
    }
    no_store(Html(map_html(&state, &String::from_utf8_lossy(&index.bytes), &theme(&state).await)).into_response())
}

// ── Posters ─────────────────────────────────────────────────────────────────

/// Whether a request for a picture carries a session, or the API key in its query (browsers can't add headers to one).
pub(crate) async fn may_load_images(state: &AppState, query: Option<&str>, headers: &HeaderMap, peer: Option<IpAddr>) -> bool {
    let by_key =
        query.is_some_and(|query| query.split('&').filter_map(|pair| pair.strip_prefix("apikey=")).any(|key| state.api_key.matches(key)));
    by_key || crate::auth::has_session(state, headers, peer).await
}

/// `GET /MediaCover/anime/{aid}/{file}`: an anime's poster from Shoko, kept on disk after the first fetch. Sonarr's
/// UI asks for sized copies (`poster-250.jpg`); every size is the same image here.
pub async fn poster(State(state): State<AppState>, Path((aid, _file)): Path<(i64, String)>, request: Request) -> Response {
    if !may_load_images(&state, request.uri().query(), request.headers(), crate::auth::peer(&request)).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let cached = state.media_dir.join("anime").join(format!("{aid}.img"));
    if let Some(response) = from_disk(&cached).await {
        return response;
    }
    let Some(shoko) = state.shoko.client() else { return StatusCode::NOT_FOUND.into_response() };
    let route = match state.store.anime(aid).await {
        Ok(Some(anime)) => anime.poster_url,
        _ => None,
    };
    let Some(route) = route else { return StatusCode::NOT_FOUND.into_response() };
    match shoko.image(&route).await {
        Ok(Some((bytes, kind))) => {
            if let Some(parent) = cached.parent()
                && tokio::fs::create_dir_all(parent).await.is_ok()
            {
                let mut stored = kind.clone().into_bytes();
                stored.push(b'\n');
                stored.extend_from_slice(&bytes);
                if let Err(error) = tokio::fs::write(&cached, stored).await {
                    tracing::warn!(%error, "could not keep a poster");
                }
            }
            image_response(kind, bytes)
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::warn!(aid, %error, "could not fetch a poster from Shoko");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

/// A kept poster: its content type on the first line, then the image.
async fn from_disk(path: &FsPath) -> Option<Response> {
    let stored = tokio::fs::read(path).await.ok()?;
    let split = stored.iter().position(|&byte| byte == b'\n')?;
    let kind = String::from_utf8(stored[..split].to_vec()).ok()?;
    Some(image_response(kind, stored[split + 1..].to_vec()))
}

fn image_response(kind: String, bytes: Vec<u8>) -> Response {
    let kind = if kind.starts_with("image/") { kind } else { "application/octet-stream".into() };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=86400".to_string())], Body::from(bytes)).into_response()
}

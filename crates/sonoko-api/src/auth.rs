//! Signing in to the web UI (bible, "Security"): one account with a bcrypt password, made on the first visit to
//! `/login`; signed session cookies; "disabled for local addresses" as an opt-in; and the API key, which can still
//! sign a browser in (it opens the whole API anyway) and can be regenerated.
//!
//! A session cookie is `v2.<subject>.<expires>.<mac>`, where the subject is `u<id>` for the account or `key` for an
//! API-key sign-in, and the MAC (HMAC-SHA256 under a key derived from `SONOKO_SECRET_KEY`) covers the account's
//! password hash or the API key. So a cookie needs no storage, survives restarts, and stops working when the password
//! changes (or, for `key`, when the API key does).

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, RwLock};

use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;

use crate::{ApiError, AppState, constant_time_eq};

pub const COOKIE: &str = "SonokoAuth";
/// How long "remember me" keeps a browser signed in.
pub const REMEMBER_FOR: i64 = 30 * 24 * 60 * 60;
/// How long a session without "remember me" lasts at most (the cookie itself ends with the browser session).
const SESSION_FOR: i64 = 7 * 24 * 60 * 60;
/// The shortest password accepted.
pub const MIN_PASSWORD: usize = 8;

/// The API key, which can be regenerated while Sonoko runs. Cheap to clone.
#[derive(Clone)]
pub struct ApiKey(Arc<RwLock<String>>);

impl ApiKey {
    pub fn new(key: &str) -> Self {
        Self(Arc::new(RwLock::new(key.to_string())))
    }

    pub fn get(&self) -> String {
        self.0.read().expect("key lock").clone()
    }

    pub fn matches(&self, given: &str) -> bool {
        constant_time_eq(given.as_bytes(), self.0.read().expect("key lock").as_bytes())
    }

    pub fn set(&self, key: &str) {
        *self.0.write().expect("key lock") = key.to_string();
    }
}

/// Saves a regenerated API key where it lives (`config.yaml`); set by the binary.
pub type SaveApiKey = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

fn now_seconds() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

fn mac(state: &AppState, subject: &str, expires: i64, secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(&state.session_key[..]).expect("HMAC takes any key length");
    mac.update(format!("{subject}|{expires}|{secret}").as_bytes());
    mac.finalize().into_bytes().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn token(state: &AppState, subject: &str, secret: &str, lifetime: i64) -> String {
    let expires = now_seconds() + lifetime;
    format!("v2.{subject}.{expires}.{}", mac(state, subject, expires, secret))
}

/// A session for whoever signed in with the API key.
pub fn key_session_token(state: &AppState) -> String {
    token(state, "key", &state.api_key.get(), REMEMBER_FOR)
}

/// The `Set-Cookie` value for a session.
fn session_cookie(state: &AppState, token: &str, remember: bool) -> String {
    let mut cookie = format!("{COOKIE}={token}; Path={}; HttpOnly; SameSite=Lax", crate::ui::cookie_path(state));
    if remember {
        cookie.push_str(&format!("; Max-Age={REMEMBER_FOR}"));
    }
    cookie
}

pub fn with_cookie(mut response: Response, cookie: &str) -> Response {
    response.headers_mut().append(header::SET_COOKIE, HeaderValue::from_str(cookie).expect("cookie is ASCII"));
    response
}

fn cookie_value(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value.to_string())
}

/// Whether a cookie's session is valid now.
async fn valid_session(state: &AppState, value: &str) -> bool {
    let mut parts = value.split('.');
    let (Some("v2"), Some(subject), Some(expires), Some(given), None) =
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let Ok(expires) = expires.parse::<i64>() else { return false };
    if expires < now_seconds() {
        return false;
    }
    let secret = if subject == "key" {
        state.api_key.get()
    } else {
        match (subject.strip_prefix('u').and_then(|id| id.parse::<i64>().ok()), state.store.user().await) {
            (Some(id), Ok(Some(user))) if user.id == id => user.password_hash,
            _ => return false,
        }
    };
    constant_time_eq(mac(state, subject, expires, &secret).as_bytes(), given.as_bytes())
}

/// Where the request came from: the connection's own address (a proxy's `X-Forwarded-For` is not trusted).
pub fn peer(request: &Request) -> Option<IpAddr> {
    request.extensions().get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip())
}

/// Loopback, private (RFC 1918 and unique-local) and link-local addresses.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return is_local(IpAddr::V4(v4));
            }
            ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || (ip.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// `enabled` (the default) or `disabledForLocalAddresses`.
pub async fn authentication_required(state: &AppState) -> String {
    state
        .store
        .setting("auth")
        .await
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value["authenticationRequired"].as_str().map(str::to_string))
        .unwrap_or_else(|| "enabled".into())
}

/// Whether the browser may see the app: a valid session cookie, or a local address when that is allowed.
pub async fn has_session(state: &AppState, headers: &HeaderMap, peer: Option<IpAddr>) -> bool {
    if let Some(value) = cookie_value(headers)
        && valid_session(state, &value).await
    {
        return true;
    }
    matches!(peer, Some(ip) if is_local(ip)) && authentication_required(state).await == "disabledForLocalAddresses"
}

pub(crate) async fn hash_password(password: &str) -> Result<String, ApiError> {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || bcrypt::hash(password, bcrypt::DEFAULT_COST))
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?
        .map_err(|error| ApiError::internal(error.to_string()))
}

pub async fn verify_password(password: &str, hash: &str) -> bool {
    let (password, hash) = (password.to_string(), hash.to_string());
    tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash).unwrap_or(false)).await.unwrap_or(false)
}

/// Checks a new account's name and password.
pub fn check_account(username: &str, password: &str) -> Result<(), String> {
    if username.trim().is_empty() || username.len() > 64 {
        return Err("The username is 1 to 64 characters".into());
    }
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!("The password needs at least {MIN_PASSWORD} characters"));
    }
    if password.len() > 72 {
        return Err("The password can be at most 72 bytes (bcrypt's limit)".into());
    }
    Ok(())
}

/// Signs in: with the account, or with the API key. Answers the session's `Set-Cookie`, or `None` when refused.
pub async fn sign_in(state: &AppState, username: &str, password: &str, api_key: &str, remember: bool) -> Option<String> {
    if !api_key.trim().is_empty() {
        return state.api_key.matches(api_key.trim()).then(|| session_cookie(state, &key_session_token(state), remember));
    }
    let user = state.store.user().await.ok().flatten()?;
    if !user.username.eq_ignore_ascii_case(username.trim()) || !verify_password(password, &user.password_hash).await {
        return None;
    }
    let lifetime = if remember { REMEMBER_FOR } else { SESSION_FOR };
    Some(session_cookie(state, &token(state, &format!("u{}", user.id), &user.password_hash, lifetime), remember))
}

/// Makes the first account and answers its session's `Set-Cookie`. Refused once an account exists.
pub async fn create_first_account(state: &AppState, username: &str, password: &str) -> Result<String, String> {
    check_account(username, password)?;
    let hash = hash_password(password).await.map_err(|_| "could not hash the password".to_string())?;
    let user =
        state.store.create_user(username.trim(), &hash).await.map_err(|error| error.to_string())?.ok_or("An account exists already")?;
    Ok(session_cookie(state, &token(state, &format!("u{}", user.id), &user.password_hash, REMEMBER_FOR), true))
}

// ── /config/auth ────────────────────────────────────────────────────────────

async fn auth_resource(state: &AppState) -> Result<Value, ApiError> {
    let user = state.store.user().await?;
    Ok(json!({
        "authenticationMethod": "forms",
        "authenticationRequired": authentication_required(state).await,
        "username": user.as_ref().map(|user| user.username.clone()).unwrap_or_default(),
        "hasAccount": user.is_some(),
    }))
}

pub(crate) async fn get_auth(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(auth_resource(&state).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthBody {
    authentication_required: Option<String>,
    username: Option<String>,
    current_password: Option<String>,
    password: Option<String>,
}

/// Changes whether local addresses need to sign in, and the account's name or password (with the current password).
/// A changed password ends other sessions; the browser that changed it gets a new cookie.
pub(crate) async fn put_auth(State(state): State<AppState>, Json(body): Json<AuthBody>) -> Result<Response, ApiError> {
    let field = |property: &str, message: &str| ApiError::validation(vec![message.to_string()]).with_property(property);
    if let Some(required) = &body.authentication_required {
        if !matches!(required.as_str(), "enabled" | "disabledForLocalAddresses") {
            return Err(field("authenticationRequired", "Choose enabled or disabledForLocalAddresses"));
        }
        state.store.set_setting("auth", &json!({ "authenticationRequired": required }).to_string()).await?;
    }
    let mut cookie = None;
    let new_password = body.password.as_deref().filter(|password| !password.is_empty());
    let new_name = body.username.as_deref().map(str::trim).filter(|name| !name.is_empty());
    match state.store.user().await? {
        None if new_name.is_some() || new_password.is_some() => {
            let made = create_first_account(&state, new_name.unwrap_or_default(), new_password.unwrap_or_default())
                .await
                .map_err(|problem| field("password", &problem))?;
            cookie = Some(made);
        }
        Some(user) if (new_name.is_some_and(|name| name != user.username)) || new_password.is_some() => {
            let current = body.current_password.as_deref().unwrap_or_default();
            if !verify_password(current, &user.password_hash).await {
                return Err(field("currentPassword", "The current password is not right"));
            }
            let name = new_name.unwrap_or(&user.username).to_string();
            let hash = match new_password {
                Some(password) => {
                    check_account(&name, password).map_err(|problem| field("password", &problem))?;
                    hash_password(password).await?
                }
                None => user.password_hash.clone(),
            };
            state.store.update_user(user.id, &name, &hash).await?;
            cookie = Some(session_cookie(&state, &token(&state, &format!("u{}", user.id), &hash, REMEMBER_FOR), true));
        }
        _ => {}
    }
    let response = (axum::http::StatusCode::ACCEPTED, Json(auth_resource(&state).await?)).into_response();
    Ok(match cookie {
        Some(cookie) => with_cookie(response, &cookie),
        None => response,
    })
}

/// `POST /config/auth/apikey`: a new API key, saved to `config.yaml`. Scripts using the old one stop working; the page
/// that asked reloads with the new one.
pub(crate) async fn regenerate_api_key(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    use rand::Rng;
    let bytes: [u8; 16] = rand::rng().random();
    let key: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    if let Some(save) = &state.save_api_key {
        save(&key).map_err(ApiError::internal)?;
    }
    state.api_key.set(&key);
    tracing::info!("the API key was regenerated");
    Ok(Json(json!({ "apiKey": key })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_addresses() {
        for local in
            ["127.0.0.1", "10.1.2.3", "172.16.0.9", "192.168.1.20", "169.254.1.1", "::1", "fd00::1", "fe80::1", "::ffff:192.168.1.2"]
        {
            assert!(is_local(local.parse().unwrap()), "{local}");
        }
        for remote in ["8.8.8.8", "172.32.0.1", "2001:db8::1", "::ffff:1.1.1.1"] {
            assert!(!is_local(remote.parse().unwrap()), "{remote}");
        }
    }

    #[test]
    fn accounts_need_a_name_and_a_long_enough_password() {
        assert!(check_account("ayaka", "long enough").is_ok());
        assert!(check_account("", "long enough").is_err());
        assert!(check_account("ayaka", "short").is_err());
        assert!(check_account("ayaka", &"x".repeat(80)).is_err());
    }
}

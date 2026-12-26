//! Connection settings edited in the app (M2): `/config/shoko` for now.
//!
//! Secrets are sealed before they are stored and never sent back: a stored secret reads as `********`, and a body
//! that sends `********` keeps the stored one (as Sonarr's UI does).

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonoko_shoko::{ShokoAuth, ShokoClient, ShokoSettings};
use sonoko_store::{SecretBox, ShokoConfigRow};

use crate::{ApiError, AppState};

/// What a stored secret reads as.
pub const MASK: &str = "********";

fn masked(sealed: &Option<String>) -> String {
    if sealed.is_some() { MASK.to_string() } else { String::new() }
}

/// A new secret from a body: `********` keeps the stored one, anything else replaces it (empty clears it).
fn merge_secret(secrets: &SecretBox, given: &str, stored: &Option<String>) -> Option<String> {
    if given == MASK { stored.clone() } else { secrets.seal_optional(given) }
}

/// The client settings for a stored Shoko connection; `None` when no URL is set.
pub fn shoko_settings(row: &ShokoConfigRow, secrets: &SecretBox) -> Result<Option<ShokoSettings>, String> {
    let url = row.url.trim();
    if url.is_empty() {
        return Ok(None);
    }
    let base_url: url::Url = url.parse().map_err(|_| format!("{url} is not a URL"))?;
    if !matches!(base_url.scheme(), "http" | "https") {
        return Err(format!("{url} is not an http or https URL"));
    }
    let api_key = secrets.open_optional(row.api_key_enc.as_deref()).map_err(|error| error.to_string())?;
    let auth = if !api_key.is_empty() {
        ShokoAuth::ApiKey(api_key)
    } else if !row.username.trim().is_empty() {
        let password = secrets.open_optional(row.password_enc.as_deref()).map_err(|error| error.to_string())?;
        ShokoAuth::Password { username: row.username.trim().to_string(), password }
    } else {
        return Err("Shoko needs an API key, or a user and password".into());
    };
    let device = if row.device.trim().is_empty() { "sonoko".to_string() } else { row.device.trim().to_string() };
    Ok(Some(ShokoSettings { base_url, auth, device }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShokoConfigResource {
    id: i64,
    url: String,
    username: String,
    password: String,
    api_key: String,
    device: String,
    /// Whether Sonoko has a Shoko connection now.
    configured: bool,
    updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShokoConfigBody {
    url: String,
    username: String,
    password: String,
    api_key: String,
    device: String,
}

impl Default for ShokoConfigBody {
    fn default() -> Self {
        Self { url: String::new(), username: String::new(), password: MASK.into(), api_key: MASK.into(), device: "sonoko".into() }
    }
}

async fn stored_shoko(state: &AppState) -> Result<ShokoConfigRow, ApiError> {
    Ok(state.store.shoko_config().await?.unwrap_or_else(|| ShokoConfigRow { device: "sonoko".into(), ..Default::default() }))
}

fn shoko_resource(state: &AppState, row: &ShokoConfigRow) -> ShokoConfigResource {
    ShokoConfigResource {
        id: 1,
        url: row.url.clone(),
        username: row.username.clone(),
        password: masked(&row.password_enc),
        api_key: masked(&row.api_key_enc),
        device: row.device.clone(),
        configured: state.shoko.is_configured(),
        updated_at: (!row.updated_at.is_empty()).then(|| row.updated_at.clone()),
    }
}

/// The body laid over the stored settings, and the client settings it makes (checked).
fn merged_shoko(
    state: &AppState,
    stored: &ShokoConfigRow,
    body: ShokoConfigBody,
) -> Result<(ShokoConfigRow, Option<ShokoSettings>), ApiError> {
    let url = body.url.trim().trim_end_matches('/').to_string();
    let row = ShokoConfigRow {
        url,
        username: body.username.trim().to_string(),
        password_enc: merge_secret(&state.secrets, &body.password, &stored.password_enc),
        api_key_enc: merge_secret(&state.secrets, &body.api_key, &stored.api_key_enc),
        device: if body.device.trim().is_empty() { "sonoko".into() } else { body.device.trim().to_string() },
        updated_at: String::new(),
    };
    let settings = shoko_settings(&row, &state.secrets).map_err(ApiError::bad_request)?;
    Ok((row, settings))
}

pub async fn get_shoko(State(state): State<AppState>) -> Result<Json<ShokoConfigResource>, ApiError> {
    let row = stored_shoko(&state).await?;
    Ok(Json(shoko_resource(&state, &row)))
}

/// Saves the Shoko connection and reconnects with it. An empty URL disconnects.
pub async fn put_shoko(State(state): State<AppState>, Json(body): Json<ShokoConfigBody>) -> Result<Json<ShokoConfigResource>, ApiError> {
    let stored = stored_shoko(&state).await?;
    let (row, settings) = merged_shoko(&state, &stored, body)?;
    state.store.set_shoko_config(&row).await?;
    if stored.url.trim_end_matches('/') != row.url.trim_end_matches('/') {
        // Group IDs are another Shoko's now (Shoko group sync).
        state.store.forget_shoko_groups().await?;
    }
    state.shoko.connect(settings, state.run_services).map_err(|error| ApiError::bad_request(error.to_string()))?;
    let row = stored_shoko(&state).await?;
    Ok(Json(shoko_resource(&state, &row)))
}

/// Tries settings without saving them: signs in (with a user) and reads Shoko's version and the companion plugin.
pub async fn test_shoko(State(state): State<AppState>, Json(body): Json<ShokoConfigBody>) -> Result<Json<Value>, ApiError> {
    let stored = stored_shoko(&state).await?;
    let (_, settings) = merged_shoko(&state, &stored, body)?;
    let settings = settings.ok_or_else(|| ApiError::bad_request("Shoko needs a URL"))?;
    let password = matches!(settings.auth, ShokoAuth::Password { .. });
    let client = ShokoClient::new(settings).map_err(|error| ApiError::bad_request(error.to_string()))?;
    if password {
        client.sign_in().await.map_err(|error| ApiError::bad_request(format!("Shoko refused the sign-in: {error}")))?;
    }
    let version = client.version().await.map_err(|error| ApiError::bad_request(format!("Shoko did not answer: {error}")))?;
    // The version route is open; this one needs a working key, so it checks the credentials too.
    let plugin = client.plugin_status().await.map_err(|error| ApiError::bad_request(format!("Shoko refused the credentials: {error}")))?;
    Ok(Json(json!({
        "version": version.server.version,
        "plugin": plugin.map(|plugin| json!({ "version": plugin.version, "enabled": plugin.enabled })),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_need_a_url_and_credentials_and_secrets_stay_sealed() {
        let secrets = SecretBox::new(&SecretBox::generate_key_text()).unwrap();
        assert!(shoko_settings(&ShokoConfigRow::default(), &secrets).unwrap().is_none());
        let mut row = ShokoConfigRow { url: "http://shoko:8111".into(), ..Default::default() };
        assert!(shoko_settings(&row, &secrets).is_err());
        row.url = "ftp://shoko".into();
        row.username = "admin".into();
        assert!(shoko_settings(&row, &secrets).is_err());
        row.url = "http://shoko:8111".into();
        row.password_enc = secrets.seal_optional("pw");
        let settings = shoko_settings(&row, &secrets).unwrap().unwrap();
        assert!(matches!(settings.auth, ShokoAuth::Password { ref password, .. } if password == "pw"));
        assert_eq!(settings.device, "sonoko");
        row.api_key_enc = secrets.seal_optional("key");
        assert!(matches!(shoko_settings(&row, &secrets).unwrap().unwrap().auth, ShokoAuth::ApiKey(ref key) if key == "key"));

        assert_eq!(merge_secret(&secrets, MASK, &row.api_key_enc), row.api_key_enc);
        assert_eq!(merge_secret(&secrets, "", &row.api_key_enc), None);
        assert_eq!(secrets.open_optional(merge_secret(&secrets, "new", &None).as_deref()).unwrap(), "new");
        assert_eq!(masked(&row.api_key_enc), MASK);
    }
}

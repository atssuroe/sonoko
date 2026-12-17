//! The download clients behind one interface (bible, "Download clients: SABnzbd and qBittorrent"). Sonoko only
//! touches items in its own category. So far: the connection test (version, sign-in, category present); adding,
//! polling and removing arrive with M4.

use std::time::Duration;

use reqwest::StatusCode;
use serde::Serialize;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("invalid URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not reach the client: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("the client refused the credentials: {0}")]
    Unauthorized(String),
    #[error("the client answered HTTP {status} for {route}")]
    Status { status: u16, route: String },
    #[error("unexpected answer from the client for {route}: {detail}")]
    Decode { route: String, detail: String },
}

/// What a connection test found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientHealth {
    pub version: String,
    pub category: String,
    pub category_exists: bool,
}

/// Where a client is and how to sign in to it.
#[derive(Debug, Clone)]
pub enum ClientSettings {
    Sabnzbd { base: Url, api_key: String, category: String },
    Qbittorrent { base: Url, username: String, password: String, category: String },
}

impl ClientSettings {
    /// Checks the connection: the version, the credentials, and that Sonoko's category exists.
    pub async fn test(&self) -> Result<ClientHealth, ClientError> {
        match self {
            ClientSettings::Sabnzbd { base, api_key, category } => sabnzbd::test(base, api_key, category).await,
            ClientSettings::Qbittorrent { base, username, password, category } => {
                qbittorrent::test(base, username, password, category).await
            }
        }
    }
}

fn http() -> Result<reqwest::Client, ClientError> {
    Ok(reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

/// A base URL ending in `/`, so routes join under it.
fn with_slash(base: &Url) -> Url {
    let mut base = base.clone();
    if !base.path().ends_with('/') {
        let path = format!("{}/", base.path());
        base.set_path(&path);
    }
    base
}

mod sabnzbd {
    use serde_json::Value;

    use super::*;

    /// `{base}/api?mode=…&output=json`. SABnzbd answers a wrong key with HTTP 200 and `status: false`.
    async fn call(http: &reqwest::Client, base: &Url, mode: &str, api_key: Option<&str>) -> Result<Value, ClientError> {
        let mut url = with_slash(base).join("api")?;
        url.query_pairs_mut().append_pair("mode", mode).append_pair("output", "json");
        if let Some(key) = api_key {
            url.query_pairs_mut().append_pair("apikey", key);
        }
        let response = http.get(url).send().await?;
        let status = response.status();
        if !status.is_success() {
            return Err(ClientError::Status { status: status.as_u16(), route: format!("mode={mode}") });
        }
        let value: Value =
            response.json().await.map_err(|error| ClientError::Decode { route: format!("mode={mode}"), detail: error.to_string() })?;
        if value["status"] == Value::Bool(false) {
            let error = value["error"].as_str().unwrap_or("refused").to_string();
            return Err(if error.to_lowercase().contains("key") {
                ClientError::Unauthorized(error)
            } else {
                ClientError::Decode { route: format!("mode={mode}"), detail: error }
            });
        }
        Ok(value)
    }

    pub async fn test(base: &Url, api_key: &str, category: &str) -> Result<ClientHealth, ClientError> {
        let http = http()?;
        let version = call(&http, base, "version", None).await?;
        let version = version["version"]
            .as_str()
            .ok_or_else(|| ClientError::Decode { route: "mode=version".into(), detail: "no version".into() })?
            .to_string();
        let categories = call(&http, base, "get_cats", Some(api_key)).await?;
        let category_exists = categories["categories"].as_array().is_some_and(|all| all.iter().any(|name| name.as_str() == Some(category)));
        Ok(ClientHealth { version, category: category.to_string(), category_exists })
    }
}

mod qbittorrent {
    use reqwest::header::{COOKIE, REFERER, SET_COOKIE};
    use serde_json::Value;

    use super::*;

    /// Signs in and answers the session cookie (`SID` or `QBT_SID_<port>`).
    async fn login(http: &reqwest::Client, base: &Url, username: &str, password: &str) -> Result<Option<String>, ClientError> {
        let url = base.join("api/v2/auth/login")?;
        let origin = base.origin().ascii_serialization();
        let response = http
            .post(url)
            .header(REFERER, &origin)
            .header("Origin", &origin)
            .form(&[("username", username), ("password", password)])
            .send()
            .await?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(ClientError::Unauthorized(if status == StatusCode::FORBIDDEN {
                "too many failed sign-ins: qBittorrent banned this address for a while".into()
            } else {
                "wrong user or password".into()
            }));
        }
        if !status.is_success() {
            return Err(ClientError::Status { status: status.as_u16(), route: "auth/login".into() });
        }
        let cookie = response
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with("SID=") || value.starts_with("QBT_SID_"))
            .and_then(|value| value.split(';').next())
            .map(str::to_string);
        let body = response.text().await?;
        if body.trim() == "Fails." {
            return Err(ClientError::Unauthorized("wrong user or password".into()));
        }
        // With authentication off for the network Sonoko is on, there is no cookie and none is needed.
        Ok(cookie)
    }

    async fn get(http: &reqwest::Client, base: &Url, route: &str, cookie: &Option<String>) -> Result<String, ClientError> {
        let mut request = http.get(base.join(route)?);
        if let Some(cookie) = cookie {
            request = request.header(COOKIE, cookie);
        }
        let response = request.send().await?;
        let status = response.status();
        if status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED {
            return Err(ClientError::Unauthorized("qBittorrent wants a sign-in: check the user and password".into()));
        }
        if !status.is_success() {
            return Err(ClientError::Status { status: status.as_u16(), route: route.into() });
        }
        Ok(response.text().await?)
    }

    pub async fn test(base: &Url, username: &str, password: &str, category: &str) -> Result<ClientHealth, ClientError> {
        let http = http()?;
        let base = with_slash(base);
        let cookie = login(&http, &base, username, password).await?;
        let version = get(&http, &base, "api/v2/app/version", &cookie).await?.trim().to_string();
        let api = get(&http, &base, "api/v2/app/webapiVersion", &cookie).await?.trim().to_string();
        let categories: Value = serde_json::from_str(&get(&http, &base, "api/v2/torrents/categories", &cookie).await?)
            .map_err(|error| ClientError::Decode { route: "torrents/categories".into(), detail: error.to_string() })?;
        let category_exists = categories.get(category).is_some();
        Ok(ClientHealth { version: format!("{version} (WebUI API {api})"), category: category.to_string(), category_exists })
    }
}

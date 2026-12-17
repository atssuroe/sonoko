//! Outbound notifications (bible, "Notifications"): a generic webhook, which gets a Sonarr-compatible JSON payload,
//! and Discord, which gets an embed. Building the payloads is the API's work; this crate only sends them.

use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum NotifyError {
    #[error("invalid URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not reach {host}: {detail}")]
    Transport { host: String, detail: String },
    #[error("{host} answered HTTP {status}{}", body_suffix(.body))]
    Status { host: String, status: u16, body: String },
    #[error("{host} asks to wait {retry_after:?} before sending again")]
    RateLimited { host: String, retry_after: Duration },
}

fn body_suffix(body: &str) -> String {
    if body.trim().is_empty() { String::new() } else { format!(": {}", body.trim()) }
}

impl NotifyError {
    /// Whether sending again later may work (the service was down, busy or rate limiting).
    pub fn is_temporary(&self) -> bool {
        match self {
            NotifyError::Url(_) => false,
            NotifyError::Transport { .. } | NotifyError::RateLimited { .. } => true,
            NotifyError::Status { status, .. } => *status == 408 || *status >= 500,
        }
    }
}

/// How the webhook is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WebhookMethod {
    #[default]
    Post,
    Put,
}

/// A generic webhook.
#[derive(Debug, Clone)]
pub struct Webhook {
    pub url: Url,
    pub method: WebhookMethod,
    /// Basic authentication, when a username is set.
    pub username: Option<String>,
    pub password: Option<String>,
}

/// A Discord webhook (`https://discord.com/api/webhooks/<id>/<token>`).
#[derive(Debug, Clone)]
pub struct Discord {
    pub url: Url,
    /// Overrides the webhook's own name and avatar.
    pub username: Option<String>,
    pub avatar: Option<String>,
}

/// One Discord embed.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Embed {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// As Discord wants it: `0xRRGGBB` as a number.
    pub color: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<EmbedField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
    pub inline: bool,
}

impl EmbedField {
    pub fn new(name: impl Into<String>, value: impl Into<String>, inline: bool) -> Self {
        // Discord refuses a field over 1024 characters, or an empty one.
        let mut value: String = value.into();
        if value.trim().is_empty() {
            value = "-".into();
        }
        if value.chars().count() > 1024 {
            value = value.chars().take(1021).collect::<String>() + "...";
        }
        Self { name: name.into(), value, inline }
    }
}

/// The colours Sonarr's Discord notifications use.
pub mod colors {
    pub const SUCCESS: u32 = 0x27C24C;
    pub const WARNING: u32 = 0xFFA500;
    pub const DANGER: u32 = 0xF05050;
    pub const STANDARD: u32 = 0x7289DA;
}

const TIMEOUT: Duration = Duration::from_secs(20);

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("the HTTP client builds")
}

fn host_of(url: &Url) -> String {
    url.host_str().unwrap_or("the service").to_string()
}

async fn check(host: String, response: Result<reqwest::Response, reqwest::Error>) -> Result<(), NotifyError> {
    let response = response.map_err(|error| NotifyError::Transport { host: host.clone(), detail: error.without_url().to_string() })?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    if status.as_u16() == 429 {
        let header =
            response.headers().get("retry-after").and_then(|value| value.to_str().ok()).and_then(|value| value.parse::<f64>().ok());
        let body: Value = response.json().await.unwrap_or_default();
        let seconds = body["retry_after"].as_f64().or(header).unwrap_or(5.0);
        return Err(NotifyError::RateLimited { host, retry_after: Duration::from_secs_f64(seconds.clamp(0.0, 3600.0)) });
    }
    let body = response.text().await.unwrap_or_default();
    Err(NotifyError::Status { host, status: status.as_u16(), body: body.chars().take(300).collect() })
}

impl Webhook {
    /// Sends the payload as JSON.
    pub async fn send(&self, payload: &Value) -> Result<(), NotifyError> {
        let client = client();
        let request = match self.method {
            WebhookMethod::Post => client.post(self.url.clone()),
            WebhookMethod::Put => client.put(self.url.clone()),
        };
        let request = match self.username.as_deref().filter(|name| !name.is_empty()) {
            Some(username) => request.basic_auth(username, self.password.as_deref()),
            None => request,
        };
        check(host_of(&self.url), request.json(payload).send().await).await
    }
}

impl Discord {
    /// Sends a message with these embeds (Discord takes at most 10).
    pub async fn send(&self, content: Option<&str>, embeds: &[Embed]) -> Result<(), NotifyError> {
        let mut body = json!({ "embeds": embeds.iter().take(10).collect::<Vec<_>>() });
        if let Some(content) = content {
            body["content"] = json!(content);
        }
        if let Some(username) = self.username.as_deref().filter(|name| !name.is_empty()) {
            body["username"] = json!(username);
        }
        if let Some(avatar) = self.avatar.as_deref().filter(|url| !url.is_empty()) {
            body["avatar_url"] = json!(avatar);
        }
        check(host_of(&self.url), client().post(self.url.clone()).json(&body).send().await).await
    }
}

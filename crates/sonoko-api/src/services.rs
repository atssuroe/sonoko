//! System > Status > Services: every service Sonoko works with, and how it is doing: Shoko, Jellyfin and the Shokofin
//! plugin inside it, Prowlarr, and each download client (SABnzbd, qBittorrent). Unlike Health, which lists problems
//! only, every service has a row, healthy or not.
//!
//! The `CheckHealth` task fills the board every 15 minutes; `POST /api/v3/system/services/check` checks now. Each
//! service is checked at the same time as the others, and none for longer than 20 seconds. Problems with Jellyfin and
//! Shokofin also go to Health (the other services report theirs there already).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use serde_json::Value;
use sonoko_mirror::{HealthCheck, HealthLevel};

use crate::jellyfin::{self, field};
use crate::{ApiError, AppState};

const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceState {
    Ok,
    Disabled,
    NotConfigured,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub level: ServiceState,
    pub message: String,
}

/// One service's row.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStatus {
    /// `shoko`, `jellyfin`, `shokofin`, `prowlarr`, `sabnzbd` or `qbittorrent`.
    pub service: &'static str,
    pub name: String,
    pub state: ServiceState,
    pub version: Option<String>,
    /// The worst issue, or what is fine.
    pub message: String,
    pub issues: Vec<Issue>,
    /// Facts worth seeing when all is well.
    pub details: Vec<String>,
    /// Where it is set up in Sonoko.
    pub settings: &'static str,
}

impl ServiceStatus {
    fn new(service: &'static str, name: impl Into<String>, settings: &'static str) -> Self {
        Self {
            service,
            name: name.into(),
            state: ServiceState::Ok,
            version: None,
            message: String::new(),
            issues: Vec::new(),
            details: Vec::new(),
            settings,
        }
    }

    fn issue(&mut self, level: ServiceState, message: impl Into<String>) -> &mut Self {
        self.issues.push(Issue { level, message: message.into() });
        self
    }

    fn error(&mut self, message: impl Into<String>) -> &mut Self {
        self.issue(ServiceState::Error, message)
    }

    fn warn(&mut self, message: impl Into<String>) -> &mut Self {
        self.issue(ServiceState::Warning, message)
    }

    fn detail(&mut self, text: impl Into<String>) -> &mut Self {
        self.details.push(text.into());
        self
    }

    /// Settles the state and message from the issues.
    fn finish(mut self, fine: &str) -> Self {
        self.issues.sort_by_key(|issue| std::cmp::Reverse(issue.level));
        match self.issues.first() {
            Some(worst) => {
                self.state = worst.level;
                self.message = worst.message.clone();
            }
            None => {
                self.state = ServiceState::Ok;
                self.message = fine.into();
            }
        }
        self
    }

    fn not_configured(mut self, message: &str) -> Self {
        self.state = ServiceState::NotConfigured;
        self.message = message.into();
        self
    }
}

/// When a check ran, and its rows.
type Checked = (String, Vec<ServiceStatus>);

/// The last check.
#[derive(Clone, Default)]
pub struct ServiceBoard {
    inner: Arc<RwLock<Option<Checked>>>,
}

impl ServiceBoard {
    fn set(&self, services: Vec<ServiceStatus>) {
        *self.inner.write().expect("services lock") = Some((sonoko_store::now(), services));
    }

    fn get(&self) -> Option<Checked> {
        self.inner.read().expect("services lock").clone()
    }
}

/// Checks every service, stores the rows, and puts Jellyfin's and Shokofin's problems in Health.
pub async fn refresh(state: &AppState) -> Vec<ServiceStatus> {
    let (shoko, (jellyfin, shokofin), prowlarr, clients) = tokio::join!(
        bounded("Shoko", "shoko", "/settings/shoko", shoko(state)),
        jellyfin_and_shokofin(state),
        bounded("Prowlarr", "prowlarr", "/settings/indexers", prowlarr(state)),
        download_clients(state),
    );
    let mut findings = Vec::new();
    for row in [&jellyfin, &shokofin] {
        for issue in &row.issues {
            let level = if issue.level == ServiceState::Error { HealthLevel::Error } else { HealthLevel::Warning };
            findings.push(HealthCheck { source: format!("{}Check", row.name), level, message: format!("{}: {}", row.name, issue.message) });
        }
    }
    state.health.set("jellyfin", findings);
    let mut services = vec![shoko, jellyfin, shokofin, prowlarr];
    services.extend(clients);
    state.services.set(services.clone());
    services
}

/// A check that gives up after `CHECK_TIMEOUT`.
async fn bounded(name: &str, service: &'static str, settings: &'static str, check: impl Future<Output = ServiceStatus>) -> ServiceStatus {
    match tokio::time::timeout(CHECK_TIMEOUT, check).await {
        Ok(row) => row,
        Err(_) => {
            let mut row = ServiceStatus::new(service, name, settings);
            row.error(format!("{name} did not answer within {} seconds", CHECK_TIMEOUT.as_secs()));
            row.finish("")
        }
    }
}

// ── Shoko ───────────────────────────────────────────────────────────────────

async fn shoko(state: &AppState) -> ServiceStatus {
    let row = ServiceStatus::new("shoko", "Shoko", "/settings/shoko");
    let status = state.status.snapshot();
    let Some(client) = state.shoko.client().filter(|_| status.configured) else {
        return row.not_configured("Set Shoko's URL and an API key or admin user in Settings > Shoko");
    };
    let mut row = row;
    match client.version().await {
        Ok(version) => row.version = Some(version.server.version),
        Err(error) => {
            row.error(format!("Shoko did not answer: {error}"));
            return row.finish("");
        }
    }
    if status.signalr_connected {
        row.detail("Live events: connected");
    } else {
        let why = status.signalr_error.as_deref().map(|error| format!(" ({error})")).unwrap_or_default();
        row.warn(format!("Shoko's live events are down{why}: Sonoko notices changes only at its next re-sync"));
    }
    match &status.plugin {
        Some(plugin) if plugin.enabled => {
            row.detail(format!("Sonoko plugin {}", plugin.version.as_deref().unwrap_or("installed")));
        }
        Some(_) => {
            row.warn("The Sonoko plugin is disabled in Shoko");
        }
        None if status.plugin_checked => {
            row.warn("The Sonoko plugin isn't installed in Shoko: franchises miss related anime you don't have");
        }
        None => {}
    }
    for provider in status.anidb.iter().filter(|provider| provider.is_suspended) {
        let until = provider.resumes_at.as_deref().map(|at| format!(" until {at}")).unwrap_or_default();
        row.warn(format!("{} is paused{until}", provider.name));
    }
    if let Some(at) = &status.mirror.last_completed_at {
        row.detail(format!("Library last copied {at}"));
    }
    row.finish("Connected")
}

// ── Jellyfin and Shokofin ───────────────────────────────────────────────────

async fn jellyfin_and_shokofin(state: &AppState) -> (ServiceStatus, ServiceStatus) {
    let jellyfin = ServiceStatus::new("jellyfin", "Jellyfin", "/settings/connect");
    let shokofin = ServiceStatus::new("shokofin", "Shokofin", "/settings/connect");
    let client = match jellyfin::stored_client(state).await {
        Ok(Some(client)) => client,
        Ok(None) => {
            return (
                jellyfin.not_configured("Add Jellyfin in Settings > Connect to check it and Shokofin"),
                shokofin.not_configured("Checked through Jellyfin: add Jellyfin in Settings > Connect"),
            );
        }
        Err(problem) => {
            let mut jellyfin = jellyfin;
            jellyfin.error(problem);
            return (jellyfin.finish(""), shokofin.not_configured("Checked through Jellyfin, which isn't set up fully"));
        }
    };
    match tokio::time::timeout(CHECK_TIMEOUT, check_jellyfin(state, &client, jellyfin, shokofin)).await {
        Ok(rows) => rows,
        Err(_) => {
            let mut jellyfin = ServiceStatus::new("jellyfin", "Jellyfin", "/settings/connect");
            jellyfin.error(format!("Jellyfin did not answer within {} seconds", CHECK_TIMEOUT.as_secs()));
            let mut shokofin = ServiceStatus::new("shokofin", "Shokofin", "/settings/connect");
            shokofin.error("Can't be checked while Jellyfin doesn't answer");
            (jellyfin.finish(""), shokofin.finish(""))
        }
    }
}

async fn check_jellyfin(
    state: &AppState,
    client: &jellyfin::JellyfinClient,
    mut jellyfin: ServiceStatus,
    mut shokofin: ServiceStatus,
) -> (ServiceStatus, ServiceStatus) {
    match client.system_info().await {
        Ok((name, version)) => {
            jellyfin.version = Some(version);
            if !name.is_empty() {
                jellyfin.detail(format!("Server {name}"));
            }
        }
        Err(error) => {
            jellyfin.error(error.to_string());
            shokofin.error("Can't be checked while Jellyfin can't be reached");
            return (jellyfin.finish(""), shokofin.finish(""));
        }
    }
    // Reading scheduled tasks and plugin settings needs an admin's key; without one those checks are left out.
    match client.library_scan().await {
        Ok(Some(progress)) => {
            jellyfin.warn(format!("A library scan is running ({progress:.0}%): Shokofin holds back new files until it ends"));
        }
        Ok(None) => {
            jellyfin.detail("No library scan running");
        }
        Err(_) => {}
    }
    let jellyfin = jellyfin.finish("Connected");

    let plugin = match client.shokofin_plugin().await {
        Ok(Some(plugin)) => plugin,
        Ok(None) => {
            shokofin.error("Shokofin isn't installed in Jellyfin");
            return (jellyfin, shokofin.finish(""));
        }
        Err(error) => {
            shokofin.error(format!("Jellyfin's plugin list could not be read: {error}"));
            return (jellyfin, shokofin.finish(""));
        }
    };
    shokofin.version = field(&plugin, "Version").and_then(Value::as_str).map(str::to_string);
    match field(&plugin, "Status").and_then(Value::as_str) {
        None | Some("Active") => {}
        Some("Restart") => {
            shokofin.warn("Restart Jellyfin to finish installing or updating Shokofin");
        }
        Some(other) => {
            shokofin.error(format!("Jellyfin reports Shokofin as {other}"));
            return (jellyfin, shokofin.finish(""));
        }
    }
    match client.shokofin_shoko_version().await {
        Ok(Some(version)) => {
            shokofin.detail(format!("Reaches Shoko {version}"));
        }
        Ok(None) => {
            shokofin.detail("Reaches Shoko");
        }
        Err(error) if error.status() == Some(502) => {
            shokofin.error("Shokofin can't reach Shoko: check its connection settings in Jellyfin");
        }
        Err(error) => {
            shokofin.warn(format!("Whether Shokofin reaches Shoko could not be checked: {error}"));
        }
    }
    match client.shokofin_signalr().await {
        Ok(link) if jellyfin::link_connected(&link) => {
            shokofin.detail("Live link to Shoko: connected, so new files arrive without a library scan");
        }
        Ok(link) => {
            let link_state = field(&link, "State").and_then(Value::as_str).unwrap_or("down").to_lowercase();
            shokofin.error(format!(
                "Its live link to Shoko is {link_state}: new files reach Jellyfin only through library scans. Connect it in \
                 Shokofin's SignalR settings"
            ));
        }
        Err(error) => {
            shokofin.warn(format!("Its live link to Shoko could not be checked: {error}"));
        }
    }
    if let Ok(config) = client.shokofin_configuration().await {
        if field(&config, "SignalR_AutoConnectEnabled").and_then(Value::as_bool) == Some(false) {
            shokofin.warn("Auto Connect on Start is off: the live link to Shoko stays down after Jellyfin restarts");
        }
        if field(&config, "SignalR_FileEvents").and_then(Value::as_bool) == Some(false) {
            shokofin.warn("File Events are off for new libraries: new files wait for a library scan");
        }
        if let Some(structure) = field(&config, "DefaultLibraryStructure").map(structure_name) {
            shokofin.detail(format!("Library structure: {structure}"));
            let grouping = crate::app::read_section(state, "groups").await.ok();
            let sync_on = grouping.as_ref().and_then(|section| section["groupSync"].as_str()).is_some_and(|mode| mode != "off");
            if sync_on && structure != "Shoko groups" {
                shokofin.detail("Shoko Groups sync is on, but this structure doesn't build shows from groups (docs/shokofin.md)");
            }
        }
    }
    (jellyfin, shokofin.finish("Connected"))
}

/// Shokofin's library structure setting, by name or number.
pub(crate) fn structure_name(value: &Value) -> &'static str {
    match value.as_str().map(str::to_ascii_lowercase).as_deref() {
        Some("shoko_groups") => "Shoko groups",
        Some("anidb_anime") => "AniDB anime",
        Some("tmdb_seriesandmovies") => "TheMovieDb shows and movies",
        Some("none") => "not set",
        Some(_) => "other",
        None => match value.as_i64() {
            Some(1) => "AniDB anime",
            Some(2) => "Shoko groups",
            Some(3) => "TheMovieDb shows and movies",
            _ => "not set",
        },
    }
}

// ── Prowlarr ────────────────────────────────────────────────────────────────

async fn prowlarr(state: &AppState) -> ServiceStatus {
    let mut row = ServiceStatus::new("prowlarr", "Prowlarr", "/settings/indexers");
    let config = state.store.prowlarr_config().await.ok().flatten().unwrap_or_default();
    let client = match crate::integrations::prowlarr_client(&config, state) {
        Ok(Some(client)) => client,
        Ok(None) => return row.not_configured("Set Prowlarr's URL and API key in Settings > Indexers"),
        Err(error) => {
            row.error(error.message());
            return row.finish("");
        }
    };
    match client.status().await {
        Ok(status) => row.version = Some(status.version),
        Err(error) => {
            row.error(format!("Prowlarr did not answer: {error}"));
            return row.finish("");
        }
    }
    let indexers = state.store.prowlarr_indexers().await.unwrap_or_default();
    let enabled = indexers.iter().filter(|indexer| indexer.enabled).count();
    row.detail(format!("{enabled} of {} indexers enabled", indexers.len()));
    let now = time::OffsetDateTime::now_utc();
    let backing_off: Vec<&str> = indexers
        .iter()
        .filter(|indexer| indexer.disabled_till.as_deref().and_then(sonoko_store::parse_time).is_some_and(|till| till > now))
        .map(|indexer| indexer.name.as_str())
        .collect();
    if !backing_off.is_empty() {
        row.warn(format!("Indexers paused after failures: {}", backing_off.join(", ")));
    }
    if !indexers.is_empty() && enabled == 0 {
        row.warn("No indexers are enabled in Prowlarr");
    }
    row.finish("Connected")
}

// ── Download clients ────────────────────────────────────────────────────────

async fn download_clients(state: &AppState) -> Vec<ServiceStatus> {
    let rows = state.store.download_clients().await.unwrap_or_default();
    let checks = rows.iter().map(|client| async move {
        let service = if client.implementation == "Sabnzbd" { "sabnzbd" } else { "qbittorrent" };
        let mut row = ServiceStatus::new(service, client.name.clone(), "/settings/downloadclients");
        if !client.enable {
            row.state = ServiceState::Disabled;
            row.message = "Disabled in Settings > Download Clients".into();
            return row;
        }
        match tokio::time::timeout(CHECK_TIMEOUT, crate::integrations::test_client_row(state, client)).await {
            Ok(Ok(health)) => {
                row.version = Some(health.version);
                row.detail(format!("Category {}", health.category));
            }
            Ok(Err(error)) => {
                row.error(error.message());
            }
            Err(_) => {
                row.error(format!("{} did not answer within {} seconds", client.name, CHECK_TIMEOUT.as_secs()));
            }
        }
        row.finish("Connected")
    });
    let mut out = futures_util::future::join_all(checks).await;
    for (implementation, service, name) in [("Sabnzbd", "sabnzbd", "SABnzbd"), ("QBittorrent", "qbittorrent", "qBittorrent")] {
        if !rows.iter().any(|row| row.implementation == implementation) {
            out.push(
                ServiceStatus::new(service, name, "/settings/downloadclients")
                    .not_configured("Not set up: add it in Settings > Download Clients to use it"),
            );
        }
    }
    // SABnzbd rows first, then qBittorrent's, each in the order they were added.
    out.sort_by_key(|row| row.service == "qbittorrent");
    out
}

// ── API ─────────────────────────────────────────────────────────────────────

fn answer(checked_at: String, services: Vec<ServiceStatus>) -> Json<Value> {
    Json(serde_json::json!({ "checkedAt": checked_at, "services": services }))
}

/// `GET /api/v3/system/services`: the last check (checked now if none has run yet).
pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    if let Some((at, services)) = state.services.get() {
        return Ok(answer(at, services));
    }
    let services = refresh(&state).await;
    Ok(answer(state.services.get().map(|(at, _)| at).unwrap_or_default(), services))
}

/// `POST /api/v3/system/services/check`: checks every service now.
pub async fn check(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let services = refresh(&state).await;
    Ok(answer(state.services.get().map(|(at, _)| at).unwrap_or_default(), services))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_issue_decides() {
        let mut row = ServiceStatus::new("shoko", "Shoko", "/settings/shoko");
        row.warn("slow").error("down").detail("fact");
        let row = row.finish("Connected");
        assert_eq!((row.state, row.message.as_str()), (ServiceState::Error, "down"));
        let fine = ServiceStatus::new("shoko", "Shoko", "/settings/shoko").finish("Connected");
        assert_eq!((fine.state, fine.message.as_str()), (ServiceState::Ok, "Connected"));
    }

    #[test]
    fn structures_are_named() {
        assert_eq!(structure_name(&serde_json::json!("Shoko_Groups")), "Shoko groups");
        assert_eq!(structure_name(&serde_json::json!(1)), "AniDB anime");
    }
}

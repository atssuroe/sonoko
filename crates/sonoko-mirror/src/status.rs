//! What Sonoko knows about its Shoko connection, for `/system/status` and `/health`.

use std::sync::{Arc, RwLock};

use serde::Serialize;
use sonoko_shoko::models::{PluginStatus, SuspensionProviderStatus};

/// The companion plugin API version this build speaks.
pub const PLUGIN_API_VERSION: i64 = 1;

/// The Shoko connection as last seen.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShokoStatus {
    /// Whether Shoko settings are present at all.
    pub configured: bool,
    /// Whether the last call to Shoko worked.
    pub reachable: bool,
    pub version: Option<String>,
    pub last_error: Option<String>,
    pub last_contact_at: Option<String>,
    pub signalr_connected: bool,
    /// Why the event feed is down, when it is.
    pub signalr_error: Option<String>,
    pub signalr_feeds: Vec<String>,
    /// The companion plugin, when installed.
    pub plugin: Option<PluginStatus>,
    /// Whether the plugin was looked for yet.
    pub plugin_checked: bool,
    /// Shoko's AniDB suspension providers ("AniDB HTTP", "AniDB UDP", "AniDB MyList").
    pub anidb: Vec<SuspensionProviderStatus>,
    pub mirror: MirrorProgress,
}

/// The initial mirror and re-syncs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorProgress {
    pub running: bool,
    /// `full` or `files`.
    pub kind: Option<String>,
    pub step: Option<String>,
    pub page: Option<u32>,
    pub total: Option<i64>,
    pub last_completed_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HealthLevel {
    Ok,
    Notice,
    Warning,
    Error,
}

/// One health finding, shaped like Sonarr's `/health` entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheck {
    pub source: String,
    #[serde(rename = "type")]
    pub level: HealthLevel,
    pub message: String,
}

impl HealthCheck {
    fn new(source: &str, level: HealthLevel, message: impl Into<String>) -> Self {
        Self { source: source.to_string(), level, message: message.into() }
    }
}

/// Shared, cheap to clone.
#[derive(Clone, Default)]
pub struct StatusBoard {
    inner: Arc<RwLock<ShokoStatus>>,
}

impl StatusBoard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> ShokoStatus {
        self.inner.read().expect("status lock").clone()
    }

    pub fn update(&self, change: impl FnOnce(&mut ShokoStatus)) {
        change(&mut self.inner.write().expect("status lock"));
    }

    pub(crate) fn contact_ok(&self) {
        self.update(|status| {
            status.reachable = true;
            status.last_error = None;
            status.last_contact_at = Some(sonoko_store::now());
        });
    }

    pub(crate) fn contact_failed(&self, error: &impl std::fmt::Display) {
        let message = error.to_string();
        self.update(|status| {
            status.reachable = false;
            status.signalr_connected = false;
            status.last_error = Some(message);
        });
    }

    pub(crate) fn set_suspensions(&self, all: Vec<SuspensionProviderStatus>) {
        self.update(|status| status.anidb = all.into_iter().filter(SuspensionProviderStatus::is_anidb).collect());
    }

    pub(crate) fn update_suspension(&self, changed: SuspensionProviderStatus) {
        if !changed.is_anidb() {
            return;
        }
        self.update(|status| match status.anidb.iter_mut().find(|known| known.id == changed.id) {
            Some(known) => *known = changed,
            None => status.anidb.push(changed),
        });
    }

    /// The health findings for everything Shoko-related.
    pub fn health(&self) -> Vec<HealthCheck> {
        health_of(&self.snapshot())
    }
}

/// Health findings from a status snapshot.
pub fn health_of(status: &ShokoStatus) -> Vec<HealthCheck> {
    let mut checks = Vec::new();
    if !status.configured {
        checks.push(HealthCheck::new(
            "ShokoConnection",
            HealthLevel::Error,
            "Shoko is not configured. Set its URL and an API key or admin user in Settings > Shoko.",
        ));
        return checks;
    }
    if !status.reachable {
        let reason = status.last_error.as_deref().unwrap_or("not contacted yet");
        checks.push(HealthCheck::new(
            "ShokoConnection",
            HealthLevel::Error,
            format!("Shoko is unreachable: {reason}. Sonoko serves the last mirror read-only."),
        ));
        return checks;
    }
    if let Some(version) = &status.version
        && !version.starts_with("6.")
    {
        checks.push(HealthCheck::new("ShokoVersion", HealthLevel::Warning, format!("Shoko {version} is not a supported version (6.x).")));
    }
    if !status.signalr_connected {
        let reason = status.signalr_error.as_deref().map(|reason| format!(" ({reason})")).unwrap_or_default();
        checks.push(HealthCheck::new(
            "ShokoEvents",
            HealthLevel::Warning,
            format!("Not connected to Shoko's event feed{reason}; changes in Shoko reach Sonoko only on the next re-sync."),
        ));
    }
    match (&status.plugin, status.plugin_checked) {
        (None, true) => checks.push(HealthCheck::new(
            "CompanionPlugin",
            HealthLevel::Warning,
            "The Shoko.Plugin.Sonoko companion plugin is not installed in Shoko; Shoko will not fetch related anime by itself.",
        )),
        (Some(plugin), _) if plugin.api_version != PLUGIN_API_VERSION => checks.push(HealthCheck::new(
            "CompanionPlugin",
            HealthLevel::Warning,
            format!(
                "The companion plugin speaks API version {}, but this Sonoko speaks {PLUGIN_API_VERSION}. Update the older of the two.",
                plugin.api_version
            ),
        )),
        (Some(plugin), _) if !plugin.enabled => {
            checks.push(HealthCheck::new(
                "CompanionPlugin",
                HealthLevel::Notice,
                "The companion plugin is installed but switched off in Shoko.",
            ));
        }
        _ => {}
    }
    for provider in status.anidb.iter().filter(|provider| provider.is_suspended) {
        let until = provider.resumes_at.as_deref().map(|at| format!(" until {at}")).unwrap_or_default();
        let reason = provider.suspensions.iter().filter_map(|s| s.reason.as_deref()).next().map(|r| format!(" ({r})")).unwrap_or_default();
        checks.push(HealthCheck::new(
            "AniDbSuspension",
            HealthLevel::Warning,
            format!("Shoko has paused {}{until}{reason}. New anime data waits until then.", provider.name),
        ));
    }
    if let Some(error) = &status.mirror.last_error {
        checks.push(HealthCheck::new("ShokoMirror", HealthLevel::Error, format!("The last sync with Shoko failed: {error}")));
    } else if status.mirror.last_completed_at.is_none() && !status.mirror.running {
        checks.push(HealthCheck::new("ShokoMirror", HealthLevel::Notice, "The initial mirror of Shoko has not run yet."));
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> ShokoStatus {
        ShokoStatus {
            configured: true,
            reachable: true,
            version: Some("6.0.1.0".into()),
            signalr_connected: true,
            plugin_checked: true,
            plugin: Some(PluginStatus { plugin: "sonoko".into(), version: Some("0.1.0".into()), api_version: 1, enabled: true }),
            mirror: MirrorProgress { last_completed_at: Some("2026-12-16T09:00:00.000000Z".into()), ..Default::default() },
            ..Default::default()
        }
    }

    #[test]
    fn a_healthy_connection_has_no_findings() {
        assert!(health_of(&healthy()).is_empty());
    }

    #[test]
    fn findings() {
        let unconfigured = ShokoStatus::default();
        assert_eq!(health_of(&unconfigured)[0].level, HealthLevel::Error);

        let mut status = healthy();
        status.reachable = false;
        status.last_error = Some("connection refused".into());
        let checks = health_of(&status);
        assert_eq!(checks.len(), 1);
        assert!(checks[0].message.contains("connection refused"));

        let mut status = healthy();
        status.version = Some("5.1.0".into());
        status.signalr_connected = false;
        status.plugin = None;
        status.anidb = vec![SuspensionProviderStatus {
            id: "x".into(),
            name: "AniDB HTTP".into(),
            description: None,
            is_suspended: true,
            resumes_at: Some("2026-12-17T09:00:00Z".into()),
            retry_after_seconds: Some(60),
            suspensions: vec![],
        }];
        status.mirror.last_error = Some("boom".into());
        let sources: Vec<String> = health_of(&status).into_iter().map(|check| check.source).collect();
        assert_eq!(sources, vec!["ShokoVersion", "ShokoEvents", "CompanionPlugin", "AniDbSuspension", "ShokoMirror"]);
    }
}

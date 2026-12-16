//! `config.yaml`: bootstrap settings only (the design bible keeps everything else in the database).
//!
//! In M0 the Shoko connection is read from here too, because there is no
//! settings UI yet. It moves to the database, encrypted with
//! `SONOKO_SECRET_KEY`, when the settings pages arrive. Each Shoko setting can
//! be overridden by an environment variable.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct Config {
    pub bind_address: String,
    pub port: u16,
    pub url_base: String,
    /// A tracing filter such as `info` or `sonoko=debug,info`.
    pub log_level: String,
    /// `text` or `json`.
    pub log_format: String,
    pub api_key: String,
    pub shoko: ShokoConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct ShokoConfig {
    /// Shoko's base URL, such as `http://shoko:8111`. Empty: not configured.
    pub url: String,
    /// A token made in Shoko. Preferred over a user and password.
    pub api_key: String,
    /// A Shoko admin user (admin is needed for the full episode list).
    pub username: String,
    pub password: String,
    pub device: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind_address: "0.0.0.0".into(),
            port: 8995,
            url_base: String::new(),
            log_level: "info".into(),
            log_format: "text".into(),
            api_key: String::new(),
            shoko: ShokoConfig::default(),
        }
    }
}

impl Default for ShokoConfig {
    fn default() -> Self {
        Self { url: String::new(), api_key: String::new(), username: String::new(), password: String::new(), device: "sonoko".into() }
    }
}

/// A new random API key: 32 hex characters.
pub fn new_api_key() -> String {
    let bytes: [u8; 16] = rand::rng().random();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Reads `config.yaml` from the config folder, creating it (with a new API key) on first run.
pub fn load(dir: &Path) -> Result<(Config, PathBuf)> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create the config folder {}", dir.display()))?;
    let path = dir.join("config.yaml");
    let mut config: Config = if path.exists() {
        let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        serde_yaml::from_str(&text).with_context(|| format!("{} is not valid", path.display()))?
    } else {
        Config::default()
    };
    if config.api_key.is_empty() || !path.exists() {
        if config.api_key.is_empty() {
            config.api_key = new_api_key();
        }
        save(&path, &config)?;
    }
    Ok((config, path))
}

fn save(path: &Path, config: &Config) -> Result<()> {
    let text = format!(
        "# Sonoko bootstrap settings. Everything else is set in the app.\n# The Shoko section is temporary (M0): it moves into the app's settings.\n{}",
        serde_yaml::to_string(config)?
    );
    std::fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))?;
    restrict(path);
    Ok(())
}

#[cfg(unix)]
fn restrict(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    // It holds the API key and possibly Shoko credentials.
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict(_path: &Path) {}

/// Applies `SONOKO_*` environment overrides.
pub fn apply_env(config: &mut Config, env: impl Fn(&str) -> Option<String>) -> Result<()> {
    if let Some(port) = env("SONOKO_PORT") {
        config.port = port.parse().with_context(|| format!("SONOKO_PORT is not a port: {port}"))?;
    }
    let text = |name: &str, field: &mut String| {
        if let Some(value) = env(name) {
            *field = value;
        }
    };
    text("SONOKO_BIND_ADDRESS", &mut config.bind_address);
    text("SONOKO_URL_BASE", &mut config.url_base);
    text("SONOKO_LOG_LEVEL", &mut config.log_level);
    text("SONOKO_LOG_FORMAT", &mut config.log_format);
    text("SONOKO_SHOKO_URL", &mut config.shoko.url);
    text("SONOKO_SHOKO_API_KEY", &mut config.shoko.api_key);
    text("SONOKO_SHOKO_USERNAME", &mut config.shoko.username);
    text("SONOKO_SHOKO_PASSWORD", &mut config.shoko.password);
    text("SONOKO_SHOKO_DEVICE", &mut config.shoko.device);
    if !config.url_base.is_empty() && !config.url_base.starts_with('/') {
        config.url_base = format!("/{}", config.url_base);
    }
    if !matches!(config.log_format.as_str(), "text" | "json") {
        bail!("log_format must be text or json, not {}", config.log_format);
    }
    Ok(())
}

/// The Shoko settings, or `None` when no URL is set.
pub fn shoko_settings(config: &ShokoConfig) -> Result<Option<sonoko_shoko::ShokoSettings>> {
    if config.url.trim().is_empty() {
        return Ok(None);
    }
    let base_url: url::Url = config.url.trim().parse().with_context(|| format!("shoko.url is not a URL: {}", config.url))?;
    let auth = if !config.api_key.is_empty() {
        sonoko_shoko::ShokoAuth::ApiKey(config.api_key.clone())
    } else if !config.username.is_empty() {
        sonoko_shoko::ShokoAuth::Password { username: config.username.clone(), password: config.password.clone() }
    } else {
        bail!("shoko.url is set, but neither shoko.api_key nor shoko.username is");
    };
    Ok(Some(sonoko_shoko::ShokoSettings { base_url, auth, device: config.device.clone() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_writes_a_config_with_a_key_and_later_runs_keep_it() {
        let dir = std::env::temp_dir().join(format!("sonoko-config-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (first, path) = load(&dir).unwrap();
        assert_eq!(first.api_key.len(), 32);
        assert_eq!(first.port, 8995);
        let (second, _) = load(&dir).unwrap();
        assert_eq!(first, second);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // A hand-written partial file gets defaults for the rest.
        std::fs::write(&path, "port: 9000\nshoko:\n  url: http://shoko:8111\n  api_key: abc\n").unwrap();
        let (partial, _) = load(&dir).unwrap();
        assert_eq!((partial.port, partial.shoko.device.as_str(), partial.api_key.len()), (9000, "sonoko", 32));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn environment_overrides() {
        let mut config = Config::default();
        let env = |name: &str| match name {
            "SONOKO_PORT" => Some("9100".to_string()),
            "SONOKO_URL_BASE" => Some("sonoko".to_string()),
            "SONOKO_SHOKO_URL" => Some("http://shoko:8111".to_string()),
            "SONOKO_SHOKO_USERNAME" => Some("admin".to_string()),
            _ => None,
        };
        apply_env(&mut config, env).unwrap();
        assert_eq!((config.port, config.url_base.as_str()), (9100, "/sonoko"));
        let settings = shoko_settings(&config.shoko).unwrap().unwrap();
        assert!(matches!(settings.auth, sonoko_shoko::ShokoAuth::Password { ref username, .. } if username == "admin"));
        assert!(apply_env(&mut config, |name| (name == "SONOKO_PORT").then(|| "x".to_string())).is_err());
    }

    #[test]
    fn shoko_settings_need_a_url_and_credentials() {
        assert!(shoko_settings(&ShokoConfig::default()).unwrap().is_none());
        let missing = ShokoConfig { url: "http://shoko:8111".into(), ..Default::default() };
        assert!(shoko_settings(&missing).is_err());
        let keyed = ShokoConfig { url: "http://shoko:8111".into(), api_key: "k".into(), ..Default::default() };
        assert!(matches!(shoko_settings(&keyed).unwrap().unwrap().auth, sonoko_shoko::ShokoAuth::ApiKey(_)));
    }
}

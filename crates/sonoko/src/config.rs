//! `config.yaml`: bootstrap settings only (the design bible keeps everything else in the database).
//!
//! Until M2 the Shoko connection was kept here too. It now lives in the database (secrets sealed with
//! `SONOKO_SECRET_KEY`) and is edited in the app; a `shoko` section found here is moved there at start and removed
//! from the file. `SONOKO_SHOKO_*` environment variables still set it, at every start.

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
    /// Only read, to move it into the database.
    #[serde(skip_serializing_if = "ShokoConfig::is_empty")]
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

impl ShokoConfig {
    pub fn is_empty(&self) -> bool {
        self.url.is_empty() && self.api_key.is_empty() && self.username.is_empty() && self.password.is_empty()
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

/// Writes `config.yaml`.
pub fn save(path: &Path, config: &Config) -> Result<()> {
    let text = format!("# Sonoko bootstrap settings. Everything else is set in the app.\n{}", serde_yaml::to_string(config)?);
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
    if !config.url_base.is_empty() && !config.url_base.starts_with('/') {
        config.url_base = format!("/{}", config.url_base);
    }
    if !matches!(config.log_format.as_str(), "text" | "json") {
        bail!("log_format must be text or json, not {}", config.log_format);
    }
    Ok(())
}

/// The Shoko settings that `SONOKO_SHOKO_*` variables set, each `None` when its variable is not set.
#[derive(Debug, Default, PartialEq)]
pub struct ShokoEnv {
    pub url: Option<String>,
    pub api_key: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub device: Option<String>,
}

impl ShokoEnv {
    pub fn read(env: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            url: env("SONOKO_SHOKO_URL"),
            api_key: env("SONOKO_SHOKO_API_KEY"),
            username: env("SONOKO_SHOKO_USERNAME"),
            password: env("SONOKO_SHOKO_PASSWORD"),
            device: env("SONOKO_SHOKO_DEVICE"),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The stored Shoko connection with a legacy `config.yaml` section and then the environment laid over it.
/// `None` when neither changes anything.
pub fn merge_shoko(
    stored: Option<sonoko_store::ShokoConfigRow>,
    file: &ShokoConfig,
    env: &ShokoEnv,
    secrets: &sonoko_store::SecretBox,
) -> Option<sonoko_store::ShokoConfigRow> {
    if file.is_empty() && env.is_empty() {
        return None;
    }
    let mut row = stored.unwrap_or_else(|| sonoko_store::ShokoConfigRow { device: "sonoko".into(), ..Default::default() });
    if !file.is_empty() {
        row.url = file.url.trim().to_string();
        row.username = file.username.clone();
        row.password_enc = secrets.seal_optional(&file.password);
        row.api_key_enc = secrets.seal_optional(&file.api_key);
        row.device = file.device.clone();
    }
    if let Some(url) = &env.url {
        row.url = url.trim().to_string();
    }
    if let Some(username) = &env.username {
        row.username = username.trim().to_string();
    }
    if let Some(password) = &env.password {
        row.password_enc = secrets.seal_optional(password);
    }
    if let Some(api_key) = &env.api_key {
        row.api_key_enc = secrets.seal_optional(api_key);
    }
    if let Some(device) = &env.device {
        row.device = device.trim().to_string();
    }
    Some(row)
}

/// The key that seals secrets: `SONOKO_SECRET_KEY`, else `secret.key` in the config folder (made on first use).
/// Answers the key text and, when it came from the file, the file's path.
pub fn secret_key(dir: &Path, env: impl Fn(&str) -> Option<String>) -> Result<(String, Option<PathBuf>)> {
    if let Some(key) = env("SONOKO_SECRET_KEY").filter(|key| !key.trim().is_empty()) {
        if key.trim().len() < sonoko_store::MIN_KEY_LEN {
            bail!("SONOKO_SECRET_KEY must be at least {} characters", sonoko_store::MIN_KEY_LEN);
        }
        return Ok((key.trim().to_string(), None));
    }
    let path = dir.join("secret.key");
    if path.exists() {
        let key = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        if key.trim().len() < sonoko_store::MIN_KEY_LEN {
            bail!("{} must hold at least {} characters", path.display(), sonoko_store::MIN_KEY_LEN);
        }
        return Ok((key.trim().to_string(), Some(path)));
    }
    let key = sonoko_store::SecretBox::generate_key_text();
    std::fs::write(&path, format!("{key}\n")).with_context(|| format!("cannot write {}", path.display()))?;
    restrict(&path);
    Ok((key, Some(path)))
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
            _ => None,
        };
        apply_env(&mut config, env).unwrap();
        assert_eq!((config.port, config.url_base.as_str()), (9100, "/sonoko"));
        assert!(apply_env(&mut config, |name| (name == "SONOKO_PORT").then(|| "x".to_string())).is_err());
    }

    #[test]
    fn shoko_settings_from_the_file_then_the_environment_go_into_the_database() {
        let secrets = sonoko_store::SecretBox::new(&sonoko_store::SecretBox::generate_key_text()).unwrap();
        assert_eq!(merge_shoko(None, &ShokoConfig::default(), &ShokoEnv::default(), &secrets), None);
        let file = ShokoConfig { url: "http://shoko:8111".into(), api_key: "file-key".into(), ..Default::default() };
        let row = merge_shoko(None, &file, &ShokoEnv::default(), &secrets).unwrap();
        assert_eq!((row.url.as_str(), row.device.as_str()), ("http://shoko:8111", "sonoko"));
        assert_eq!(secrets.open_optional(row.api_key_enc.as_deref()).unwrap(), "file-key");
        let env = ShokoEnv::read(|name| match name {
            "SONOKO_SHOKO_USERNAME" => Some("admin".to_string()),
            "SONOKO_SHOKO_API_KEY" => Some(String::new()),
            _ => None,
        });
        let row = merge_shoko(Some(row), &ShokoConfig::default(), &env, &secrets).unwrap();
        assert_eq!((row.url.as_str(), row.username.as_str(), row.api_key_enc.as_deref()), ("http://shoko:8111", "admin", None));
    }

    #[test]
    fn the_secret_key_comes_from_the_environment_or_a_file_made_once() {
        let dir = std::env::temp_dir().join(format!("sonoko-key-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (made, path) = secret_key(&dir, |_| None).unwrap();
        assert!(path.is_some());
        assert_eq!(secret_key(&dir, |_| None).unwrap().0, made);
        let long = "x".repeat(40);
        assert_eq!(secret_key(&dir, |_| Some(long.clone())).unwrap(), (long, None));
        assert!(secret_key(&dir, |_| Some("short".into())).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

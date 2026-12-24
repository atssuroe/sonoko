//! The Sonoko server.

mod config;

use std::path::PathBuf;

use anyhow::{Context, Result};
use sha2::Digest;
use sonoko_api::{AppInfo, AppState, UiSource};
use sonoko_library::Library;
use sonoko_mirror::{ServiceOptions, ShokoLink, StatusBoard};
use sonoko_store::{SecretBox, Store};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

const USAGE: &str = "Usage: sonoko [--config-dir <path>]

Runs the Sonoko server. Settings are read from <config-dir>/config.yaml,
created with defaults and a new API key on first run. The config folder is
taken from --config-dir, else SONOKO_CONFIG_DIR, else /config when it exists,
else ./config.";

fn config_dir() -> Result<PathBuf> {
    let mut args = std::env::args().skip(1);
    let mut dir = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config-dir" => dir = Some(PathBuf::from(args.next().context("--config-dir needs a path")?)),
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("sonoko {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument {other}\n\n{USAGE}"),
        }
    }
    Ok(dir
        .or_else(|| std::env::var_os("SONOKO_CONFIG_DIR").map(PathBuf::from))
        .unwrap_or_else(|| if PathBuf::from("/config").is_dir() { PathBuf::from("/config") } else { PathBuf::from("config") }))
}

fn init_logging(config: &config::Config) {
    let filter = EnvFilter::try_new(&config.log_level).unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if config.log_format == "json" {
        builder.json().init();
    } else {
        builder.init();
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let dir = config_dir()?;
    let (mut config, config_path) = config::load(&dir)?;
    config::apply_env(&mut config, |name| std::env::var(name).ok())?;
    init_logging(&config);
    info!(version = env!("CARGO_PKG_VERSION"), config = %config_path.display(), "starting Sonoko");

    let db_path = dir.join("sonoko.db");
    match sonoko_store::apply_staged_restore(&db_path) {
        Ok(Some(kept)) => info!(previous = %kept.display(), "restored a backup; the database it replaced is kept"),
        Ok(None) => {}
        Err(error) => error!(%error, "could not apply the staged restore; starting with the current database"),
    }
    let store = Store::open(&db_path).await.with_context(|| format!("cannot open the database {}", db_path.display()))?;
    info!(database = %db_path.display(), schema = store.schema_version().await?, "database ready");

    let (key_text, key_file) = config::secret_key(&dir, |name| std::env::var(name).ok())?;
    let secrets = SecretBox::new(&key_text)?;
    if let Some(path) = &key_file {
        warn!(
            file = %path.display(),
            "SONOKO_SECRET_KEY is not set: secrets are sealed with a key kept next to the database; set SONOKO_SECRET_KEY (and keep it out of backups) to protect them"
        );
    }
    let mut unopenable = Vec::new();
    for (what, sealed) in store.sealed_secrets().await? {
        if secrets.open(&sealed).is_err() {
            error!(secret = %what, "a stored secret cannot be opened with this key; enter it again in Settings");
            unopenable.push(what);
        }
    }

    // Shoko settings from an old config.yaml or the environment go into the database.
    let shoko_env = config::ShokoEnv::read(|name| std::env::var(name).ok());
    if let Some(row) = config::merge_shoko(store.shoko_config().await?, &config.shoko, &shoko_env, &secrets) {
        store.set_shoko_config(&row).await?;
        if !config.shoko.is_empty() {
            config.shoko = config::ShokoConfig::default();
            config::save(&config_path, &config)?;
            info!(config = %config_path.display(), "moved the Shoko settings from config.yaml into the database");
        }
        if !shoko_env.is_empty() {
            info!("Shoko settings taken from SONOKO_SHOKO_* variables");
        }
    }

    sonoko_api::seed_defaults(&store).await?;

    let status = StatusBoard::new();
    let library = Library::new(store.clone());
    let shoko = ShokoLink::new(library.clone(), status.clone(), ServiceOptions::default());
    let stored = store.shoko_config().await?.unwrap_or_default();
    match sonoko_api::shoko_settings(&stored, &secrets) {
        Ok(Some(settings)) => shoko.connect(Some(settings), true)?,
        Ok(None) => warn!("Shoko is not configured: set it in Settings > Shoko, or with SONOKO_SHOKO_URL and SONOKO_SHOKO_API_KEY"),
        Err(reason) => error!(%reason, "the stored Shoko settings do not work; fix them in Settings > Shoko"),
    }

    let info = AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        start_time: sonoko_store::now(),
        app_data: dir.display().to_string(),
        url_base: config.url_base.clone(),
        secret_key_file: key_file.map(|path| path.display().to_string()),
        unopenable_secrets: unopenable,
    };
    let mut state = AppState::new(store.clone(), library, status, info, &config.api_key, dir.join("MediaCover"));
    state.shoko = shoko.clone();
    state.secrets = secrets;
    // Session cookies are signed with a key derived from the secret key, so regenerating the API key keeps browsers
    // signed in.
    state.session_key = std::sync::Arc::new(sha2::Sha256::digest(format!("sonoko-session-v2|{key_text}").as_bytes()).into());
    let (saved_config, saved_path) = (std::sync::Arc::new(std::sync::Mutex::new(config.clone())), config_path.clone());
    state.save_api_key = Some(std::sync::Arc::new(move |key: &str| {
        let mut config = saved_config.lock().map_err(|_| "the config is locked".to_string())?;
        config.api_key = key.to_string();
        config::save(&saved_path, &config).map_err(|error| error.to_string())
    }));
    // The plugin archives served as a Shoko plugin repository: the image's (SONOKO_PLUGIN_DIR), then any dropped
    // into the config folder's `plugin` folder.
    state.plugin_dirs = std::env::var_os("SONOKO_PLUGIN_DIR").map(PathBuf::from).into_iter().chain([dir.join("plugin")]).collect();
    // AnimeSchedule.net's API, for a stand-in or a relay (SONOKO_ANIMESCHEDULE_URL); posters then come from its `img/`.
    if let Some(url) = std::env::var("SONOKO_ANIMESCHEDULE_URL").ok().filter(|url| !url.trim().is_empty()) {
        match url.trim().parse() {
            Ok(url) => state.schedule = sonoko_api::ScheduleState::new(url),
            Err(error) => tracing::warn!(%error, "SONOKO_ANIMESCHEDULE_URL is not a URL; using AnimeSchedule.net"),
        }
    }
    state.run_services = true;
    state.jobs = sonoko_jobs::Jobs::new(store.clone(), sonoko_jobs::JobOptions::default());
    info!(time_zone = %state.jobs.time_zone_name(), "scheduled tasks follow this time zone (set TZ to change it)");
    // For UI development: serve a front-end build from a folder instead of the one built in.
    if let Some(ui_dir) = std::env::var_os("SONOKO_UI_DIR") {
        info!(folder = %PathBuf::from(&ui_dir).display(), "serving the web UI from a folder");
        state.ui = UiSource::Dir(ui_dir.into());
    }
    if !state.ui.is_built() {
        warn!("this build has no web UI (ui/dist was missing); serving the basic franchise view");
    }
    let jobs = sonoko_api::start_jobs(&state).await?;
    let live_updates = sonoko_api::spawn_live_updates(state.clone());
    let address = format!("{}:{}", config.bind_address, config.port);
    let listener = tokio::net::TcpListener::bind(&address).await.with_context(|| format!("cannot listen on {address}"))?;
    info!(address = %listener.local_addr()?, url_base = %config.url_base, "listening");
    let control = state.control.clone();
    let stopping = {
        let control = control.clone();
        async move {
            tokio::select! {
                _ = shutdown_signal() => {}
                _ = control.restarting() => info!("restarting"),
            }
        }
    };
    // With each connection's address, for "disabled for local addresses".
    axum::serve(listener, sonoko_api::router(state).into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(stopping)
        .await?;

    info!("stopping");
    live_updates.abort();
    jobs.abort();
    shoko.stop();
    store.pool().close().await;
    if control.restart_requested() {
        restart_in_place()?;
    }
    Ok(())
}

/// Starts Sonoko again with the same arguments. On Unix the process image is replaced, so the PID stays (a
/// container's PID 1 keeps running); elsewhere a new process starts and this one ends.
fn restart_in_place() -> Result<()> {
    let exe = std::env::current_exe().context("cannot find the Sonoko binary to restart")?;
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = std::process::Command::new(&exe).args(&args).exec();
        Err(anyhow::anyhow!("cannot restart {}: {error}", exe.display()))
    }
    #[cfg(not(unix))]
    {
        std::process::Command::new(&exe).args(&args).spawn().with_context(|| format!("cannot restart {}", exe.display()))?;
        Ok(())
    }
}

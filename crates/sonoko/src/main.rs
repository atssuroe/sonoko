//! The Sonoko server.

mod config;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use sonoko_api::{AppInfo, AppState, UiSource};
use sonoko_library::Library;
use sonoko_mirror::{Fetcher, ServiceOptions, ShokoService, StatusBoard};
use sonoko_shoko::ShokoClient;
use sonoko_store::Store;
use tracing::{info, warn};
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
    let store = Store::open(&db_path).await.with_context(|| format!("cannot open the database {}", db_path.display()))?;
    info!(database = %db_path.display(), schema = store.schema_version().await?, "database ready");

    let status = StatusBoard::new();
    let library = Library::new(store.clone());
    let (service, shoko, fetcher) = match config::shoko_settings(&config.shoko)? {
        Some(settings) => {
            info!(url = %settings.base_url, "Shoko configured");
            let client = Arc::new(ShokoClient::new(settings)?);
            let options = ServiceOptions::default();
            let fetcher = Fetcher::new(client.clone(), store.clone(), status.clone(), &options);
            let service = ShokoService::new(client.clone(), library.clone(), status.clone(), options).spawn();
            (Some(service), Some(client), Some(fetcher))
        }
        None => {
            warn!("Shoko is not configured: set shoko.url and shoko.api_key (or a user) in config.yaml, or SONOKO_SHOKO_URL");
            (None, None, None)
        }
    };

    let info = AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        start_time: sonoko_store::now(),
        app_data: dir.display().to_string(),
        url_base: config.url_base.clone(),
    };
    let mut state = AppState::new(store.clone(), library, status, info, &config.api_key, dir.join("MediaCover"));
    state.shoko = shoko;
    state.fetcher = fetcher;
    // For UI development: serve a front-end build from a folder instead of the one built in.
    if let Some(ui_dir) = std::env::var_os("SONOKO_UI_DIR") {
        info!(folder = %PathBuf::from(&ui_dir).display(), "serving the web UI from a folder");
        state.ui = UiSource::Dir(ui_dir.into());
    }
    if !state.ui.is_built() {
        warn!("this build has no web UI (ui/dist was missing); serving the basic franchise view");
    }
    let live_updates = sonoko_api::spawn_live_updates(state.clone());
    let address = format!("{}:{}", config.bind_address, config.port);
    let listener = tokio::net::TcpListener::bind(&address).await.with_context(|| format!("cannot listen on {address}"))?;
    info!(address = %listener.local_addr()?, url_base = %config.url_base, "listening");
    axum::serve(listener, sonoko_api::router(state)).with_graceful_shutdown(shutdown_signal()).await?;

    info!("stopping");
    live_updates.abort();
    if let Some(service) = service {
        service.abort();
    }
    store.pool().close().await;
    Ok(())
}

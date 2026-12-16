//! The background task that keeps the mirror current.
//!
//! Each session: check Shoko (version, AniDB suspensions, companion plugin),
//! open the event feed, then sync while the feed's events queue up: a full
//! mirror the first time (or to finish an interrupted one), otherwise a files
//! re-sync to catch what happened while the feed was down. Then apply events
//! as they come, re-check Shoko every minute and run a full re-sync once a
//! day. When anything breaks, wait (2 s doubling to 5 min) and start a new
//! session.

use std::sync::Arc;
use std::time::Duration;

use sonoko_shoko::events::FEEDS;
use sonoko_shoko::signalr::HubConnection;
use sonoko_shoko::{ShokoClient, ShokoError, ShokoEvent};
use sonoko_store::Store;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tracing::{error, info, warn};

use crate::live::apply_event;
use crate::mirror::{MirrorError, MirrorKind, MirrorOptions, run_mirror};
use crate::status::StatusBoard;

#[derive(Debug, Clone)]
pub struct ServiceOptions {
    pub mirror: MirrorOptions,
    /// How often a full re-sync runs while connected.
    pub full_resync_every: Duration,
    /// How often Shoko's version, suspensions and plugin are re-checked.
    pub check_every: Duration,
    pub backoff_start: Duration,
    pub backoff_max: Duration,
}

impl Default for ServiceOptions {
    fn default() -> Self {
        Self {
            mirror: MirrorOptions::default(),
            full_resync_every: Duration::from_secs(24 * 60 * 60),
            check_every: Duration::from_secs(60),
            backoff_start: Duration::from_secs(2),
            backoff_max: Duration::from_secs(300),
        }
    }
}

pub struct ShokoService {
    client: Arc<ShokoClient>,
    store: Store,
    status: StatusBoard,
    options: ServiceOptions,
}

enum Feed {
    Event(ShokoEvent),
    Closed(Option<ShokoError>),
}

/// Aborts the feed reader when a session ends.
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl ShokoService {
    pub fn new(client: Arc<ShokoClient>, store: Store, status: StatusBoard, options: ServiceOptions) -> Self {
        status.update(|status| status.configured = true);
        Self { client, store, status, options }
    }

    /// Runs until the task is aborted.
    pub fn spawn(self) -> JoinHandle<()> {
        tokio::spawn(async move { self.run().await })
    }

    async fn run(self) {
        let mut backoff = self.options.backoff_start;
        loop {
            let started = Instant::now();
            match self.session().await {
                Ok(()) => info!("Shoko closed the event feed; reconnecting"),
                Err(MirrorError::Shoko(ShokoError::SignalR(reason))) => {
                    // REST works but the event feed does not: report that, not an unreachable Shoko.
                    warn!(%reason, "Shoko's event feed is down");
                    self.status.update(|status| status.signalr_error = Some(reason));
                }
                Err(error) => {
                    warn!(%error, "lost the Shoko connection");
                    self.status.contact_failed(&error);
                }
            }
            self.status.update(|status| status.signalr_connected = false);
            // A session that lasted a while was a working connection: start the back-off over.
            if started.elapsed() > Duration::from_secs(60) {
                backoff = self.options.backoff_start;
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(self.options.backoff_max);
        }
    }

    /// Checks Shoko: version, AniDB suspensions and the companion plugin.
    pub async fn check(&self) -> Result<(), ShokoError> {
        let version = self.client.version().await?;
        let suspensions = self.client.suspensions().await?;
        let plugin = self.client.plugin_status().await;
        self.status.contact_ok();
        self.status.set_suspensions(suspensions);
        self.status.update(|status| {
            status.version = Some(version.server.version);
            match plugin {
                Ok(plugin) => {
                    status.plugin = plugin;
                    status.plugin_checked = true;
                }
                Err(error) => warn!(%error, "could not ask Shoko for the companion plugin"),
            }
        });
        Ok(())
    }

    async fn session(&self) -> Result<(), MirrorError> {
        self.check().await?;
        let url = self.client.aggregate_hub_url(FEEDS).await?;
        let mut hub = match HubConnection::connect(&url).await {
            Ok(hub) => hub,
            Err(error) => {
                // Without the feed, still make the first mirror (or finish an interrupted one), so there is data to show.
                if self.sync_kind().await? == MirrorKind::Full {
                    run_mirror(&self.client, &self.store, &self.status, MirrorKind::Full, self.options.mirror).await?;
                }
                return Err(error.into());
            }
        };
        self.status.update(|status| {
            status.signalr_connected = true;
            status.signalr_error = None;
        });
        info!("connected to Shoko's event feed");

        let (sender, mut feed) = mpsc::unbounded_channel();
        let _reader = AbortOnDrop(tokio::spawn(async move {
            loop {
                match hub.next().await {
                    Ok(Some(event)) => {
                        if sender.send(Feed::Event(event)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {
                        let _ = sender.send(Feed::Closed(None));
                        break;
                    }
                    Err(error) => {
                        let _ = sender.send(Feed::Closed(Some(error)));
                        break;
                    }
                }
            }
            hub.close().await;
        }));

        // Events queue in the channel while this runs, and are applied after it.
        let kind = self.sync_kind().await?;
        run_mirror(&self.client, &self.store, &self.status, kind, self.options.mirror).await?;

        let mut next_full = Instant::now() + self.options.full_resync_every;
        let mut check = tokio::time::interval_at(Instant::now() + self.options.check_every, self.options.check_every);
        loop {
            tokio::select! {
                message = feed.recv() => match message {
                    Some(Feed::Event(event)) => {
                        if let Err(error) = apply_event(&self.client, &self.store, &self.status, event).await {
                            // One bad event must not drop the feed; the next re-sync repairs the mirror.
                            error!(%error, "could not apply a Shoko event");
                        }
                    }
                    Some(Feed::Closed(None)) | None => return Ok(()),
                    Some(Feed::Closed(Some(error))) => return Err(error.into()),
                },
                _ = check.tick() => self.check().await?,
                _ = tokio::time::sleep_until(next_full) => {
                    run_mirror(&self.client, &self.store, &self.status, MirrorKind::Full, self.options.mirror).await?;
                    next_full = Instant::now() + self.options.full_resync_every;
                }
            }
        }
    }

    /// A full mirror when none has finished (or one was interrupted), otherwise a files re-sync.
    async fn sync_kind(&self) -> Result<MirrorKind, MirrorError> {
        let interrupted = self.store.cursor("mirror.run").await?.is_some();
        let completed = self.store.cursor("mirror.completed_at").await?.is_some();
        Ok(if interrupted || !completed { MirrorKind::Full } else { MirrorKind::Files })
    }
}

//! The background task that keeps the mirror current.
//!
//! Each session: check Shoko (version, AniDB suspensions, companion plugin),
//! open the event feed, then sync while the feed's events queue up: a full
//! mirror the first time (or to finish an interrupted one), otherwise a files
//! re-sync to catch what happened while the feed was down. Then apply events
//! as they come, re-check Shoko every minute, and run a full re-sync when one
//! is asked for (the daily "Shoko full re-sync" task does). When anything
//! breaks, wait (2 s doubling to 5 min) and start a new session.
//!
//! After each sync the franchises are recomputed; events batch up and, once
//! the feed has been quiet for a moment, recompute the franchises they touch.
//! Related anime Shoko has not cached are asked for, a few at a time.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use sonoko_library::Library;
use sonoko_shoko::events::FEEDS;
use sonoko_shoko::signalr::HubConnection;
use sonoko_shoko::{ShokoClient, ShokoError, ShokoEvent};
use sonoko_store::Store;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tracing::{error, info, warn};

use crate::live::apply_event;
use crate::mirror::{MirrorError, MirrorKind, MirrorOptions, run_mirror};
use crate::status::StatusBoard;

#[derive(Debug, Clone)]
pub struct ServiceOptions {
    pub mirror: MirrorOptions,
    /// How often Shoko's version, suspensions and plugin are re-checked.
    pub check_every: Duration,
    pub backoff_start: Duration,
    pub backoff_max: Duration,
    /// How long the feed must be quiet before batched events recompute franchises.
    pub settle: Duration,
    /// How many uncached related anime one pass asks Shoko to fetch.
    pub fetch_per_pass: usize,
    /// How long before the same anime is asked for again.
    pub fetch_again_after: Duration,
}

impl Default for ServiceOptions {
    fn default() -> Self {
        Self {
            mirror: MirrorOptions::default(),
            check_every: Duration::from_secs(60),
            backoff_start: Duration::from_secs(2),
            backoff_max: Duration::from_secs(300),
            settle: Duration::from_secs(2),
            fetch_per_pass: 50,
            fetch_again_after: Duration::from_secs(7 * 24 * 60 * 60),
        }
    }
}

/// A request for a full re-sync, answered when it ends.
pub type ResyncRequest = oneshot::Sender<Result<(), String>>;

pub struct ShokoService {
    client: Arc<ShokoClient>,
    resyncs: tokio::sync::Mutex<mpsc::UnboundedReceiver<ResyncRequest>>,
    library: Library,
    fetcher: Fetcher,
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
    pub fn new(client: Arc<ShokoClient>, library: Library, status: StatusBoard, options: ServiceOptions) -> Self {
        status.update(|status| status.configured = true);
        let store = library.store().clone();
        let fetcher = Fetcher::new(client.clone(), store.clone(), status.clone(), &options);
        let (_, resyncs) = mpsc::unbounded_channel();
        Self { client, resyncs: tokio::sync::Mutex::new(resyncs), library, fetcher, store, status, options }
    }

    /// Takes full re-sync requests from this channel (while connected; they wait while Shoko is down).
    pub fn with_resyncs(mut self, resyncs: mpsc::UnboundedReceiver<ResyncRequest>) -> Self {
        self.resyncs = tokio::sync::Mutex::new(resyncs);
        self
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
                    self.after_sync(MirrorKind::Full).await;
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
        self.after_sync(kind).await;

        let mut pending = Pending::default();
        let mut resyncs = self.resyncs.lock().await;
        let mut check = tokio::time::interval_at(Instant::now() + self.options.check_every, self.options.check_every);
        loop {
            tokio::select! {
                message = feed.recv() => match message {
                    Some(Feed::Event(event)) => {
                        pending.note(&event, self.options.settle);
                        if let Err(error) = apply_event(&self.client, &self.store, &self.status, event).await {
                            // One bad event must not drop the feed; the next re-sync repairs the mirror.
                            error!(%error, "could not apply a Shoko event");
                        }
                    }
                    Some(Feed::Closed(None)) | None => return Ok(()),
                    Some(Feed::Closed(Some(error))) => return Err(error.into()),
                },
                _ = check.tick() => self.check().await?,
                _ = sleep_until_some(pending.due) => self.settle(std::mem::take(&mut pending)).await,
                Some(reply) = resyncs.recv() => {
                    match run_mirror(&self.client, &self.store, &self.status, MirrorKind::Full, self.options.mirror).await {
                        Ok(_) => {
                            self.after_sync(MirrorKind::Full).await;
                            let _ = reply.send(Ok(()));
                        }
                        Err(error) => {
                            let _ = reply.send(Err(error.to_string()));
                            return Err(error);
                        }
                    }
                }
            }
        }
    }

    /// Recomputes every franchise after a full sync; after a files-only sync, refreshes episode status (files never
    /// change a layout). Franchise trouble is logged, never fatal to the feed.
    async fn after_sync(&self, kind: MirrorKind) {
        let done = if kind == MirrorKind::Full { self.library.recompute_all().await } else { self.library.files_synced().await };
        match done {
            Ok(summary) => {
                self.fetcher.fetch(summary.missing).await;
            }
            Err(error) => error!(%error, "could not recompute franchises"),
        }
    }

    /// Recomputes what a batch of events touched.
    async fn settle(&self, pending: Pending) {
        if !pending.aids.is_empty() {
            let aids: Vec<i64> = pending.aids.into_iter().collect();
            match self.library.anime_changed(&aids).await {
                Ok(summary) => {
                    self.fetcher.fetch(summary.missing).await;
                }
                Err(error) => error!(%error, "could not recompute franchises"),
            }
        } else if pending.files
            && let Err(error) = self.library.refresh_status().await
        {
            error!(%error, "could not refresh episode status");
        }
    }

    /// A full mirror when none has finished (or one was interrupted), otherwise a files re-sync.
    async fn sync_kind(&self) -> Result<MirrorKind, MirrorError> {
        let interrupted = self.store.cursor("mirror.run").await?.is_some();
        let completed = self.store.cursor("mirror.completed_at").await?.is_some();
        Ok(if interrupted || !completed { MirrorKind::Full } else { MirrorKind::Files })
    }
}

/// Events waiting to recompute franchises.
#[derive(Default)]
struct Pending {
    aids: BTreeSet<i64>,
    files: bool,
    due: Option<Instant>,
}

impl Pending {
    fn note(&mut self, event: &ShokoEvent, settle: Duration) {
        match event {
            ShokoEvent::AnimeChanged { aid, .. } | ShokoEvent::EpisodeChanged { aid, .. } => {
                self.aids.insert(*aid);
            }
            ShokoEvent::FileChanged { .. } | ShokoEvent::FileLocationDeleted { .. } => self.files = true,
            _ => return,
        }
        self.due = Some(Instant::now() + settle);
    }
}

async fn sleep_until_some(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due).await,
        None => std::future::pending().await,
    }
}

/// Asks Shoko to fetch anime it has not cached, so franchises fill in (bible: "fetching missing relations").
///
/// Through the companion plugin when it is there, else Shoko's own refresh route; never while AniDB is paused, at
/// most `fetch_per_pass` at a time, and each anime at most once per `fetch_again_after`.
#[derive(Clone)]
pub struct Fetcher {
    client: Arc<ShokoClient>,
    store: Store,
    status: StatusBoard,
    per_pass: usize,
    again_after: Duration,
}

impl Fetcher {
    pub fn new(client: Arc<ShokoClient>, store: Store, status: StatusBoard, options: &ServiceOptions) -> Self {
        Self { client, store, status, per_pass: options.fetch_per_pass, again_after: options.fetch_again_after }
    }

    /// Answers how many anime Shoko was asked for.
    pub async fn fetch(&self, missing: BTreeSet<i64>) -> usize {
        if missing.is_empty() {
            return 0;
        }
        let status = self.status.snapshot();
        if status.anidb.iter().any(|provider| provider.is_suspended) {
            info!(count = missing.len(), "AniDB is paused; not asking Shoko for uncached anime");
            return 0;
        }
        let plugin = status.plugin.as_ref().is_some_and(|plugin| plugin.enabled);
        let again_after = time::Duration::try_from(self.again_after).unwrap_or(time::Duration::WEEK);
        let cutoff = sonoko_store::format_time(time::OffsetDateTime::now_utc() - again_after);
        let mut asked = 0;
        for aid in missing {
            if asked >= self.per_pass {
                break;
            }
            let last = match self.store.pool().acquire().await {
                Ok(mut conn) => sonoko_store::fetch_requested_at(&mut conn, aid).await,
                Err(error) => Err(error.into()),
            };
            match last {
                Ok(Some(at)) if at > cutoff => continue,
                Ok(_) => {}
                Err(error) => {
                    error!(%error, "could not read the fetch ledger");
                    break;
                }
            }
            let (result, via) = if plugin {
                (self.client.plugin_fetch(aid).await.map(|_| ()), "plugin")
            } else {
                (self.client.refresh_anidb(aid).await, "refresh")
            };
            if let Err(error) = result {
                // Most likely a key without admin rights; the next pass tries again.
                warn!(aid, %error, "Shoko would not fetch an uncached anime");
                break;
            }
            asked += 1;
            if let Ok(mut conn) = self.store.pool().acquire().await
                && let Err(error) = sonoko_store::record_fetch_request(&mut conn, aid, via).await
            {
                error!(%error, "could not record a fetch request");
            }
        }
        if asked > 0 {
            info!(asked, "asked Shoko to fetch uncached anime");
        }
        asked
    }
}

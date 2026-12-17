//! The current Shoko connection, which the settings page can change while Sonoko runs.
//!
//! Holds the client, the fetcher and the background service for one set of settings. Connecting with new settings
//! stops the old service first; the mirror's cursors make an interrupted sync resume where it stopped.

use std::sync::{Arc, RwLock};

use sonoko_library::Library;
use sonoko_shoko::{ShokoClient, ShokoError, ShokoSettings};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::info;

use crate::service::{Fetcher, ResyncRequest, ServiceOptions, ShokoService};
use crate::status::{ShokoStatus, StatusBoard};

struct Active {
    client: Arc<ShokoClient>,
    fetcher: Fetcher,
    resyncs: mpsc::UnboundedSender<ResyncRequest>,
    service: Option<JoinHandle<()>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        if let Some(service) = self.service.take() {
            service.abort();
        }
    }
}

/// Shared, cheap to clone.
#[derive(Clone)]
pub struct ShokoLink {
    active: Arc<RwLock<Option<Active>>>,
    library: Library,
    status: StatusBoard,
    options: ServiceOptions,
}

impl ShokoLink {
    /// A link with no connection yet.
    pub fn new(library: Library, status: StatusBoard, options: ServiceOptions) -> Self {
        Self { active: Arc::default(), library, status, options }
    }

    /// The client, when Shoko is configured.
    pub fn client(&self) -> Option<Arc<ShokoClient>> {
        self.active.read().expect("link lock").as_ref().map(|active| active.client.clone())
    }

    /// The fetcher for uncached anime, when Shoko is configured.
    pub fn fetcher(&self) -> Option<Fetcher> {
        self.active.read().expect("link lock").as_ref().map(|active| active.fetcher.clone())
    }

    pub fn is_configured(&self) -> bool {
        self.active.read().expect("link lock").is_some()
    }

    /// Replaces the connection: stops the old service and, with settings, starts a new one (`run` = false only
    /// builds the client and fetcher, for tests).
    pub fn connect(&self, settings: Option<ShokoSettings>, run: bool) -> Result<(), ShokoError> {
        let next = match settings {
            Some(settings) => {
                info!(url = %settings.base_url, "connecting to Shoko");
                let client = Arc::new(ShokoClient::new(settings)?);
                let fetcher = Fetcher::new(client.clone(), self.library.store().clone(), self.status.clone(), &self.options);
                Some((client, fetcher))
            }
            None => None,
        };
        // The old connection's service stops here, before the status is reset for the new one.
        let old = self.active.write().expect("link lock").take();
        drop(old);
        self.status.update(|status| {
            let mut mirror = std::mem::take(&mut status.mirror);
            mirror.running = false;
            mirror.step = None;
            *status = ShokoStatus { configured: next.is_some(), mirror, ..Default::default() };
        });
        if let Some((client, fetcher)) = next {
            let (resyncs, requests) = mpsc::unbounded_channel();
            let service = run.then(|| {
                ShokoService::new(client.clone(), self.library.clone(), self.status.clone(), self.options.clone())
                    .with_resyncs(requests)
                    .spawn()
            });
            *self.active.write().expect("link lock") = Some(Active { client, fetcher, resyncs, service });
        } else {
            info!("Shoko is not configured");
        }
        Ok(())
    }

    /// Runs a full re-sync in the connected service and waits for it. Fails at once when Shoko is not configured or
    /// not reachable now, so the job can be tried again later.
    pub async fn full_resync(&self) -> Result<(), String> {
        let sender = {
            let active = self.active.read().expect("link lock");
            let active = active.as_ref().ok_or("Shoko is not configured")?;
            if active.service.is_none() {
                return Err("the Shoko service is not running".into());
            }
            active.resyncs.clone()
        };
        if !self.status.snapshot().reachable {
            return Err("Shoko is not reachable".into());
        }
        let (reply, answer) = oneshot::channel();
        sender.send(reply).map_err(|_| "the Shoko connection was replaced".to_string())?;
        answer.await.map_err(|_| "the Shoko connection dropped during the re-sync".to_string())?
    }

    /// Stops the service, for shutdown.
    pub fn stop(&self) {
        let old = self.active.write().expect("link lock").take();
        drop(old);
    }
}

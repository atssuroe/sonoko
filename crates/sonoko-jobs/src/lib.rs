//! All background work as rows in the persistent `job` table (bible, "Jobs, scheduling and events").
//!
//! Jobs survive restarts (a job cut off by one is queued again), are de-duplicated by their `dedupe_key` while
//! unfinished, and retry with exponential back-off (30 s doubling to 1 h, at most 8 attempts). Each external service
//! has its own lane with its own concurrency, so a slow Shoko never holds up the engine.
//!
//! Scheduled tasks are rows too: when one is due, the scheduler queues a job of the task's name. Running a task by
//! hand ("Run now") queues the same job, and either way the task's last run is recorded when the job ends.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::Value;
use sonoko_store::{JobRow, NewJobRow, Store, StoreError, format_time, now, parse_time};
use time::OffsetDateTime;
use tokio::sync::{Notify, broadcast, mpsc};
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

/// A worker lane: a kind of work with its own concurrency (bible, "Worker lanes").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Initial mirror pages, file refresh, re-sync, notify, fetch requests.
    Shoko,
    /// Prowlarr search, RSS pull.
    Indexer,
    /// Download clients: add, poll, remove.
    Client,
    /// Collect, transfer, verify timeouts.
    Handoff,
    /// Franchise recompute, episode-state refresh.
    Engine,
    /// Cleanup, backups, log rotation.
    Housekeeping,
    /// Checking, filling in and setting artwork, one job at a time. Filling in can take hours.
    Artwork,
    /// Outbound notifications: webhooks and Discord.
    Notify,
}

impl Lane {
    pub const ALL: [Lane; 8] =
        [Lane::Shoko, Lane::Indexer, Lane::Client, Lane::Handoff, Lane::Engine, Lane::Housekeeping, Lane::Artwork, Lane::Notify];

    pub fn name(self) -> &'static str {
        match self {
            Lane::Shoko => "shoko",
            Lane::Indexer => "indexer",
            Lane::Client => "client",
            Lane::Handoff => "handoff",
            Lane::Engine => "engine",
            Lane::Housekeeping => "housekeeping",
            Lane::Artwork => "artwork",
            Lane::Notify => "notify",
        }
    }

    /// How many of its jobs run at once.
    pub fn concurrency(self) -> usize {
        match self {
            Lane::Shoko | Lane::Client | Lane::Handoff | Lane::Notify => 2,
            Lane::Indexer => 3,
            Lane::Engine | Lane::Housekeeping | Lane::Artwork => 1,
        }
    }
}

/// What a running job is given.
#[derive(Debug, Clone)]
pub struct JobContext {
    pub id: i64,
    pub kind: String,
    pub payload: Value,
    /// 1 on the first try.
    pub attempt: i64,
    pub trigger: String,
}

/// Why a job did not complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    /// Worth trying again later (a service is down, a lock is held).
    Retry(String),
    /// Will not work however often it is tried (bad input, nothing to do it on).
    Fail(String),
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JobError::Retry(reason) | JobError::Fail(reason) => f.write_str(reason),
        }
    }
}

/// A job's outcome: a message for the UI, or why it did not complete.
pub type JobResult = Result<String, JobError>;

type HandlerFuture = Pin<Box<dyn Future<Output = JobResult> + Send>>;
type Handler = Arc<dyn Fn(JobContext) -> HandlerFuture + Send + Sync>;

struct Registration {
    lane: Lane,
    handler: Handler,
}

/// When a scheduled task first runs on a new database.
#[derive(Debug, Clone, Copy)]
pub enum FirstRun {
    /// One interval after the first start.
    AfterInterval,
    /// After this delay from the first start.
    After(Duration),
    /// At the next occurrence of this hour in Sonoko's time zone (`TZ`, else the system's). While the task's interval is
    /// a day, it keeps that hour, also across daylight-saving changes.
    DailyAt(u8),
}

/// A scheduled task: queues a job of its name every `interval`.
#[derive(Debug, Clone)]
pub struct TaskDef {
    pub name: String,
    /// The name the UI shows.
    pub title: String,
    pub interval: Duration,
    pub first_run: FirstRun,
    /// Whether a new database starts with it on.
    pub enabled: bool,
}

/// Timings, with the bible's defaults.
#[derive(Debug, Clone, Copy)]
pub struct JobOptions {
    pub backoff_start: Duration,
    pub backoff_max: Duration,
    pub max_attempts: i64,
    /// How long a lane sleeps when nothing is queued (a queued job wakes it at once).
    pub idle_poll: Duration,
    /// How often the scheduler looks for due tasks at most.
    pub scheduler_poll: Duration,
}

impl Default for JobOptions {
    fn default() -> Self {
        Self {
            backoff_start: Duration::from_secs(30),
            backoff_max: Duration::from_secs(60 * 60),
            max_attempts: 8,
            idle_poll: Duration::from_secs(60),
            scheduler_poll: Duration::from_secs(30),
        }
    }
}

/// A job to queue.
#[derive(Debug, Clone)]
pub struct NewJob {
    pub kind: String,
    pub payload: Value,
    pub dedupe_key: Option<String>,
    pub priority: i64,
    pub delay: Option<Duration>,
    /// manual | scheduled | event
    pub trigger: String,
}

impl NewJob {
    /// A job started by hand, with no payload.
    pub fn new(kind: impl Into<String>) -> Self {
        Self { kind: kind.into(), payload: Value::Null, dedupe_key: None, priority: 0, delay: None, trigger: "manual".into() }
    }

    pub fn payload(mut self, payload: Value) -> Self {
        self.payload = payload;
        self
    }

    pub fn dedupe(mut self, key: impl Into<String>) -> Self {
        self.dedupe_key = Some(key.into());
        self
    }

    pub fn trigger(mut self, trigger: &str) -> Self {
        self.trigger = trigger.into();
        self
    }

    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum JobsError {
    #[error(transparent)]
    Store(#[from] StoreError),
    /// No handler is registered for the kind.
    #[error("there is no job called {0}")]
    Unknown(String),
}

struct Inner {
    handlers: RwLock<HashMap<String, Registration>>,
    tasks: RwLock<Vec<TaskDef>>,
    wake: HashMap<Lane, Notify>,
    scheduler_wake: Notify,
    events: broadcast::Sender<JobRow>,
    options: JobOptions,
    zone: jiff::tz::TimeZone,
}

/// The queue and its workers. Cheap to clone.
#[derive(Clone)]
pub struct Jobs {
    store: Store,
    inner: Arc<Inner>,
}

impl Jobs {
    /// A queue in the system's time zone (`TZ`, else the zone the system is set to, else UTC).
    pub fn new(store: Store, options: JobOptions) -> Self {
        Self::with_time_zone(store, options, jiff::tz::TimeZone::system())
    }

    pub fn with_time_zone(store: Store, options: JobOptions, zone: jiff::tz::TimeZone) -> Self {
        let (events, _) = broadcast::channel(256);
        let inner = Inner {
            handlers: RwLock::default(),
            tasks: RwLock::default(),
            wake: Lane::ALL.into_iter().map(|lane| (lane, Notify::new())).collect(),
            scheduler_wake: Notify::new(),
            events,
            options,
            zone,
        };
        Self { store, inner: Arc::new(inner) }
    }

    /// Registers what runs a kind of job, and in which lane.
    pub fn register<F, Fut>(&self, kind: &str, lane: Lane, handler: F)
    where
        F: Fn(JobContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = JobResult> + Send + 'static,
    {
        let handler: Handler = Arc::new(move |context| Box::pin(handler(context)));
        self.inner.handlers.write().expect("jobs lock").insert(kind.to_string(), Registration { lane, handler });
    }

    /// Adds a scheduled task. Its job kind must be registered too. A task stored earlier keeps its stored interval.
    pub fn schedule(&self, task: TaskDef) {
        self.inner.tasks.write().expect("jobs lock").push(task);
    }

    /// The scheduled tasks this build knows, in the order added.
    pub fn task_defs(&self) -> Vec<TaskDef> {
        self.inner.tasks.read().expect("jobs lock").clone()
    }

    pub fn lane_of(&self, kind: &str) -> Option<Lane> {
        self.inner.handlers.read().expect("jobs lock").get(kind).map(|registration| registration.lane)
    }

    /// Job updates: queued, started, retried and finished.
    pub fn subscribe(&self) -> broadcast::Receiver<JobRow> {
        self.inner.events.subscribe()
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Queues a job. Answers it, and whether an unfinished one with the same dedupe key was answered instead.
    pub async fn enqueue(&self, job: NewJob) -> Result<(JobRow, bool), JobsError> {
        let lane = self.lane_of(&job.kind).ok_or_else(|| JobsError::Unknown(job.kind.clone()))?;
        let run_after = job.delay.map(|delay| format_time(OffsetDateTime::now_utc() + delay));
        let row = NewJobRow {
            kind: job.kind,
            lane: lane.name().into(),
            dedupe_key: job.dedupe_key,
            payload_json: (!job.payload.is_null()).then(|| job.payload.to_string()),
            priority: job.priority,
            run_after,
            trigger: job.trigger,
        };
        let (row, deduped) = self.store.enqueue_job(&row).await?;
        if !deduped {
            let _ = self.inner.events.send(row.clone());
            self.inner.wake[&lane].notify_one();
        }
        Ok((row, deduped))
    }

    /// Queues the job of a scheduled task now (the UI's "Run now").
    pub async fn run_task_now(&self, name: &str) -> Result<(JobRow, bool), JobsError> {
        self.enqueue(NewJob::new(name).dedupe(format!("task:{name}"))).await
    }

    /// Cancels a queued job; `None` when it is not waiting.
    pub async fn cancel(&self, id: i64) -> Result<Option<JobRow>, JobsError> {
        let row = self.store.cancel_job(id).await?;
        if let Some(row) = &row {
            let _ = self.inner.events.send(row.clone());
        }
        Ok(row)
    }

    /// Asks the scheduler to look at the tasks again (after one was edited).
    pub fn reschedule(&self) {
        self.inner.scheduler_wake.notify_one();
    }

    /// The time zone daily tasks follow, by name (`UTC` when unknown).
    pub fn time_zone_name(&self) -> String {
        self.inner.zone.iana_name().unwrap_or("UTC").to_string()
    }

    /// When a task runs next, counted from now: at its hour for a daily task still set to a day, else an interval
    /// from now.
    pub fn next_run(&self, name: &str, interval_minutes: i64) -> OffsetDateTime {
        let daily = self.task_defs().into_iter().find(|task| task.name == name).and_then(|task| match task.first_run {
            FirstRun::DailyAt(hour) => Some(hour),
            _ => None,
        });
        match daily {
            Some(hour) if interval_minutes == 24 * 60 => next_daily(&self.inner.zone, hour, OffsetDateTime::now_utc()),
            _ => OffsetDateTime::now_utc() + time::Duration::minutes(interval_minutes.max(1)),
        }
    }

    /// The delay before attempt `attempts + 1`.
    pub fn backoff(&self, attempts: i64) -> Duration {
        let options = &self.inner.options;
        let exponent = u32::try_from(attempts.saturating_sub(1).clamp(0, 20)).unwrap_or(20);
        options.backoff_start.saturating_mul(2u32.saturating_pow(exponent)).min(options.backoff_max)
    }

    /// Puts jobs cut off by a restart back in the queue, stores the scheduled tasks, and starts the lanes and the
    /// scheduler. Runs until the handle is aborted.
    pub async fn start(&self) -> Result<JoinHandle<()>, JobsError> {
        let requeued = self.store.requeue_running_jobs().await?;
        if requeued > 0 {
            info!(requeued, "queued again the jobs a restart cut off");
        }
        for task in self.task_defs() {
            let minutes = i64::try_from(task.interval.as_secs() / 60).unwrap_or(i64::MAX).max(1);
            self.store
                .ensure_task(&task.name, minutes, &format_time(first_run_at(task.first_run, task.interval, &self.inner.zone)))
                .await?;
            if !task.enabled
                && let Some(stored) = self.store.task(&task.name).await?
                && stored.last_started_at.is_none()
                && stored.enabled
            {
                self.store.edit_task(&task.name, stored.interval_minutes, false, &stored.next_run_at).await?;
            }
        }
        let mut workers = Vec::new();
        for lane in Lane::ALL {
            let jobs = self.clone();
            workers.push(tokio::spawn(async move { jobs.run_lane(lane).await }));
        }
        let jobs = self.clone();
        workers.push(tokio::spawn(async move { jobs.run_scheduler().await }));
        Ok(tokio::spawn(async move {
            // Aborting this task aborts the workers.
            let _guard = AbortAll(workers);
            std::future::pending::<()>().await;
        }))
    }

    async fn run_lane(&self, lane: Lane) {
        let (done_sender, mut done) = mpsc::unbounded_channel::<()>();
        let mut running = 0usize;
        loop {
            while running < lane.concurrency() {
                match self.store.claim_job(lane.name()).await {
                    Ok(Some(job)) => {
                        running += 1;
                        let jobs = self.clone();
                        let done_sender = done_sender.clone();
                        tokio::spawn(async move {
                            jobs.run_job(job).await;
                            let _ = done_sender.send(());
                        });
                    }
                    Ok(None) => break,
                    Err(error) => {
                        error!(lane = lane.name(), %error, "could not take a job");
                        break;
                    }
                }
            }
            let wait = match self.store.next_job_due(lane.name()).await {
                Ok(Some(due)) if running < lane.concurrency() => until(&due).min(self.inner.options.idle_poll),
                _ => self.inner.options.idle_poll,
            };
            tokio::select! {
                Some(()) = done.recv() => running -= 1,
                _ = self.inner.wake[&lane].notified() => {}
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }

    async fn run_job(&self, job: JobRow) {
        let _ = self.inner.events.send(job.clone());
        let handler = self.inner.handlers.read().expect("jobs lock").get(&job.kind).map(|registration| registration.handler.clone());
        let is_task = self.store.task(&job.kind).await.ok().flatten().is_some();
        let started = OffsetDateTime::now_utc();
        if is_task && let Err(error) = self.store.task_started(&job.kind, &format_time(started)).await {
            error!(%error, "could not record a task's start");
        }
        let outcome = match handler {
            None => Err(JobError::Fail(format!("there is no job called {}", job.kind))),
            Some(handler) => {
                let context = JobContext {
                    id: job.id,
                    kind: job.kind.clone(),
                    payload: job.payload_json.as_deref().and_then(|text| serde_json::from_str(text).ok()).unwrap_or(Value::Null),
                    attempt: job.attempts,
                    trigger: job.trigger.clone(),
                };
                // A panic in a handler fails the attempt, not the lane.
                match tokio::spawn(handler(context)).await {
                    Ok(outcome) => outcome,
                    Err(error) => Err(JobError::Retry(format!("the job stopped unexpectedly: {error}"))),
                }
            }
        };
        let updated = match &outcome {
            Ok(message) => self.store.finish_job(job.id, "completed", Some(message)).await,
            Err(JobError::Retry(reason)) if job.attempts < self.inner.options.max_attempts => {
                let delay = self.backoff(job.attempts);
                warn!(id = job.id, kind = %job.kind, attempt = job.attempts, %reason, retry_in = ?delay, "a job failed; it will be tried again");
                self.store.retry_job(job.id, reason, &format_time(OffsetDateTime::now_utc() + delay)).await
            }
            Err(error) => {
                warn!(id = job.id, kind = %job.kind, %error, "a job failed");
                self.store.finish_job(job.id, "failed", Some(&error.to_string())).await
            }
        };
        if is_task {
            let ended = OffsetDateTime::now_utc();
            let duration = i64::try_from((ended - started).whole_milliseconds()).unwrap_or(i64::MAX);
            if let Err(error) = self.store.task_ended(&job.kind, &format_time(ended), duration).await {
                error!(%error, "could not record a task's end");
            }
        }
        match updated {
            Ok(Some(row)) => {
                let _ = self.inner.events.send(row);
            }
            Ok(None) => {}
            Err(error) => error!(id = job.id, %error, "could not record how a job ended"),
        }
    }

    async fn run_scheduler(&self) {
        loop {
            let at = now();
            match self.store.due_tasks(&at).await {
                Ok(due) => {
                    for task in due {
                        let next = format_time(self.next_run(&task.name, task.interval_minutes));
                        if let Err(error) = self.store.set_task_next_run(&task.name, &next).await {
                            error!(task = %task.name, %error, "could not schedule a task's next run");
                            continue;
                        }
                        let job = NewJob::new(task.name.clone()).dedupe(format!("task:{}", task.name)).trigger("scheduled");
                        if let Err(error) = self.enqueue(job).await {
                            error!(task = %task.name, %error, "could not queue a scheduled task");
                        }
                    }
                }
                Err(error) => error!(%error, "could not read the scheduled tasks"),
            }
            let wait = match self.store.next_task_due().await {
                Ok(Some(due)) => until(&due).min(self.inner.options.scheduler_poll),
                _ => self.inner.options.scheduler_poll,
            };
            tokio::select! {
                _ = self.inner.scheduler_wake.notified() => {}
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }
}

struct AbortAll(Vec<JoinHandle<()>>);

impl Drop for AbortAll {
    fn drop(&mut self) {
        for worker in &self.0 {
            worker.abort();
        }
    }
}

/// How long until a stored time; zero when it has passed (or is empty, meaning "now").
fn until(at: &str) -> Duration {
    parse_time(at).map_or(Duration::ZERO, |at| Duration::try_from(at - OffsetDateTime::now_utc()).unwrap_or(Duration::ZERO))
}

/// When a new task first runs.
pub fn first_run_at(first: FirstRun, interval: Duration, zone: &jiff::tz::TimeZone) -> OffsetDateTime {
    let now = OffsetDateTime::now_utc();
    match first {
        FirstRun::AfterInterval => now + interval,
        FirstRun::After(delay) => now + delay,
        FirstRun::DailyAt(hour) => next_daily(zone, hour, now),
    }
}

/// The next time after `after` that the clock in `zone` shows `hour`:00. On a day the hour does not exist (a
/// daylight-saving gap) it is the first moment after the gap.
pub fn next_daily(zone: &jiff::tz::TimeZone, hour: u8, after: OffsetDateTime) -> OffsetDateTime {
    let hour = i8::try_from(hour.min(23)).unwrap_or(0);
    let Ok(now) = jiff::Timestamp::from_second(after.unix_timestamp()) else { return after + time::Duration::DAY };
    let local = now.to_zoned(zone.clone());
    let mut date = local.date();
    for _ in 0..3 {
        if let Ok(candidate) = date.at(hour, 0, 0, 0).to_zoned(zone.clone())
            && candidate.timestamp() > now
        {
            return OffsetDateTime::from_unix_timestamp(candidate.timestamp().as_second()).unwrap_or(after + time::Duration::DAY);
        }
        date = date.tomorrow().unwrap_or(date);
    }
    after + time::Duration::DAY
}

#[cfg(test)]
mod tests;

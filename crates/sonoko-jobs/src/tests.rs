use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use sonoko_store::Store;

use super::*;

fn fast() -> JobOptions {
    JobOptions {
        backoff_start: Duration::from_millis(20),
        backoff_max: Duration::from_millis(80),
        max_attempts: 3,
        idle_poll: Duration::from_millis(50),
        scheduler_poll: Duration::from_millis(50),
    }
}

/// Waits for a job to end, and answers it.
async fn finished(jobs: &Jobs, id: i64) -> JobRow {
    for _ in 0..200 {
        let job = jobs.store().job(id).await.unwrap().unwrap();
        if job.is_finished() {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("job {id} did not finish");
}

#[tokio::test]
async fn jobs_run_with_their_payload_and_report_how_they_ended() {
    let jobs = Jobs::new(Store::open_in_memory().await.unwrap(), fast());
    jobs.register("Echo", Lane::Engine, |context: JobContext| async move {
        match context.payload["say"].as_str() {
            Some(text) => Ok(format!("said {text}")),
            None => Err(JobError::Fail("nothing to say".into())),
        }
    });
    let _runner = jobs.start().await.unwrap();
    let mut events = jobs.subscribe();

    let (job, _) = jobs.enqueue(NewJob::new("Echo").payload(json!({ "say": "hi" }))).await.unwrap();
    let done = finished(&jobs, job.id).await;
    assert_eq!((done.status.as_str(), done.message.as_deref(), done.attempts), ("completed", Some("said hi"), 1));
    let (bad, _) = jobs.enqueue(NewJob::new("Echo")).await.unwrap();
    let failed = finished(&jobs, bad.id).await;
    assert_eq!((failed.status.as_str(), failed.message.as_deref(), failed.attempts), ("failed", Some("nothing to say"), 1));

    // Queued, running and the end are each sent.
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push((event.id, event.status));
    }
    assert!(seen.contains(&(job.id, "queued".into())) && seen.contains(&(job.id, "completed".into())), "{seen:?}");
    assert!(matches!(jobs.enqueue(NewJob::new("Nobody")).await, Err(JobsError::Unknown(_))));
}

#[tokio::test]
async fn transient_failures_retry_with_back_off_until_the_limit() {
    let jobs = Jobs::new(Store::open_in_memory().await.unwrap(), fast());
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = tries.clone();
    jobs.register("Flaky", Lane::Shoko, move |context: JobContext| {
        let counted = counted.clone();
        async move {
            counted.fetch_add(1, Ordering::SeqCst);
            if context.payload["succeed_on"].as_i64() == Some(context.attempt) {
                Ok("worked".into())
            } else {
                Err(JobError::Retry("Shoko is down".into()))
            }
        }
    });
    let _runner = jobs.start().await.unwrap();

    let (job, _) = jobs.enqueue(NewJob::new("Flaky").payload(json!({ "succeed_on": 2 }))).await.unwrap();
    let done = finished(&jobs, job.id).await;
    assert_eq!((done.status.as_str(), done.attempts, done.last_error.as_deref()), ("completed", 2, Some("Shoko is down")));

    let (job, _) = jobs.enqueue(NewJob::new("Flaky")).await.unwrap();
    let gave_up = finished(&jobs, job.id).await;
    assert_eq!((gave_up.status.as_str(), gave_up.attempts), ("failed", 3));
    assert_eq!(tries.load(Ordering::SeqCst), 5);

    let defaults = Jobs::new(jobs.store().clone(), JobOptions::default());
    let delays: Vec<u64> = (1..=9).map(|attempt| defaults.backoff(attempt).as_secs()).collect();
    assert_eq!(delays, [30, 60, 120, 240, 480, 960, 1920, 3600, 3600]);
}

#[tokio::test]
async fn a_lane_runs_no_more_than_its_concurrency_and_dedupes_waiting_work() {
    let jobs = Jobs::new(Store::open_in_memory().await.unwrap(), fast());
    let running = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (now, peak) = (running.clone(), most.clone());
    jobs.register("Slow", Lane::Engine, move |_| {
        let (now, peak) = (now.clone(), peak.clone());
        async move {
            let current = now.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(current, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30)).await;
            now.fetch_sub(1, Ordering::SeqCst);
            Ok(String::new())
        }
    });
    // Before the runner starts, so they all wait together.
    let mut ids = Vec::new();
    for n in 0..4 {
        ids.push(jobs.enqueue(NewJob::new("Slow").payload(json!(n))).await.unwrap().0.id);
    }
    let (first, _) = jobs.enqueue(NewJob::new("Slow").dedupe("one")).await.unwrap();
    let (same, deduped) = jobs.enqueue(NewJob::new("Slow").dedupe("one")).await.unwrap();
    assert!(deduped && same.id == first.id);
    let _runner = jobs.start().await.unwrap();
    for id in ids {
        finished(&jobs, id).await;
    }
    finished(&jobs, first.id).await;
    assert_eq!(most.load(Ordering::SeqCst), Lane::Engine.concurrency());
}

/// Filling in artwork can take hours: the health check and the other tasks don't wait for it.
#[tokio::test]
async fn a_long_artwork_job_holds_up_no_housekeeping() {
    let jobs = Jobs::new(Store::open_in_memory().await.unwrap(), fast());
    jobs.register("Fill", Lane::Artwork, |_| std::future::pending());
    jobs.register("Check", Lane::Housekeeping, |_| async { Ok("checked".into()) });
    let (fill, _) = jobs.enqueue(NewJob::new("Fill")).await.unwrap();
    let _runner = jobs.start().await.unwrap();
    let (check, _) = jobs.enqueue(NewJob::new("Check")).await.unwrap();
    assert_eq!(finished(&jobs, check.id).await.message.as_deref(), Some("checked"));
    assert!(!jobs.store().job(fill.id).await.unwrap().unwrap().is_finished());
}

#[tokio::test]
async fn a_restart_requeues_cut_off_jobs_and_due_tasks_run_and_are_recorded() {
    let store = Store::open_in_memory().await.unwrap();
    let jobs = Jobs::new(store.clone(), fast());
    jobs.register("Tidy", Lane::Housekeeping, |context: JobContext| async move { Ok(format!("tidied ({})", context.trigger)) });
    jobs.schedule(TaskDef {
        name: "Tidy".into(),
        title: "Tidy up".into(),
        interval: Duration::from_secs(3600),
        first_run: FirstRun::After(Duration::ZERO),
        enabled: true,
    });
    // A job that was running when the last process stopped.
    let (cut_off, _) = jobs.enqueue(NewJob::new("Tidy").payload(json!("old"))).await.unwrap();
    store.claim_job("housekeeping").await.unwrap();

    let _runner = jobs.start().await.unwrap();
    assert_eq!(finished(&jobs, cut_off.id).await.status, "completed");

    let mut task = None;
    for _ in 0..100 {
        task = store.task("Tidy").await.unwrap();
        if task.as_ref().is_some_and(|task| task.last_ended_at.is_some() && task.last_duration_ms.is_some()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let task = task.unwrap();
    assert!(task.last_ended_at.is_some(), "{task:?}");
    assert_eq!(task.interval_minutes, 60);
    // The next run is about an interval away.
    let next = parse_time(&task.next_run_at).unwrap() - OffsetDateTime::now_utc();
    assert!(next > time::Duration::minutes(59), "{next}");
    let scheduled = store.recent_jobs(10).await.unwrap().into_iter().filter(|job| job.trigger == "scheduled").count();
    assert_eq!(scheduled, 1);

    // Run now queues the task's job by hand.
    let (manual, _) = jobs.run_task_now("Tidy").await.unwrap();
    assert_eq!(finished(&jobs, manual.id).await.message.as_deref(), Some("tidied (manual)"));
}

#[test]
fn a_daily_task_runs_at_its_local_hour_across_daylight_saving() {
    let zone = jiff::tz::TimeZone::get("America/New_York").unwrap();
    let at = |text: &str| OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339).unwrap();
    // 04:00 in New York is 09:00 UTC in winter...
    assert_eq!(next_daily(&zone, 4, at("2026-01-10T12:00:00Z")), at("2026-01-11T09:00:00Z"));
    // ...and 08:00 UTC in summer.
    assert_eq!(next_daily(&zone, 4, at("2026-07-10T07:00:00Z")), at("2026-07-10T08:00:00Z"));
    // The night clocks spring forward (8 March 2026), 02:00 does not exist: the task runs at 03:00 EDT.
    assert_eq!(next_daily(&zone, 2, at("2026-03-08T05:00:00Z")), at("2026-03-08T07:00:00Z"));
    // UTC still works, and the first run of a new task is the next occurrence.
    let utc = jiff::tz::TimeZone::UTC;
    assert_eq!(next_daily(&utc, 4, at("2026-12-17T05:00:00Z")), at("2026-12-18T04:00:00Z"));
    let first = first_run_at(FirstRun::DailyAt(4), Duration::from_secs(86400), &utc);
    assert_eq!((first.hour(), first.minute()), (4, 0));
}

#[tokio::test]
async fn a_daily_task_keeps_its_hour_only_while_its_interval_is_a_day() {
    let zone = jiff::tz::TimeZone::get("Asia/Tokyo").unwrap();
    let jobs = Jobs::with_time_zone(Store::open_in_memory().await.unwrap(), fast(), zone);
    jobs.schedule(TaskDef {
        name: "Resync".into(),
        title: "Re-sync".into(),
        interval: Duration::from_secs(86400),
        first_run: FirstRun::DailyAt(4),
        enabled: true,
    });
    assert_eq!(jobs.time_zone_name(), "Asia/Tokyo");
    // 04:00 in Tokyo is 19:00 UTC.
    assert_eq!(jobs.next_run("Resync", 1440).hour(), 19);
    let hourly = jobs.next_run("Resync", 60) - OffsetDateTime::now_utc();
    assert!(hourly > time::Duration::minutes(59) && hourly <= time::Duration::minutes(60));
}

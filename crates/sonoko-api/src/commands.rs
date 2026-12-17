//! `/command`: the UI's buttons that start work, as in Sonarr. Commands run in the background; the hub reports
//! when each one ends.
//!
//! Supported so far: `RefreshSeries` ("Refresh from Shoko": re-read the franchise's anime from Shoko and recompute
//! it; with no `seriesId`, recompute everything). Others answer as failed, naming the milestone that brings them.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::{ApiError, AppState};

const KEEP: usize = 100;

/// Commands run since start, newest last.
#[derive(Clone, Default)]
pub struct Commands {
    inner: Arc<Mutex<(i64, VecDeque<Value>)>>,
}

impl Commands {
    fn add(&self, mut command: Value) -> Value {
        let mut inner = self.inner.lock().expect("command lock");
        inner.0 += 1;
        command["id"] = json!(inner.0);
        inner.1.push_back(command.clone());
        while inner.1.len() > KEEP {
            inner.1.pop_front();
        }
        command
    }

    fn update(&self, id: i64, change: impl FnOnce(&mut Value)) -> Option<Value> {
        let mut inner = self.inner.lock().expect("command lock");
        let command = inner.1.iter_mut().find(|command| command["id"] == id)?;
        change(command);
        Some(command.clone())
    }

    fn list(&self) -> Vec<Value> {
        self.inner.lock().expect("command lock").1.iter().cloned().collect()
    }
}

fn new_command(name: &str, body: Value, status: &str) -> Value {
    let now = sonoko_store::now();
    json!({
        "name": name,
        "commandName": name,
        "body": body,
        "priority": "normal",
        "status": status,
        "result": "unknown",
        "queued": now,
        "started": now,
        "trigger": "manual",
        "stateChangeTime": now,
        "sendUpdatesToClient": true,
        "updateScheduledTask": false,
        "message": null,
    })
}

pub async fn list(State(state): State<AppState>) -> Json<Vec<Value>> {
    Json(state.commands.list())
}

pub async fn get_one(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    state.commands.list().into_iter().find(|command| command["id"] == id).map(Json).ok_or_else(ApiError::not_found)
}

pub async fn start(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let name = body["name"].as_str().ok_or_else(|| ApiError::bad_request("a command needs a name"))?.to_string();
    if name != "RefreshSeries" {
        let mut command = new_command(&name, body, "failed");
        command["result"] = json!("unsuccessful");
        command["message"] = json!(format!("{name} is not available in Sonoko yet"));
        command["ended"] = json!(sonoko_store::now());
        let command = state.commands.add(command);
        return Ok((StatusCode::CREATED, Json(command)).into_response());
    }
    // One franchise (`seriesId`, the franchise page) or several (`seriesIds`, the library's Update buttons).
    let mut series_ids: Vec<i64> = body["seriesIds"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    series_ids.extend(body["seriesId"].as_i64());
    let command = state.commands.add(new_command(&name, body, "started"));
    let id = command["id"].as_i64().expect("an ID was given");
    let worker = state.clone();
    tokio::spawn(async move {
        let result = refresh(&worker, &series_ids).await;
        let finished = worker.commands.update(id, |command| {
            let now = sonoko_store::now();
            command["ended"] = json!(now);
            command["stateChangeTime"] = json!(now);
            match &result {
                Ok(message) => {
                    command["status"] = json!("completed");
                    command["result"] = json!("successful");
                    command["message"] = json!(message);
                }
                Err(error) => {
                    command["status"] = json!("failed");
                    command["result"] = json!("unsuccessful");
                    command["message"] = json!(error);
                }
            }
        });
        if let Some(finished) = finished {
            worker.hub.send("command", "updated", finished);
        }
    });
    state.hub.send("command", "updated", command.clone());
    Ok((StatusCode::CREATED, Json(command)).into_response())
}

/// Re-reads franchises' anime from Shoko (when Shoko is configured) and recomputes them. With no franchise named,
/// recomputes every franchise from the mirror as it is.
async fn refresh(state: &AppState, series_ids: &[i64]) -> Result<String, String> {
    if series_ids.is_empty() {
        let summary = state.library.recompute_all().await.map_err(|error| error.to_string())?;
        if let Some(fetcher) = state.shoko.fetcher() {
            fetcher.fetch(summary.missing).await;
        }
        return Ok("Recomputed every franchise".into());
    }
    let mut aids = Vec::new();
    for id in series_ids {
        aids.extend(state.store.entries(*id).await.map_err(|error| error.to_string())?.iter().map(|entry| entry.aid));
    }
    if aids.is_empty() {
        return Err(format!("There is no franchise {}", series_ids.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")));
    }
    if let Some(shoko) = state.shoko.client() {
        for aid in &aids {
            sonoko_mirror::refresh_anime(&shoko, &state.store, *aid).await.map_err(|error| format!("Shoko: {error}"))?;
        }
    }
    let summary = state.library.anime_changed(&aids).await.map_err(|error| error.to_string())?;
    if let Some(fetcher) = state.shoko.fetcher() {
        fetcher.fetch(summary.missing).await;
    }
    Ok(if state.shoko.is_configured() { "Refreshed from Shoko".into() } else { "Recomputed (Shoko is not configured)".into() })
}

//! Series > Franchise Audit: which anime sit in another franchise than AniDB's relations would give them, and putting
//! them back or keeping them.
//!
//! `GET /api/v3/franchise/audit` compares and changes nothing. `POST .../restore` moves the anime given to where AniDB
//! has them; `PUT .../keep` marks them as wanted where they are, so the page doesn't list them as out of place.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{ApiError, AppState, groups};

pub async fn report(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut report = serde_json::to_value(state.library.audit().await?).map_err(|error| ApiError::internal(error.to_string()))?;
    // Where Shoko's groups lead, the next sync would undo what is moved here.
    report["groupSync"] = json!(groups::direction(&state).await?);
    Ok(Json(report))
}

#[derive(Debug, Deserialize)]
pub struct Restore {
    pub aids: Vec<i64>,
}

pub async fn restore(State(state): State<AppState>, Json(body): Json<Restore>) -> Result<Json<Value>, ApiError> {
    if groups::direction(&state).await? == "groups" {
        return Err(ApiError::bad_request("Shoko's groups lead (Settings > Shoko > Shoko Groups): move the series in Shoko instead"));
    }
    let mut moved = 0;
    for aid in body.aids {
        moved += usize::from(state.library.audit_restore(aid).await?);
    }
    Ok(Json(json!({ "moved": moved })))
}

#[derive(Debug, Deserialize)]
pub struct Keep {
    pub aids: Vec<i64>,
    pub keep: bool,
}

pub async fn keep(State(state): State<AppState>, Json(body): Json<Keep>) -> Result<Json<Value>, ApiError> {
    state.library.audit_keep(&body.aids, body.keep).await?;
    Ok(Json(json!({})))
}

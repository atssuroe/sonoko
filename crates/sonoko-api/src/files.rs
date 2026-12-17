//! Choosing files inside a multi-file torrent (bible, qBittorrent "Files": `torrents/files` to choose video files).
//! Once a torrent's file list is known, Sonoko downloads only the video files of the grab's episodes: no samples, no
//! opening and ending credits, no extras of other episodes. The choice can be changed by hand in the queue.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_clients::TorrentFile;
use sonoko_store::GrabRow;

use crate::{ApiError, AppState};

const VIDEO_EXTENSIONS: [&str; 5] = ["mkv", "mp4", "avi", "m2ts", "webm"];
const SAMPLE_BYTES: i64 = 40 * 1024 * 1024;

/// Which files to download: the indices wanted and the rest. `None` when nothing would be left (then the torrent is
/// left as it is).
pub fn choose(files: &[TorrentFile], numbers: &HashSet<i32>) -> Option<(Vec<i64>, Vec<i64>)> {
    let mut wanted = Vec::new();
    let mut unwanted = Vec::new();
    for file in files {
        let name = file.name.rsplit(['/', '\\']).next().unwrap_or(&file.name);
        let lower = name.to_lowercase();
        let video = lower.rsplit_once('.').is_some_and(|(_, extension)| VIDEO_EXTENSIONS.contains(&extension));
        let sample = lower.contains("sample") || file.size < SAMPLE_BYTES;
        let parsed = sonoko_parser::parse_release(name);
        let credits = parsed.as_ref().and_then(|parsed| parsed.special).is_some_and(|kind| kind.is_credits());
        let other_episode = parsed.as_ref().is_some_and(|parsed| {
            !parsed.episodes.is_empty() && !numbers.is_empty() && !parsed.episodes.iter().any(|number| numbers.contains(number))
        });
        if video && !sample && !credits && !other_episode {
            wanted.push(file.index);
        } else {
            unwanted.push(file.index);
        }
    }
    (!wanted.is_empty()).then_some((wanted, unwanted))
}

/// The numbers a grab's episodes go by: AniDB's number in the entry and the absolute number.
async fn episode_numbers(state: &AppState, grab: &GrabRow) -> Result<HashSet<i32>, ApiError> {
    let episodes = state.store.catalog_episodes().await?;
    let mut numbers = HashSet::new();
    for episode in episodes.iter().filter(|episode| grab.eids.contains(&episode.eid)) {
        numbers.extend(i32::try_from(episode.ep_number).ok());
        numbers.extend(episode.absolute_number.and_then(|number| i32::try_from(number).ok()));
    }
    Ok(numbers)
}

/// Chooses a torrent's files once its list is known (called from the poll). Answers whether a choice was made.
pub async fn choose_for(state: &AppState, grab: &GrabRow) -> Result<bool, ApiError> {
    let (Some(id), Some(row)) = (grab.client_item_id.as_deref(), state.store.download_client(grab.client_id).await?) else {
        return Ok(false);
    };
    let client = crate::grab::client_for(state, &row).await?;
    let files = client.files(id).await.map_err(|error| ApiError::bad_request(error.to_string()))?;
    if files.is_empty() {
        // The metadata has not arrived yet (a magnet link): next poll.
        return Ok(false);
    }
    if files.len() > 1
        && let Some((wanted, unwanted)) = choose(&files, &episode_numbers(state, grab).await?)
        && !unwanted.is_empty()
    {
        client.choose_files(id, &wanted, &unwanted).await.map_err(|error| ApiError::bad_request(error.to_string()))?;
        crate::grab::history(
            state,
            "filesChosen",
            grab.franchise_id,
            &grab.eids,
            json!({ "grabId": grab.id, "releaseTitle": grab.release_title, "wanted": wanted.len(), "skipped": unwanted.len() }),
        )
        .await;
    }
    state.store.set_grab_files_chosen(grab.id).await?;
    Ok(true)
}

/// The files a hand-off should take from a torrent (names inside the torrent), or `None` to take every video file.
pub async fn wanted_names(state: &AppState, grab: &GrabRow) -> Option<Vec<String>> {
    if grab.protocol != "torrent" {
        return None;
    }
    let row = state.store.download_client(grab.client_id).await.ok()??;
    let client = crate::grab::client_for(state, &row).await.ok()?;
    let files = client.files(grab.client_item_id.as_deref()?).await.ok()?;
    if files.len() <= 1 || files.iter().all(|file| file.wanted) {
        return None;
    }
    Some(files.into_iter().filter(|file| file.wanted).map(|file| file.name).collect())
}

async fn torrent_grab(state: &AppState, id: i64) -> Result<(GrabRow, sonoko_clients::DownloadClient, String), ApiError> {
    let grab = state.store.grab(id).await?.ok_or_else(ApiError::not_found)?;
    if grab.protocol != "torrent" {
        return Err(ApiError::bad_request("Only torrents have files to choose"));
    }
    let item = grab.client_item_id.clone().ok_or_else(|| ApiError::bad_request("The client has not answered for it yet"))?;
    let row = state.store.download_client(grab.client_id).await?.ok_or_else(|| ApiError::bad_request("Its download client is gone"))?;
    let client = crate::grab::client_for(state, &row).await?;
    Ok((grab, client, item))
}

/// `GET /queue/{id}/files`: a torrent's files and which are downloaded.
pub async fn list(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let (_, client, item) = torrent_grab(&state, id).await?;
    let files = client.files(&item).await.map_err(|error| ApiError::bad_request(error.to_string()))?;
    Ok(Json(json!(files)))
}

#[derive(Debug, Deserialize)]
pub struct ChooseBody {
    /// File indices to download; the rest are skipped.
    wanted: Vec<i64>,
}

/// `PUT /queue/{id}/files`: downloads these files of a torrent and skips the rest.
pub async fn set(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<ChooseBody>) -> Result<Json<Value>, ApiError> {
    let (grab, client, item) = torrent_grab(&state, id).await?;
    if body.wanted.is_empty() {
        return Err(ApiError::bad_request("Choose at least one file, or remove the download"));
    }
    let files = client.files(&item).await.map_err(|error| ApiError::bad_request(error.to_string()))?;
    let wanted: HashSet<i64> = body.wanted.iter().copied().collect();
    let unwanted: Vec<i64> = files.iter().map(|file| file.index).filter(|index| !wanted.contains(index)).collect();
    client.choose_files(&item, &body.wanted, &unwanted).await.map_err(|error| ApiError::bad_request(error.to_string()))?;
    state.store.set_grab_files_chosen(id).await?;
    crate::grab::history(
        &state,
        "filesChosen",
        grab.franchise_id,
        &grab.eids,
        json!({ "grabId": id, "releaseTitle": grab.release_title, "wanted": wanted.len(), "skipped": unwanted.len(), "byHand": true }),
    )
    .await;
    let files = client.files(&item).await.map_err(|error| ApiError::bad_request(error.to_string()))?;
    Ok(Json(json!(files)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(index: i64, name: &str, megabytes: i64) -> TorrentFile {
        TorrentFile { index, name: name.into(), size: megabytes * 1024 * 1024, progress: 0.0, wanted: true }
    }

    #[test]
    fn keeps_the_grabs_episodes_only() {
        let files = vec![
            file(0, "Show/[Grp] Show - 01 [1080p].mkv", 700),
            file(1, "Show/[Grp] Show - 02 [1080p].mkv", 700),
            file(2, "Show/[Grp] Show - 03 [1080p].mkv", 700),
            file(3, "Show/Extras/[Grp] Show - NCOP [1080p].mkv", 100),
            file(4, "Show/sample.mkv", 30),
            file(5, "Show/[Grp] Show - 02 [1080p].ass", 1),
            file(6, "Show/Fonts/font.ttf", 1),
        ];
        let numbers: HashSet<i32> = [2].into_iter().collect();
        assert_eq!(choose(&files, &numbers), Some((vec![1], vec![0, 2, 3, 4, 5, 6])));
        // A batch grab takes every episode, still without samples, credits and extras.
        let all: HashSet<i32> = (1..=3).collect();
        assert_eq!(choose(&files, &all).unwrap().0, vec![0, 1, 2]);
        // Nothing left: leave the torrent as it is.
        assert_eq!(choose(&files[4..], &numbers), None);
    }
}

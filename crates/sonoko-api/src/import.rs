//! The one-time settings import from Sonarr (bible, "Importing settings from Sonarr"): `POST /config/sonarr/import`
//! with Sonarr's URL and API key (used once, not stored). Copies tags, quality definitions, custom formats, quality
//! profiles, release profiles, delay profiles and download clients. Series are not imported: franchises come from
//! Shoko. Running it again updates what it made (matched by name) instead of duplicating it.

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_decision::{CustomFormat, DEFAULT_DELAY_ORDER, DelayProfile, LADDER, QualityProfile, ReleaseProfile};
use sonoko_sonarr::{SonarrClient, SonarrError};
use sonoko_store::JsonTable;

use crate::profiles::{DefinitionBody, format_names, save_definition};
use crate::settings::MASK;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportBody {
    url: String,
    api_key: String,
}

#[derive(Default)]
struct Counts {
    added: usize,
    updated: usize,
    skipped: usize,
}

impl Counts {
    fn json(&self) -> Value {
        json!({ "added": self.added, "updated": self.updated, "skipped": self.skipped })
    }
}

fn remap(ids: &Value, map: &HashMap<i64, i64>) -> Vec<i64> {
    ids.as_array().into_iter().flatten().filter_map(Value::as_i64).filter_map(|id| map.get(&id).copied()).collect()
}

pub async fn import_sonarr(State(state): State<AppState>, Json(body): Json<ImportBody>) -> Result<Json<Value>, ApiError> {
    let url: url::Url = body.url.trim().parse().map_err(|_| ApiError::validation(vec![format!("{} is not a URL", body.url)]))?;
    let client = SonarrClient::new(url, body.api_key.trim()).map_err(|error| ApiError::bad_request(error.to_string()))?;
    let sonarr = client.settings().await.map_err(|error| match error {
        SonarrError::Unauthorized { .. } => ApiError::validation(vec![error.to_string()]),
        other => ApiError::validation(vec![other.to_string()]),
    })?;
    apply(&state, sonarr).await
}

/// `POST /config/sonarr/import/backup`: the same import from a Sonarr backup (form field `backup`: the `.zip` Sonarr
/// makes, or its `sonarr.db`). A backup holds the clients' secrets, so they come along.
pub async fn import_sonarr_backup(State(state): State<AppState>, mut form: axum::extract::Multipart) -> Result<Json<Value>, ApiError> {
    while let Some(field) = form.next_field().await.map_err(|error| ApiError::bad_request(error.to_string()))? {
        if field.name() != Some("backup") {
            continue;
        }
        let bytes = field.bytes().await.map_err(|error| ApiError::bad_request(error.to_string()))?;
        let dir = std::env::temp_dir().join(format!(
            "sonoko-sonarr-import-{}-{}",
            std::process::id(),
            sonoko_store::now().replace([':', '.'], "-")
        ));
        tokio::fs::create_dir_all(&dir).await.map_err(|error| ApiError::internal(error.to_string()))?;
        let upload = dir.join("upload");
        tokio::fs::write(&upload, &bytes).await.map_err(|error| ApiError::internal(error.to_string()))?;
        let read = async {
            let database = sonoko_sonarr::database_file(&upload, &dir.join("sonarr.db"))
                .map_err(|error| ApiError::validation(vec![error.to_string()]))?;
            sonoko_sonarr::read_backup(&database).await.map_err(|error| ApiError::validation(vec![error.to_string()]))
        };
        let outcome = read.await;
        let _ = tokio::fs::remove_dir_all(&dir).await;
        return apply(&state, outcome?).await;
    }
    Err(ApiError::bad_request("send the backup in the form field \"backup\""))
}

async fn apply(state: &AppState, sonarr: sonoko_sonarr::SonarrSettings) -> Result<Json<Value>, ApiError> {
    let state = state.clone();
    let mut warnings: Vec<String> = Vec::new();

    // Tags, by label.
    let mut tags = HashMap::new();
    for tag in &sonarr.tags {
        if let (Some(id), Some(label)) = (tag["id"].as_i64(), tag["label"].as_str()) {
            let label = label.trim().to_lowercase();
            if !label.is_empty() {
                tags.insert(id, state.store.add_tag(&label).await?.id);
            }
        }
    }

    // Quality definitions: titles and sizes, by quality ID.
    let mut definitions = 0;
    for definition in &sonarr.quality_definitions {
        let Some(quality) = definition["quality"]["id"].as_i64() else { continue };
        let Some(position) = LADDER.iter().position(|step| step.quality.id == quality) else { continue };
        let body = DefinitionBody {
            id: position as i64 + 1,
            title: definition["title"].as_str().map(str::to_string),
            min_size: definition["minSize"].as_f64(),
            max_size: definition["maxSize"].as_f64(),
            preferred_size: definition["preferredSize"].as_f64(),
        };
        match save_definition(&state, &body).await {
            Ok(()) => definitions += 1,
            Err(_) => {
                warnings.push(format!("The sizes of {} do not fit Sonoko's limits; kept the defaults", LADDER[position].quality.name))
            }
        }
    }

    // Custom formats, by name.
    let mut formats = Counts::default();
    let mut format_ids = HashMap::new();
    for value in &sonarr.custom_formats {
        let mut format = match CustomFormat::from_sonarr(value) {
            Ok(format) => format,
            Err(problem) => {
                formats.skipped += 1;
                warnings.push(format!("Custom format {}: {problem}", value["name"]));
                continue;
            }
        };
        if let Err(problems) = format.validate() {
            formats.skipped += 1;
            warnings.push(format!("Custom format {}: {}", format.name, problems.join("; ")));
            continue;
        }
        let existing = state.store.json_row_named(JsonTable::CustomFormat, &format.name).await?;
        let id = match existing {
            Some(id) => {
                format.id = id;
                state
                    .store
                    .update_json_row(JsonTable::CustomFormat, id, Some(&format.name), &serde_json::to_string(&format).expect("serializes"))
                    .await?;
                formats.updated += 1;
                id
            }
            None => {
                formats.added += 1;
                state
                    .store
                    .insert_json_row(JsonTable::CustomFormat, None, Some(&format.name), |id| {
                        serde_json::to_string(&CustomFormat { id, ..format.clone() }).expect("serializes")
                    })
                    .await?
            }
        };
        if let Some(sonarr_id) = value["id"].as_i64() {
            format_ids.insert(sonarr_id, id);
        }
    }

    // Quality profiles, by name, with their custom-format scores moved to the formats' new IDs.
    let mut profiles = Counts::default();
    let names = format_names(&state.store).await?;
    for value in &sonarr.quality_profiles {
        let mut profile: QualityProfile = match serde_json::from_value(value.clone()) {
            Ok(profile) => profile,
            Err(error) => {
                profiles.skipped += 1;
                warnings.push(format!("Quality profile {}: {error}", value["name"]));
                continue;
            }
        };
        for item in &mut profile.format_items {
            item.format = format_ids.get(&item.format).copied().unwrap_or(-1);
        }
        profile.format_items.retain(|item| item.format > 0);
        profile.name = profile.name.trim().to_string();
        profile.normalize(&names);
        if let Err(problems) = profile.validate() {
            profiles.skipped += 1;
            warnings.push(format!("Quality profile {}: {}", profile.name, problems.join("; ")));
            continue;
        }
        match state.store.json_row_named(JsonTable::QualityProfile, &profile.name).await? {
            Some(id) => {
                profile.id = id;
                state
                    .store
                    .update_json_row(
                        JsonTable::QualityProfile,
                        id,
                        Some(&profile.name),
                        &serde_json::to_string(&profile).expect("serializes"),
                    )
                    .await?;
                profiles.updated += 1;
            }
            None => {
                state
                    .store
                    .insert_json_row(JsonTable::QualityProfile, None, Some(&profile.name), |id| {
                        serde_json::to_string(&QualityProfile { id, ..profile.clone() }).expect("serializes")
                    })
                    .await?;
                profiles.added += 1;
            }
        }
    }

    // Release profiles: tags moved; a restriction to one of Sonarr's indexers cannot carry over.
    let mut releases = Counts::default();
    let existing_releases: Vec<ReleaseProfile> =
        state.store.json_rows(JsonTable::ReleaseProfile).await?.iter().filter_map(|(_, body)| serde_json::from_str(body).ok()).collect();
    for value in &sonarr.release_profiles {
        let mut profile: ReleaseProfile = match serde_json::from_value(value.clone()) {
            Ok(profile) => profile,
            Err(error) => {
                releases.skipped += 1;
                warnings.push(format!("Release profile {}: {error}", value["name"]));
                continue;
            }
        };
        if profile.indexer_id != 0 {
            warnings.push(format!("Release profile {}: its indexer restriction was dropped (indexers come from Prowlarr)", profile.name));
            profile.indexer_id = 0;
        }
        profile.tags = remap(&value["tags"], &tags).into_iter().collect();
        profile.excluded_tags = remap(&value["excludedTags"], &tags).into_iter().collect();
        let same = existing_releases
            .iter()
            .any(|other| other.name == profile.name && other.required == profile.required && other.ignored == profile.ignored);
        if same || profile.validate().is_err() {
            releases.skipped += 1;
            continue;
        }
        state
            .store
            .insert_json_row(JsonTable::ReleaseProfile, None, None, |id| {
                serde_json::to_string(&ReleaseProfile { id, ..profile.clone() }).expect("serializes")
            })
            .await?;
        releases.added += 1;
    }

    // Delay profiles: Sonarr's default replaces Sonoko's; tagged ones are added after the others.
    let mut delays = Counts::default();
    let current: Vec<DelayProfile> = state
        .store
        .json_rows(JsonTable::DelayProfile)
        .await?
        .iter()
        .filter_map(|(id, body)| serde_json::from_str::<DelayProfile>(body).ok().map(|profile| DelayProfile { id: *id, ..profile }))
        .collect();
    let mut next_order =
        current.iter().filter(|profile| profile.order != DEFAULT_DELAY_ORDER).map(|profile| profile.order).max().unwrap_or(0) + 1;
    for value in &sonarr.delay_profiles {
        let Ok(mut profile) = serde_json::from_value::<DelayProfile>(value.clone()) else {
            delays.skipped += 1;
            continue;
        };
        if profile.order == DEFAULT_DELAY_ORDER {
            let Some(default) = current.iter().find(|profile| profile.order == DEFAULT_DELAY_ORDER) else { continue };
            profile.id = default.id;
            profile.tags.clear();
            state
                .store
                .update_json_row(JsonTable::DelayProfile, default.id, None, &serde_json::to_string(&profile).expect("serializes"))
                .await?;
            delays.updated += 1;
            continue;
        }
        profile.tags = remap(&value["tags"], &tags).into_iter().collect();
        let same = current.iter().any(|other| {
            other.tags == profile.tags && other.usenet_delay == profile.usenet_delay && other.torrent_delay == profile.torrent_delay
        });
        if profile.tags.is_empty() || same {
            delays.skipped += 1;
            continue;
        }
        profile.order = next_order;
        next_order += 1;
        state
            .store
            .insert_json_row(JsonTable::DelayProfile, None, None, |id| {
                serde_json::to_string(&DelayProfile { id, ..profile.clone() }).expect("serializes")
            })
            .await?;
        delays.added += 1;
    }

    // Download clients: SABnzbd and qBittorrent only. Sonarr never sends secrets, so those are entered again.
    let mut clients = Counts::default();
    for value in &sonarr.download_clients {
        let implementation = value["implementation"].as_str().unwrap_or_default();
        let name = value["name"].as_str().unwrap_or_default().to_string();
        if !matches!(implementation, "Sabnzbd" | "QBittorrent") {
            clients.skipped += 1;
            warnings.push(format!("Download client {name}: Sonoko supports SABnzbd and qBittorrent, not {implementation}"));
            continue;
        }
        let mut resource = value.clone();
        resource["tags"] = json!(remap(&value["tags"], &tags));
        let existing = state.store.download_client_named(&name).await?;
        let stored = match existing {
            Some(id) => state.store.download_client(id).await?,
            None => None,
        };
        let mut row = match crate::integrations::client_row(&state, existing.unwrap_or(0), &resource, stored.as_ref()) {
            Ok(row) => row,
            Err(error) => {
                clients.skipped += 1;
                warnings.push(format!("Download client {name}: {}", error.body));
                continue;
            }
        };
        let masked = value["fields"].as_array().into_iter().flatten().any(|field| field["value"].as_str() == Some(MASK));
        if row.secrets_enc.is_none() && masked {
            row.enable = false;
            warnings.push(format!(
                "Download client {name}: enter its {} and enable it (Sonarr does not share secrets)",
                if implementation == "Sabnzbd" { "API key" } else { "password" }
            ));
        }
        let category = value["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|field| field["name"] == "tvCategory")
            .and_then(|field| field["value"].as_str())
            .unwrap_or_default()
            .to_string();
        warnings.push(format!("Download client {name}: it uses Sonarr's category \"{category}\"; give Sonoko a category of its own so the two never touch each other's downloads"));
        state.store.save_download_client(&row).await?;
        if existing.is_some() {
            clients.updated += 1;
        } else {
            clients.added += 1;
        }
    }

    Ok(Json(json!({
        "sonarrVersion": sonarr.version,
        "tags": tags.len(),
        "qualityDefinitions": definitions,
        "customFormats": formats.json(),
        "qualityProfiles": profiles.json(),
        "releaseProfiles": releases.json(),
        "delayProfiles": delays.json(),
        "downloadClients": clients.json(),
        "warnings": warnings,
    })))
}

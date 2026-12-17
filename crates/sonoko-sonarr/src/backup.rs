//! Reads the settings out of a Sonarr backup (a `.zip` with `sonarr.db`, or the `.db` itself) into the same shapes
//! the API answers with, so one import handles both. Sonarr's database stores secrets in plain text, so unlike the
//! API a backup brings download clients' keys and passwords along.

use std::io::Read;
use std::path::Path;

use serde_json::{Map, Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteRow};
use sqlx::{Column, Row, SqlitePool, TypeInfo, ValueRef};

use crate::{SonarrError, SonarrSettings};

fn problem(detail: impl Into<String>) -> SonarrError {
    SonarrError::Decode { route: "backup".into(), detail: detail.into() }
}

/// Takes `sonarr.db` out of a backup zip into `scratch`, or answers the file as it is when it is a database.
pub fn database_file(upload: &Path, scratch: &Path) -> Result<std::path::PathBuf, SonarrError> {
    let mut head = [0u8; 4];
    std::fs::File::open(upload).and_then(|mut file| file.read_exact(&mut head)).map_err(|error| problem(error.to_string()))?;
    if &head != b"PK\x03\x04" {
        return Ok(upload.to_path_buf());
    }
    let file = std::fs::File::open(upload).map_err(|error| problem(error.to_string()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| problem(format!("not a readable zip: {error}")))?;
    let mut entry = archive.by_name("sonarr.db").map_err(|_| problem("the zip holds no sonarr.db: is it a Sonarr backup?"))?;
    let mut out = std::fs::File::create(scratch).map_err(|error| problem(error.to_string()))?;
    std::io::copy(&mut entry, &mut out).map_err(|error| problem(error.to_string()))?;
    Ok(scratch.to_path_buf())
}

/// Every row of a table, as column name → JSON value (TEXT that holds JSON stays text; the caller parses it).
async fn rows(pool: &SqlitePool, table: &str) -> Result<Vec<Map<String, Value>>, SonarrError> {
    let rows: Vec<SqliteRow> = sqlx::query(&format!("SELECT * FROM \"{table}\" ORDER BY \"Id\""))
        .fetch_all(pool)
        .await
        .map_err(|error| problem(format!("cannot read {table}: {error}")))?;
    let mut out = Vec::new();
    for row in rows {
        let mut map = Map::new();
        for (index, column) in row.columns().iter().enumerate() {
            let raw = row.try_get_raw(index).map_err(|error| problem(error.to_string()))?;
            let value = if raw.is_null() {
                Value::Null
            } else {
                match raw.type_info().name() {
                    "INTEGER" => json!(row.try_get::<i64, _>(index).unwrap_or_default()),
                    "REAL" | "NUMERIC" => json!(row.try_get::<f64, _>(index).unwrap_or_default()),
                    _ => json!(row.try_get::<String, _>(index).unwrap_or_default()),
                }
            };
            map.insert(column.name().to_string(), value);
        }
        out.push(map);
    }
    Ok(out)
}

fn embedded(value: &Value) -> Value {
    value.as_str().and_then(|text| serde_json::from_str(text).ok()).unwrap_or(Value::Null)
}

fn flag(value: &Value) -> bool {
    value.as_i64().is_some_and(|number| number != 0) || value.as_bool() == Some(true)
}

/// A quality profile's items, with Sonarr's stored quality IDs turned back into the API's quality objects.
fn quality_items(items: &Value) -> Value {
    Value::Array(
        items
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| {
                let mut item = item.clone();
                if let Some(id) = item["quality"].as_i64() {
                    item["quality"] = json!({ "id": id });
                }
                if item.get("items").is_some() {
                    item["items"] = quality_items(&item["items"]);
                }
                item
            })
            .collect(),
    )
}

/// Reads a Sonarr database's settings.
pub async fn read_backup(database: &Path) -> Result<SonarrSettings, SonarrError> {
    let options = SqliteConnectOptions::new().filename(database).read_only(true).create_if_missing(false);
    let pool = SqlitePoolOptions::new().max_connections(1).connect_with(options).await.map_err(|_| problem("not a SQLite database"))?;
    let is_sonarr: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('QualityProfiles', 'DownloadClients', 'Tags')",
    )
    .fetch_one(&pool)
    .await
    .map_err(|_| problem("not a SQLite database"))?;
    if is_sonarr < 3 {
        pool.close().await;
        return Err(problem("this is not a Sonarr database"));
    }
    let settings = read(&pool).await;
    pool.close().await;
    settings
}

async fn read(pool: &SqlitePool) -> Result<SonarrSettings, SonarrError> {
    let tags = rows(pool, "Tags").await?.into_iter().map(|row| json!({ "id": row["Id"], "label": row["Label"] })).collect();
    let quality_definitions = rows(pool, "QualityDefinitions")
        .await?
        .into_iter()
        .map(|row| {
            json!({
                "quality": { "id": row["Quality"] },
                "title": row["Title"],
                "minSize": row.get("MinSize"),
                "maxSize": row.get("MaxSize"),
                "preferredSize": row.get("PreferredSize"),
            })
        })
        .collect();
    let custom_formats = rows(pool, "CustomFormats")
        .await?
        .into_iter()
        .map(|row| {
            let specifications: Vec<Value> = embedded(&row["Specifications"])
                .as_array()
                .into_iter()
                .flatten()
                .map(|wrapped| {
                    let mut fields = wrapped["body"].as_object().cloned().unwrap_or_default();
                    let take = |fields: &mut Map<String, Value>, key: &str| fields.remove(key).unwrap_or(Value::Null);
                    let name = take(&mut fields, "name");
                    let negate = take(&mut fields, "negate");
                    let required = take(&mut fields, "required");
                    json!({ "name": name, "implementation": wrapped["type"], "negate": negate, "required": required, "fields": fields })
                })
                .collect();
            json!({
                "id": row["Id"],
                "name": row["Name"],
                "includeCustomFormatWhenRenaming": flag(&row["IncludeCustomFormatWhenRenaming"]),
                "specifications": specifications,
            })
        })
        .collect();
    let quality_profiles = rows(pool, "QualityProfiles")
        .await?
        .into_iter()
        .map(|row| {
            json!({
                "id": row["Id"],
                "name": row["Name"],
                "upgradeAllowed": flag(row.get("UpgradeAllowed").unwrap_or(&Value::Null)),
                "cutoff": row["Cutoff"],
                "items": quality_items(&embedded(&row["Items"])),
                "minFormatScore": row.get("MinFormatScore").cloned().unwrap_or(json!(0)),
                "cutoffFormatScore": row.get("CutoffFormatScore").cloned().unwrap_or(json!(0)),
                "minUpgradeFormatScore": row.get("MinUpgradeFormatScore").cloned().unwrap_or(json!(1)),
                "formatItems": embedded(row.get("FormatItems").unwrap_or(&Value::Null)),
            })
        })
        .collect();
    let release_profiles = rows(pool, "ReleaseProfiles")
        .await?
        .into_iter()
        .map(|row| {
            // Older Sonarr stored one IndexerId; newer a list, IndexerIds.
            let indexer = row
                .get("IndexerId")
                .and_then(Value::as_i64)
                .or_else(|| embedded(row.get("IndexerIds").unwrap_or(&Value::Null))[0].as_i64())
                .unwrap_or(0);
            let words = |value: &Value| match embedded(value) {
                Value::Array(words) => Value::Array(words),
                _ => value.as_str().map_or(json!([]), |text| json!(text.split(',').collect::<Vec<_>>())),
            };
            json!({
                "name": row.get("Name").cloned().unwrap_or(Value::Null),
                "enabled": flag(&row["Enabled"]),
                "required": words(row.get("Required").unwrap_or(&Value::Null)),
                "ignored": words(row.get("Ignored").unwrap_or(&Value::Null)),
                "indexerId": indexer,
                "tags": embedded(&row["Tags"]),
                "excludedTags": embedded(row.get("ExcludedTags").unwrap_or(&Value::Null)),
            })
        })
        .collect();
    let delay_profiles = rows(pool, "DelayProfiles")
        .await?
        .into_iter()
        .map(|row| {
            json!({
                "enableUsenet": flag(&row["EnableUsenet"]),
                "enableTorrent": flag(&row["EnableTorrent"]),
                // Sonarr's DownloadProtocol: 1 usenet, 2 torrent.
                "preferredProtocol": if row["PreferredProtocol"].as_i64() == Some(2) { "torrent" } else { "usenet" },
                "usenetDelay": row["UsenetDelay"],
                "torrentDelay": row["TorrentDelay"],
                "order": row["Order"],
                "tags": embedded(&row["Tags"]),
                "bypassIfHighestQuality": flag(row.get("BypassIfHighestQuality").unwrap_or(&Value::Null)),
                "bypassIfAboveCustomFormatScore": flag(row.get("BypassIfAboveCustomFormatScore").unwrap_or(&Value::Null)),
                "minimumCustomFormatScore": row.get("MinimumCustomFormatScore").cloned().unwrap_or(json!(0)),
            })
        })
        .collect();
    let download_clients = rows(pool, "DownloadClients")
        .await?
        .into_iter()
        .map(|row| {
            let fields: Vec<Value> = embedded(&row["Settings"])
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, value)| json!({ "name": name, "value": value }))
                .collect();
            json!({
                "id": row["Id"],
                "name": row["Name"],
                "implementation": row["Implementation"],
                "enable": flag(&row["Enable"]),
                "priority": row.get("Priority").cloned().unwrap_or(json!(1)),
                "removeCompletedDownloads": flag(row.get("RemoveCompletedDownloads").unwrap_or(&json!(1))),
                "removeFailedDownloads": flag(row.get("RemoveFailedDownloads").unwrap_or(&json!(1))),
                "tags": embedded(&row["Tags"]),
                "fields": fields,
            })
        })
        .collect();
    Ok(SonarrSettings {
        version: "backup".into(),
        tags,
        quality_definitions,
        custom_formats,
        quality_profiles,
        release_profiles,
        delay_profiles,
        download_clients,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_a_sonarr_database_into_api_shapes() {
        let dir = std::env::temp_dir().join(format!("sonoko-sonarr-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("sonarr.db");
        let options = SqliteConnectOptions::new().filename(&db).create_if_missing(true);
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
        let sql = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/sonarr-v3/backup.sql")).unwrap();
        sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
        pool.close().await;

        let settings = read_backup(&db).await.unwrap();
        assert_eq!(settings.tags.len(), 2);
        assert_eq!(
            settings.custom_formats[1]["specifications"][1],
            json!({
                "name": "1080p", "implementation": "ResolutionSpecification", "negate": false, "required": true,
                "fields": { "order": 6, "implementationName": "Resolution", "value": 1080 },
            })
        );
        assert_eq!(settings.quality_profiles[0]["items"][2]["items"][0]["quality"], json!({ "id": 12 }));
        assert_eq!(settings.release_profiles[0]["indexerId"], 3);
        assert_eq!(settings.delay_profiles[0]["preferredProtocol"], "torrent");
        let qbit = &settings.download_clients[1];
        assert!(qbit["fields"].as_array().unwrap().iter().any(|field| field["name"] == "password" && field["value"] == "real-qbit-pass"));

        // Not Sonarr's.
        std::fs::write(dir.join("other.db"), b"").unwrap();
        assert!(read_backup(&dir.join("other.db")).await.is_err());
        // A zip is unpacked; a .db is used as it is.
        assert_eq!(database_file(&db, &dir.join("x.db")).unwrap(), db);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

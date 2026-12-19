//! Serves the companion plugin as a Shoko plugin repository, so a Shoko server can install and update the plugin
//! from Sonoko itself, without reaching GitHub.
//!
//! `GET /plugin/repository.json` is a manifest in the format of `plugin/repository.json`, with one release for each
//! plugin archive (`Sonoko-Plugin-v<version>-any.zip`) found in the plugin folders: the one the Docker image ships
//! (`SONOKO_PLUGIN_DIR`) and `plugin` in the config folder, where an archive can be dropped by hand. `GET
//! /plugin/<archive>` downloads one. Both are open, like `/ping`: Shoko fetches them without Sonoko's API key, and the
//! plugin is the same public build the releases carry.
//!
//! Shoko downloads the archive from the address the manifest gives as it is (it does not resolve a relative one), so
//! the addresses are absolute, built from the address the manifest was asked at (`Host`, or `X-Forwarded-Host` and
//! `X-Forwarded-Proto` behind a reverse proxy) and the URL base.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::AppState;

/// The package, as in `plugin/repository.json` (a test keeps the two the same).
pub const PACKAGE_ID: &str = "1be58fcb-d1b3-46e1-a70b-c13b559763e2";
const PACKAGE_NAME: &str = "Sonoko";
const PACKAGE_OVERVIEW: &str = "Fetches the AniDB anime related to what you import, following only franchise relations (sequel, prequel, side story, parent story, summary, full story), and serves the franchise graph to Sonoko.";
const PACKAGE_AUTHORS: &str = "atssuroe";
const REPOSITORY_URL: &str = "https://github.com/atssuroe/sonoko";
const HOMEPAGE_URL: &str = "https://github.com/atssuroe/sonoko/blob/main/docs/plugin.md";
const TAGS: [&str; 3] = ["anidb", "relations", "sonoko"];
/// The `Shoko.Abstractions` version the plugin is built against, from its csproj (a test keeps the two the same).
/// The plugin moves in lockstep with the app, so the archives found are taken to be built against this one.
pub const ABSTRACTION: &str = "6.0.0";

const PREFIX: &str = "Sonoko-Plugin-";
const SUFFIX: &str = "-any.zip";

/// A plugin archive found in a plugin folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Archive {
    pub file_name: String,
    pub version: String,
    pub path: PathBuf,
    pub checksum: String,
    pub packed_size: u64,
    pub unpacked_size: u64,
    pub modified: Option<SystemTime>,
}

/// The version an archive's file name carries: `Sonoko-Plugin-v0.1.10-any.zip` is 0.1.10. Only digits and dots, so
/// the name is safe in a URL and Shoko can read the version.
pub fn version_of(file_name: &str) -> Option<String> {
    let version = file_name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let version = version.strip_prefix('v').unwrap_or(version);
    let parts: Vec<&str> = version.split('.').collect();
    let valid = (2..=4).contains(&parts.len())
        && parts.iter().all(|part| !part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit()));
    valid.then(|| version.to_string())
}

fn version_key(version: &str) -> Vec<u64> {
    version.split('.').filter_map(|part| part.parse().ok()).collect()
}

/// The archives in the folders, newest version first. A version found in more than one folder is taken from the
/// first. Files that cannot be read as a zip are left out (and logged).
pub fn scan(dirs: &[PathBuf]) -> Vec<Archive> {
    let mut found: Vec<Archive> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut names: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
            .filter(|(name, path)| version_of(name).is_some() && path.is_file())
            .collect();
        names.sort();
        for (name, path) in names {
            let version = version_of(&name).unwrap_or_default();
            if found.iter().any(|archive| archive.version == version) {
                continue;
            }
            match read(&path) {
                Ok((checksum, packed_size, unpacked_size)) => found.push(Archive {
                    modified: std::fs::metadata(&path).and_then(|meta| meta.modified()).ok(),
                    file_name: name,
                    version,
                    path,
                    checksum,
                    packed_size,
                    unpacked_size,
                }),
                Err(reason) => tracing::warn!(archive = %path.display(), %reason, "left out a plugin archive that cannot be read"),
            }
        }
    }
    found.sort_by_key(|archive| std::cmp::Reverse(version_key(&archive.version)));
    found
}

/// The archive's SHA-256, its size, and the size of its files unpacked.
fn read(path: &Path) -> Result<(String, u64, u64), String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|error| format!("not a zip: {error}"))?;
    let mut unpacked = 0;
    for index in 0..zip.len() {
        unpacked += zip.by_index_raw(index).map_err(|error| error.to_string())?.size();
    }
    let checksum = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    Ok((checksum, bytes.len() as u64, unpacked))
}

/// The address the app is reached at, as the request asked for it: `http://host:port/base`.
pub fn origin(headers: &HeaderMap, url_base: &str) -> Option<String> {
    let first = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(',').next())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let host = first("x-forwarded-host").or_else(|| first(header::HOST.as_str()))?;
    // A host is letters, digits, dots, dashes, colons and brackets (IPv6); anything else is refused, so the manifest
    // never carries a made-up address.
    if !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]_".contains(&b)) {
        return None;
    }
    let scheme = match first("x-forwarded-proto") {
        Some(proto) if proto.eq_ignore_ascii_case("https") => "https",
        _ => "http",
    };
    Some(format!("{scheme}://{host}{}", url_base.trim_end_matches('/')))
}

/// The manifest for the archives, with addresses under `origin`.
pub fn manifest(archives: &[Archive], origin: &str) -> Value {
    let releases: Vec<Value> = archives
        .iter()
        .map(|archive| {
            let released_at = archive
                .modified
                .and_then(|time| jiff::Timestamp::try_from(time).ok())
                .map(|time| time.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
                .unwrap_or_else(|| "1970-01-01T00:00:00Z".into());
            json!({
                "version": archive.version,
                "tag": format!("v{}", archive.version),
                "source_revision": null,
                "released_at": released_at,
                "channel": "Stable",
                "release_notes": format!("See {REPOSITORY_URL}/releases/tag/v{}", archive.version),
                "archives": [{
                    "runtime": "any",
                    "abstraction": ABSTRACTION,
                    "url": format!("{origin}/plugin/{}", archive.file_name),
                    "checksum": format!("sha256:{}", archive.checksum),
                    "packed_size": archive.packed_size,
                    "unpacked_size": archive.unpacked_size,
                }],
            })
        })
        .collect();
    json!([{
        "id": PACKAGE_ID,
        "name": PACKAGE_NAME,
        "overview": PACKAGE_OVERVIEW,
        "authors": PACKAGE_AUTHORS,
        "repository_url": REPOSITORY_URL,
        "homepage_url": HOMEPAGE_URL,
        "tags": TAGS,
        "icon_url": format!("{origin}/Content/Images/Icons/android-chrome-512x512.png"),
        "releases": releases,
    }])
}

async fn archives(state: &AppState) -> Vec<Archive> {
    let dirs = state.plugin_dirs.clone();
    tokio::task::spawn_blocking(move || scan(&dirs)).await.unwrap_or_default()
}

/// `GET /plugin/repository.json`
pub async fn repository(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(origin) = origin(&headers, &state.info.url_base) else {
        return (StatusCode::BAD_REQUEST, axum::Json(json!({ "message": "The request has no usable Host header" }))).into_response();
    };
    let found = archives(&state).await;
    ([(header::CACHE_CONTROL, "no-cache")], axum::Json(manifest(&found, &origin))).into_response()
}

/// `GET /plugin/{file}`: only an archive the manifest lists.
pub async fn download(State(state): State<AppState>, UrlPath(file): UrlPath<String>) -> Response {
    if version_of(&file).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(archive) = archives(&state).await.into_iter().find(|archive| archive.file_name == file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(&archive.path).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/zip".to_string()),
                (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", archive.file_name)),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /api/v3/plugin`: what the plugin repository serves, for Settings > Shoko.
pub async fn status(State(state): State<AppState>) -> axum::Json<Value> {
    let found = archives(&state).await;
    axum::Json(json!({
        "path": "/plugin/repository.json",
        "versions": found.iter().map(|archive| archive.version.clone()).collect::<Vec<_>>(),
        "folders": state.plugin_dirs.iter().map(|dir| dir.display().to_string()).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_come_from_the_file_name() {
        assert_eq!(version_of("Sonoko-Plugin-v0.1.10-any.zip").as_deref(), Some("0.1.10"));
        assert_eq!(version_of("Sonoko-Plugin-1.2.3-any.zip").as_deref(), Some("1.2.3"));
        for bad in [
            "Sonoko-Plugin-v0.1.10-linux.zip",
            "Sonoko-Plugin-v..-any.zip",
            "Sonoko-Plugin-v1-any.zip",
            "Sonoko-Plugin-v0.1.x-any.zip",
            "other.zip",
        ] {
            assert_eq!(version_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_origin_follows_the_request() {
        let headers = |pairs: &[(&'static str, &str)]| {
            let mut map = HeaderMap::new();
            for (name, value) in pairs {
                map.insert(*name, value.parse().unwrap());
            }
            map
        };
        assert_eq!(origin(&headers(&[("host", "nas:8995")]), "").as_deref(), Some("http://nas:8995"));
        assert_eq!(origin(&headers(&[("host", "nas:8995")]), "/sonoko/").as_deref(), Some("http://nas:8995/sonoko"));
        let proxied = headers(&[("host", "sonoko:8995"), ("x-forwarded-host", "sonoko.example.com"), ("x-forwarded-proto", "https")]);
        assert_eq!(origin(&proxied, "").as_deref(), Some("https://sonoko.example.com"));
        assert_eq!(origin(&headers(&[("host", "[::1]:8995")]), "").as_deref(), Some("http://[::1]:8995"));
        assert_eq!(origin(&headers(&[("host", "evil.com/x?")]), ""), None);
        assert_eq!(origin(&HeaderMap::new(), ""), None);
    }

    /// The constants here are the package `plugin/repository.json` publishes, and the Abstractions version its
    /// csproj builds against.
    #[test]
    fn the_package_matches_the_published_one() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let published: Value = serde_json::from_str(&std::fs::read_to_string(root.join("plugin/repository.json")).unwrap()).unwrap();
        let ours = manifest(&[], "http://x");
        for key in ["id", "name", "overview", "authors", "repository_url", "homepage_url", "tags"] {
            assert_eq!(ours[0][key], published[0][key], "{key}");
        }
        let csproj = std::fs::read_to_string(root.join("plugin/src/Sonoko.Plugin/Sonoko.Plugin.csproj")).unwrap();
        assert!(
            csproj.contains(&format!("Include=\"Shoko.Abstractions\" Version=\"{ABSTRACTION}\"")),
            "the csproj's Shoko.Abstractions version changed"
        );
    }
}

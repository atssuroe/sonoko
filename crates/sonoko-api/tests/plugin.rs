//! The plugin repository Shoko installs the plugin from: `/plugin/repository.json` and its archives.

mod common;

use std::io::Write;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{api, state};
use sha2::{Digest, Sha256};
use sonoko_api::router;
use tower::ServiceExt;

/// A zip holding two files of 5 and 7 bytes.
fn archive() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("Shoko.Plugin.Sonoko.dll", options).unwrap();
    zip.write_all(b"hello").unwrap();
    zip.start_file("Sonoko.Plugin.Core.dll", options).unwrap();
    zip.write_all(b"goodbye").unwrap();
    zip.finish().unwrap().into_inner()
}

async fn get(state: &sonoko_api::AppState, uri: &str, headers: &[(&str, &str)]) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder().uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router(state.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    (status, axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap().to_vec())
}

#[tokio::test]
async fn the_app_serves_the_plugin_as_a_shoko_repository_without_the_api_key() {
    let mut state = state().await;
    let base = std::path::PathBuf::from(&state.info.app_data);
    let (image, dropped) = (base.join("image-plugin"), base.join("plugin"));
    std::fs::create_dir_all(&image).unwrap();
    std::fs::create_dir_all(&dropped).unwrap();
    let bytes = archive();
    std::fs::write(image.join("Sonoko-Plugin-v0.1.10-any.zip"), &bytes).unwrap();
    std::fs::write(dropped.join("Sonoko-Plugin-v0.1.9-any.zip"), &bytes).unwrap();
    // The image's copy of a version wins over a dropped one; files that are not archives are left out.
    std::fs::write(dropped.join("Sonoko-Plugin-v0.1.10-any.zip"), b"older").unwrap();
    std::fs::write(dropped.join("Sonoko-Plugin-v0.1.8-any.zip"), b"not a zip").unwrap();
    std::fs::write(dropped.join("notes.txt"), b"x").unwrap();
    state.plugin_dirs = vec![image, dropped];

    let (status, body) = get(&state, "/plugin/repository.json", &[("host", "nas:8995")]).await;
    assert_eq!(status, StatusCode::OK);
    let manifest: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let package = &manifest[0];
    assert_eq!(package["id"], sonoko_api::plugin::PACKAGE_ID);
    assert_eq!(package["icon_url"], "http://nas:8995/Content/Images/Icons/android-chrome-512x512.png");
    let versions: Vec<&str> = package["releases"].as_array().unwrap().iter().map(|release| release["version"].as_str().unwrap()).collect();
    assert_eq!(versions, ["0.1.10", "0.1.9"]);
    let archive = &package["releases"][0]["archives"][0];
    let checksum: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(archive["url"], "http://nas:8995/plugin/Sonoko-Plugin-v0.1.10-any.zip");
    assert_eq!(archive["checksum"], format!("sha256:{checksum}"));
    assert_eq!(archive["packed_size"], bytes.len() as u64);
    assert_eq!(archive["unpacked_size"], 12);
    assert_eq!(archive["abstraction"], sonoko_api::plugin::ABSTRACTION);
    assert_eq!(package["releases"][0]["channel"], "Stable");

    // Behind a reverse proxy, the addresses are the proxy's.
    let (_, body) = get(
        &state,
        "/plugin/repository.json",
        &[("host", "sonoko:8995"), ("x-forwarded-host", "sonoko.example.com"), ("x-forwarded-proto", "https")],
    )
    .await;
    let manifest: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(manifest[0]["releases"][1]["archives"][0]["url"], "https://sonoko.example.com/plugin/Sonoko-Plugin-v0.1.9-any.zip");

    // The archive downloads without the API key, and is what the checksum says.
    let (status, downloaded) = get(&state, "/plugin/Sonoko-Plugin-v0.1.10-any.zip", &[]).await;
    assert_eq!((status, downloaded == bytes), (StatusCode::OK, true));
    // Only listed archives: not unreadable ones, other files or paths.
    for uri in
        ["/plugin/Sonoko-Plugin-v0.1.8-any.zip", "/plugin/notes.txt", "/plugin/Sonoko-Plugin-v0.1.7-any.zip", "/plugin/..%2Fsonoko.db"]
    {
        assert_eq!(get(&state, uri, &[]).await.0, StatusCode::NOT_FOUND, "{uri}");
    }

    // Settings > Shoko reads what is served (with the API key).
    let served = api(&state, "GET", "/api/v3/plugin", None).await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.body["versions"], serde_json::json!(["0.1.10", "0.1.9"]));
    assert_eq!(served.body["path"], "/plugin/repository.json");
    assert_eq!(get(&state, "/api/v3/plugin", &[]).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn with_no_archive_the_repository_is_empty() {
    let state = state().await;
    let (status, body) = get(&state, "/plugin/repository.json", &[("host", "nas:8995")]).await;
    assert_eq!(status, StatusCode::OK);
    let manifest: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(manifest[0]["releases"], serde_json::json!([]));
}

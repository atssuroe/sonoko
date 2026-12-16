#![allow(dead_code)]

use std::path::PathBuf;

use sonoko_shoko::{ShokoAuth, ShokoClient, ShokoSettings};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shoko-v6.0.1").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

pub fn client_for(uri: &str) -> ShokoClient {
    ShokoClient::new(ShokoSettings { base_url: uri.parse().unwrap(), auth: ShokoAuth::ApiKey("test-key".into()), device: "sonoko".into() })
        .unwrap()
}

pub fn ok(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_string(fixture(name)).insert_header("content-type", "application/json")
}

/// Page sizes matching the fixtures: anime 2 a page, episodes 4 a page.
pub fn small_pages() -> sonoko_mirror::MirrorOptions {
    sonoko_mirror::MirrorOptions { anime_page_size: 2, relation_page_size: 100, episode_page_size: 4, file_page_size: 1000 }
}

pub async fn mount_page(server: &MockServer, route: &str, page: u32, fixture_name: &str) {
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param("page", page.to_string()))
        .respond_with(ok(fixture_name))
        .mount(server)
        .await;
}

/// Every route of a full mirror, answered from the fixtures.
pub async fn mount_full_mirror(server: &MockServer) {
    mount_page(server, "/api/v3/Series/AniDB", 1, "series-anidb-page-1.json").await;
    mount_page(server, "/api/v3/Series/AniDB", 2, "series-anidb-page-2.json").await;
    mount_page(server, "/api/v3/Series/AniDB/Relations", 1, "series-anidb-relations-page-1.json").await;
    mount_page(server, "/api/v3/Episode/AniDB", 1, "episode-anidb-page-1.json").await;
    mount_page(server, "/api/v3/Episode/AniDB", 2, "episode-anidb-page-2.json").await;
    mount_page(server, "/api/v3/File", 1, "file-page-1.json").await;
    Mock::given(method("GET")).and(path("/api/v3/ManagedFolder")).respond_with(ok("managedfolder.json")).mount(server).await;
}

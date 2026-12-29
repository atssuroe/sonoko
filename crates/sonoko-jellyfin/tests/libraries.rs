//! What a library says it fetches.

use serde_json::json;
use sonoko_jellyfin::JellyfinClient;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn a_library_tells_which_images_it_fetches() {
    let server = MockServer::start().await;
    let image = |kind: &str, limit: i64| json!({ "Type": kind, "Limit": limit });
    let options = json!([
        { "Type": "Series", "MetadataFetchers": ["Shoko"], "ImageOptions": [image("Logo", 0), image("Backdrop", 3)] },
        { "Type": "Season", "ImageOptions": [image("Backdrop", 1)] },
    ]);
    let folders = json!([
        { "Name": "Anime", "ItemId": "aa", "LibraryOptions": { "TypeOptions": options } },
        { "Name": "Plain", "ItemId": "bb", "LibraryOptions": {} },
    ]);
    let answer = ResponseTemplate::new(200).set_body_json(folders);
    Mock::given(method("GET")).and(path("/Library/VirtualFolders")).respond_with(answer).mount(&server).await;
    let libraries = JellyfinClient::new(&server.uri(), "key").unwrap().libraries().await.unwrap();
    let [anime, plain] = libraries.as_slice() else { panic!("{libraries:?}") };
    assert_eq!((anime.shokofin, plain.shokofin), (true, false));
    assert!(anime.fetches("Series", "Primary") && anime.fetches("Series", "Backdrop") && anime.fetches("Season", "Backdrop"));
    assert!(!anime.fetches("Series", "Logo"), "turned off");
    assert!(plain.fetches("Season", "Logo") && !plain.fetches("Season", "Backdrop"), "Jellyfin's own defaults");
}

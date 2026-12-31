//! Contract tests against real download clients (bible, "Work-order guidance": fixtures first, then live clients).
//! They run only when the client's address is set, and skip otherwise:
//!
//! - `SONOKO_LIVE_QBIT_URL`, `SONOKO_LIVE_QBIT_USER`, `SONOKO_LIVE_QBIT_PASS`: a qBittorrent Web UI. The test makes
//!   the `sonoko-live` category, and puts files in qBittorrent's default save path, so run it on the same machine.
//! - `SONOKO_LIVE_SAB_URL`, `SONOKO_LIVE_SAB_KEY`: a SABnzbd with a `sonoko` category and no news server (so a job
//!   stays queued).
//!
//! `scripts/live-clients.sh` starts both from Ubuntu's packages, and the `live` workflow runs them in CI.

use std::time::Duration;

use sha1::{Digest, Sha1};
use sonoko_clients::{AddOptions, ClientError, ClientSettings, DownloadClient, ItemStatus, Payload};
use url::Url;

const CATEGORY: &str = "sonoko-live";

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

// ── A torrent built from real files ─────────────────────────────────────────

enum Bencode {
    Int(i64),
    Bytes(Vec<u8>),
    List(Vec<Bencode>),
    /// Keys in sorted order, as bencoding requires.
    Dict(Vec<(&'static str, Bencode)>),
}

fn text(value: &str) -> Bencode {
    Bencode::Bytes(value.as_bytes().to_vec())
}

fn encode(value: &Bencode, out: &mut Vec<u8>) {
    match value {
        Bencode::Int(number) => out.extend(format!("i{number}e").bytes()),
        Bencode::Bytes(bytes) => {
            out.extend(format!("{}:", bytes.len()).bytes());
            out.extend(bytes);
        }
        Bencode::List(items) => {
            out.push(b'l');
            items.iter().for_each(|item| encode(item, out));
            out.push(b'e');
        }
        Bencode::Dict(entries) => {
            out.push(b'd');
            for (key, item) in entries {
                encode(&text(key), out);
                encode(item, out);
            }
            out.push(b'e');
        }
    }
}

const PIECE: usize = 16 * 1024;

/// Writes `files` under `{dir}/{name}` and answers a private, trackerless torrent of them.
fn multi_file_torrent(dir: &std::path::Path, name: &str, files: &[(&str, usize)]) -> Vec<u8> {
    let mut all = Vec::new();
    let mut list = Vec::new();
    for (index, (file, size)) in files.iter().enumerate() {
        let bytes: Vec<u8> = (0..*size).map(|n| ((n * 31 + index * 7) % 251) as u8).collect();
        let path = dir.join(name).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        all.extend_from_slice(&bytes);
        list.push(Bencode::Dict(vec![("length", Bencode::Int(*size as i64)), ("path", Bencode::List(vec![text(file)]))]));
    }
    let pieces: Vec<u8> = all.chunks(PIECE).flat_map(|chunk| Sha1::digest(chunk).to_vec()).collect();
    let info = Bencode::Dict(vec![
        ("files", Bencode::List(list)),
        ("name", text(name)),
        ("piece length", Bencode::Int(PIECE as i64)),
        ("pieces", Bencode::Bytes(pieces)),
        ("private", Bencode::Int(1)),
    ]);
    let mut out = Vec::new();
    encode(&Bencode::Dict(vec![("info", info)]), &mut out);
    out
}

// ── qBittorrent ─────────────────────────────────────────────────────────────

/// Signs in with a plain client, for the set-up the adapter does not do: the category and the save path.
async fn qbit_admin(base: &Url, user: &str, pass: &str) -> (reqwest::Client, String) {
    let http = reqwest::Client::new();
    let login = http.post(base.join("api/v2/auth/login").unwrap()).form(&[("username", user), ("password", pass)]).send().await.unwrap();
    let cookie = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|value| value.split(';').next().filter(|pair| pair.contains("SID")).map(str::to_string))
        .unwrap_or_default();
    (http, cookie)
}

async fn until<T>(what: &str, mut look: impl AsyncFnMut() -> Option<T>) -> T {
    for _ in 0..100 {
        if let Some(found) = look().await {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn live_qbittorrent() {
    let (Some(url), Some(user), Some(pass)) = (env("SONOKO_LIVE_QBIT_URL"), env("SONOKO_LIVE_QBIT_USER"), env("SONOKO_LIVE_QBIT_PASS"))
    else {
        eprintln!("skipped: SONOKO_LIVE_QBIT_URL is not set");
        return;
    };
    let base = Url::parse(&format!("{}/", url.trim_end_matches('/'))).unwrap();
    let settings = |password: &str| ClientSettings::Qbittorrent {
        base: base.clone(),
        username: user.clone(),
        password: password.into(),
        category: CATEGORY.into(),
    };

    // A wrong password is told apart from a missing category.
    assert!(matches!(settings("not-the-password").test().await, Err(ClientError::Unauthorized(_))));
    let (http, cookie) = qbit_admin(&base, &user, &pass).await;
    let call = |route: &str| http.post(base.join(route).unwrap()).header("cookie", &cookie);
    call("api/v2/torrents/removeCategories").form(&[("categories", CATEGORY)]).send().await.unwrap();
    let health = settings(&pass).test().await.unwrap();
    assert!(!health.category_exists, "{health:?}");
    assert!(health.version.contains("WebUI API 2."), "{health:?}");
    eprintln!("qBittorrent {}", health.version);
    let made = call("api/v2/torrents/createCategory").form(&[("category", CATEGORY), ("savePath", "")]).send().await.unwrap();
    assert!(made.status().is_success(), "{}", made.status());
    assert!(settings(&pass).test().await.unwrap().category_exists);

    let save_path =
        http.get(base.join("api/v2/app/defaultSavePath").unwrap()).header("cookie", &cookie).send().await.unwrap().text().await.unwrap();
    let save = std::path::PathBuf::from(save_path.trim());
    let client = DownloadClient::new(settings(&pass)).unwrap();
    for item in client.list().await.unwrap() {
        client.remove(&item.id, true).await.unwrap();
    }

    // A torrent whose files are already there: qBittorrent checks them and seeds. The hash is known before adding.
    let name = format!("Live.Show.S01.1080p-{}", std::process::id());
    let torrent =
        multi_file_torrent(&save, &name, &[("Live.Show.S01E01.mkv", 40_000), ("Live.Show.S01E02.mkv", 30_000), ("notes.txt", 100)]);
    let options = AddOptions { title: name.clone(), grab_id: 42, ratio_limit: Some(1.5), ..AddOptions::default() };
    let hash = client.add(Payload::Torrent(torrent.clone()), &options).await.unwrap();
    assert_eq!(hash.len(), 40);
    let done = until("the torrent to be checked", async || {
        client.list().await.unwrap().into_iter().find(|item| item.id == hash && item.status == ItemStatus::Completed)
    })
    .await;
    assert_eq!((done.name.as_str(), done.size, done.left, done.progress), (name.as_str(), 70_100, 0, 1.0));
    assert!(done.seeding, "{done:?}");
    // "Original" content layout: the torrent's own folder, where the hand-off looks for it.
    assert_eq!(done.output_path.as_deref().map(std::path::Path::new), Some(save.join(&name).as_path()), "{done:?}");

    // Its files, by index, and choosing some of them.
    let files = client.files(&hash).await.unwrap();
    assert_eq!(
        files.iter().map(|file| (file.index, file.name.as_str(), file.wanted)).collect::<Vec<_>>(),
        [
            (0, format!("{name}/Live.Show.S01E01.mkv").as_str(), true),
            (1, format!("{name}/Live.Show.S01E02.mkv").as_str(), true),
            (2, format!("{name}/notes.txt").as_str(), true),
        ]
    );
    client.choose_files(&hash, &[0, 1], &[2]).await.unwrap();
    let chosen = client.files(&hash).await.unwrap();
    assert_eq!(chosen.iter().map(|file| file.wanted).collect::<Vec<_>>(), [true, true, false]);

    // Adding it again is refused, not taken as a new item.
    assert!(matches!(client.add(Payload::Torrent(torrent), &options).await, Err(ClientError::Rejected(_))), "a duplicate");

    // A magnet link: the hash comes from the link; with no peers it waits for metadata.
    let magnet_hash = "0123456789abcdef0123456789abcdef01234567";
    let magnet = format!("magnet:?xt=urn:btih:{magnet_hash}&dn=Live.Magnet");
    assert_eq!(client.add(Payload::Magnet(magnet), &AddOptions { grab_id: 43, ..AddOptions::default() }).await.unwrap(), magnet_hash);
    let waiting = until("the magnet", async || client.list().await.unwrap().into_iter().find(|item| item.id == magnet_hash)).await;
    assert!(matches!(waiting.status, ItemStatus::Downloading | ItemStatus::Queued | ItemStatus::Warning), "{waiting:?}");
    assert!(client.files(magnet_hash).await.unwrap().is_empty(), "no metadata yet");

    // Moving it (Move and keep seeding): the files are in the new folder, made for it, and it goes on seeding there.
    let library = save.with_file_name(format!("library-{}", std::process::id())).join("12 Live Show");
    client.move_to(&hash, library.to_str().unwrap()).await.unwrap();
    let moved = until("the move", async || {
        client.list().await.unwrap().into_iter().find(|item| {
            item.id == hash && item.status == ItemStatus::Completed && {
                item.output_path.as_deref().map(std::path::Path::new) == Some(library.join(&name).as_path())
            }
        })
    })
    .await;
    assert!(moved.seeding, "{moved:?}");
    assert!(library.join(&name).join("Live.Show.S01E01.mkv").is_file());
    assert!(!save.join(&name).join("Live.Show.S01E01.mkv").exists(), "moved, not copied");
    // A folder's names, from 5.0 on.
    match client.folder(library.to_str().unwrap()).await {
        Ok(names) => {
            assert_eq!(names, [name.as_str()]);
            assert!(matches!(client.folder("/no/such/folder").await, Err(ClientError::Rejected(_))));
        }
        Err(ClientError::Unsupported(why)) => eprintln!("no folder listing: {why}"),
        Err(error) => panic!("{error}"),
    }

    // Removing, with the data.
    client.remove(magnet_hash, true).await.unwrap();
    client.remove(&hash, true).await.unwrap();
    until("the torrents to go", async || client.list().await.unwrap().is_empty().then_some(())).await;
    until("the data to go", async || (!library.join(&name).exists()).then_some(())).await;
}

// ── SABnzbd ─────────────────────────────────────────────────────────────────

fn nzb(subject: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE nzb PUBLIC "-//newzBin//DTD NZB 1.1//EN" "http://www.newzbin.com/DTD/nzb/nzb-1.1.dtd">
<nzb xmlns="http://www.newzbin.com/DTD/2003/nzb">
  <file poster="sonoko@example.invalid" date="1700000000" subject="&quot;{subject}.mkv&quot; yEnc (1/1)">
    <groups><group>alt.binaries.test</group></groups>
    <segments><segment bytes="500000" number="1">sonoko-live-{subject}@example.invalid</segment></segments>
  </file>
</nzb>"#
    )
    .into_bytes()
}

#[tokio::test]
async fn live_sabnzbd() {
    let (Some(url), Some(key)) = (env("SONOKO_LIVE_SAB_URL"), env("SONOKO_LIVE_SAB_KEY")) else {
        eprintln!("skipped: SONOKO_LIVE_SAB_URL is not set");
        return;
    };
    let base = Url::parse(&format!("{}/", url.trim_end_matches('/'))).unwrap();
    let settings =
        |api_key: &str, category: &str| ClientSettings::Sabnzbd { base: base.clone(), api_key: api_key.into(), category: category.into() };
    assert!(matches!(settings("0000", "sonoko").test().await, Err(ClientError::Unauthorized(_))));
    assert!(!settings(&key, "no-such-category").test().await.unwrap().category_exists);
    let health = settings(&key, "sonoko").test().await.unwrap();
    assert!(health.category_exists && !health.version.is_empty(), "{health:?}");
    eprintln!("SABnzbd {}", health.version);

    let client = DownloadClient::new(settings(&key, "sonoko")).unwrap();
    for item in client.list().await.unwrap() {
        client.remove(&item.id, true).await.unwrap();
    }
    let title = format!("Live.Show.S01E03.1080p.WEB-{}", std::process::id());
    let id =
        client.add(Payload::Nzb(nzb(&title)), &AddOptions { title: title.clone(), priority: 1, ..AddOptions::default() }).await.unwrap();
    // SABnzbd 4 names jobs `SABnzbd_nzo_…`, SABnzbd 5 with a UUID: Sonoko keeps either as given.
    assert!(id.starts_with("SABnzbd_nzo_") || (id.len() == 36 && id.matches('-').count() == 4), "{id}");
    let queued = until("the job", async || client.list().await.unwrap().into_iter().find(|item| item.id == id)).await;
    // With no news server the job waits in the queue, under the name Sonoko gave it.
    assert_eq!(queued.name, title);
    assert!(matches!(queued.status, ItemStatus::Queued | ItemStatus::Downloading | ItemStatus::Paused), "{queued:?}");
    assert_eq!(queued.progress, 0.0);
    assert!(queued.size > 0, "{queued:?}");

    // Something that is not an NZB is refused.
    let refused = client.add(Payload::Nzb(b"not an nzb".to_vec()), &AddOptions { title: "Broken".into(), ..AddOptions::default() }).await;
    assert!(refused.is_err(), "{refused:?}");

    client.remove(&id, true).await.unwrap();
    until("the job to go", async || (!client.list().await.unwrap().iter().any(|item| item.id == id)).then_some(())).await;
}

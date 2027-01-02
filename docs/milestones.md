# Milestones

What was built, in order, and the gate each part had to pass. [The changelog](../CHANGELOG.md) has the details of each release.

The design bible's roadmap says to build "the Shoko mirror, the companion plugin and the franchise view (M0–M1)
before any search or download code" and that each milestone ends at a gate. Its milestone diagram did not survive
in `design-bible.md`, so the split and gates below are this repository's reading of the bible. Change them here if
the intended plan differs.

| Milestone | Scope | State |
| --- | --- | --- |
| Plugin | `Shoko.Plugin.Sonoko`: filtered related-anime fetching, `franchise-graph`, `fetch`, settings page | Done (v0.1.0) |
| **M0** | Workspace, Shoko adapter, schema, initial mirror, live sync, server shell | **Done** |
| **M1** | Franchise engine (pure, golden-file tests first), franchises in the database, the Sonarr-shaped series / episode API and a small read-only franchise view | **Done** |
| **UI** | Port of Sonarr's React UI onto the series / episode API: library, franchise page, add flow with layout preview | **Done**, with the Layout editor |
| **M2** | Settings in the app (Shoko, Prowlarr, clients, path maps; secrets encrypted), quality profiles and custom formats imported from Sonarr, the job table and worker lanes | **Done** |
| **M3** | Prowlarr search, release parser (ported Sonarr regexes and tests), decision engine, interactive search | **Done** |
| **M4** | SABnzbd and qBittorrent, hand-off into Shoko folders, verification via `release:saved`, queue, history, duplicates | **Done** |

Then, release by release:

| Release | Main additions |
| --- | --- |
| **0.1.0** | The above, plus RSS sync, re-search on delete, torrent file choice, notifications, backups, the container image |
| 0.1.2 to 0.1.5 | Films listed whole and in parts, Anime Tosho by AniDB ID, speed on large libraries |
| 0.1.6 to 0.1.9 | The audio rule in four layers: names, tracks, a check after import, learning from your files |
| 0.1.10 to 0.1.12 | Search All Missing, Sonoko as plugin repository, switching tasks off |
| 0.1.13, 0.1.14 | Wrong Audio, library clean-up and check folders, Move All |
| 0.1.15, 0.1.16 | Colour themes, the logo |
| 0.1.17 | Seasonal anime and the calendar |
| 0.1.18 to 0.1.20 | Torrent RSS feeds, seeding limits, Seed then move, Import Selected |
| 0.1.21 | Shoko group sync |
| 0.1.22 to 0.1.26 | System > Status services, Jellyfin's view of a franchise |
| 0.1.27 to 0.1.31 | Artwork: phases 0 to 5 below, and TheTVDB |
| 0.1.32 | Franchise Audit |
| 0.1.33 | Franchise collections |
| 0.1.34 | Release times by audio rule, Move and keep seeding, close polling, Timings |

## M0: Shoko mirror

**Scope**

- A Cargo workspace laid out like the bible's backend stack: `sonoko-shoko` (the only crate that talks to Shoko, and
  for now the only one that depends on reqwest), `sonoko-store` (SQLite schema and queries), `sonoko-mirror` (initial
  mirror, live sync, Shoko health), `sonoko-api` (axum routes), and the `sonoko` binary.
- `sonoko-shoko`: sign-in or API key, version, suspensions, paged AniDB anime / relations / episodes, files with
  links, paths and release info, managed folders, companion-plugin detection, and a SignalR JSON-hub client for
  `/signalr/aggregate`. Written against recorded fixtures (`fixtures/shoko-v6.0.1`).
- `sonoko-store`: migration `0001_init.sql` with all three layers of the bible's data model (mirror, library,
  operations), WAL mode, and `v_duplicate_episode`.
- `sonoko-mirror`: the initial mirror (bible steps 1, 2, 3, 5 and 6), resumable from `sync_cursor` page by page, with
  removal of rows Shoko no longer has; live sync from the `metadata`, `file`, `release`, `managedfolder` and
  `suspension` feeds; reconnect with back-off; a files re-sync after every reconnect; a full re-sync every 24 h.
- `sonoko`: `config.yaml` bootstrap (port 8995, URL base, log level, API key made on first run), `/ping`,
  `/api/v3/system/status`, `/api/v3/health`, `/api/v3/shoko/folder`, API-key auth, graceful shutdown.

**Gate** (all must pass)

1. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass in CI.
2. A full mirror against the fixtures fills every mirror table with the expected rows, and an interrupted mirror
   resumes at the failed page without re-reading earlier pages (`crates/sonoko-mirror/tests/mirror.rs`).
3. A second mirror removes what Shoko no longer has, and a total that changes mid-step restarts the step instead
   of removing rows.
4. The service, against a fake Shoko with a real WebSocket hub, mirrors and then applies a queued
   `metadata:series.added` event (`crates/sonoko-mirror/tests/service.rs`).
5. `/api/v3/health` reports an unreachable Shoko, a down event feed, a missing or incompatible companion plugin,
   and a paused AniDB.
6. **Since done** (see "A real Shoko Server" below): run against a real Shoko 6.0.1, on made-up anime and on a copy
   of a real collection; the mirror's counts matched Shoko's.

**Not in M0** (deferred on purpose): the job table's worker lanes (the mirror runs as one background task),
encrypted settings in the database (the Shoko connection is in `config.yaml` for now), the internal event bus and
`/api/v3/ws`, OpenAPI generation, Prometheus metrics, log files with rotation (logs go to stdout), the container
image, and path maps.

## M1: Franchise engine and view

**Scope**

- `sonoko-franchise`: the bible's "Franchise grouping engine" as a pure crate (no I/O): closure over joining
  relations, `side_story_depth` and `max_entries` with `needs_review`, sort by (start, kind rank, aid) with the
  run rule for partial dates and undated entries last, the main line (prequel/sequel chain of TV, Web and OVAs of at
  least `ova_min_eps` episodes) and its season numbers, `side_story` / `summary` / `alt_version` badges, absolute
  numbers, cross-links, uncached relations reported as `missing`, and every override (`order`, `main_line`,
  `merge_display`, `hide`, `pin`, `detach`, `cut_edge`, `title`). The 16 golden layouts in
  `crates/sonoko-franchise/tests/golden/` were written before the code.
- `sonoko-store`: migration `0002_library.sql` (approx dates, `franchise_link`, the `fetch_request` ledger) and the
  library reads and writes.
- `sonoko-library`: runs the engine over the mirror and keeps the result: add, preview, recompute (one, touched by
  an anime change, or all), a franchise for every collected anime without one, merges (the older franchise keeps
  its ID and takes the other's overrides), splits (an anime that leaves a franchise and has files gets its own,
  monitored like the old one), overrides, edits, episode states and status.
- `sonoko-mirror`: franchises recomputed after every sync; events batched and, after 2 s of quiet, recomputing the
  franchises they touch; uncached related anime asked for through the companion plugin (or Shoko's AniDB refresh
  route), at most 50 per pass, each at most once a week, never while AniDB is paused.
- `sonoko-api`: `/api/v3/series` (list, get, add, edit, delete, `lookup`, `preview`, `{id}/recompute`,
  `{id}/override`), `/api/v3/override/{id}`, `/api/v3/episode?seriesId=`, `/api/v3/episode/monitor`, and the
  read-only view at `/`.

**Gate** (all must pass)

1. fmt, clippy and the workspace tests pass in CI.
2. Every golden layout matches, and a layout does not depend on which anime seeds it or on relation order
   (`crates/sonoko-franchise/tests/golden.rs`).
3. Adding, syncing, merging, splitting, overrides, detaching and episode status work against an in-memory store
   (`crates/sonoko-library/tests/library.rs`).
4. The service builds the fixture franchise after the first mirror and adds anime 9004 to it from a queued
   `series.added` event (`crates/sonoko-mirror/tests/service.rs`).
5. The series and episode routes answer in Sonarr's shapes (`crates/sonoko-api/tests/api.rs`), and the view loads in a
   browser with no script errors (checked by hand with Playwright against the binary).
6. **Since done** (see "A real Shoko Server" below): run against a real Shoko 6.0.1 and a real collection (seven
   franchises). **Still open:** larger franchises with many relations, checked against AniDB.

**Not in M1** (deferred on purpose): the port of Sonarr's UI (its own milestone, above); the global policy in the
database and a policy editor (the engine's defaults apply, with a per-franchise `policy_json` read when set);
episode monitoring carried over when two franchises merge (the merged-away franchise's episode states are rebuilt
from its entries' monitoring); adding an anime Shoko has not cached in one step (Sonoko asks Shoko for it and the
user adds it again once it arrives); posters.

## UI: Sonarr's web UI, ported

**Scope**

- `ui/`: Sonarr's React front end (upstream `develop` at `5c6c271`, recorded in `ui/UPSTREAM.md`), rebranded
  (name, logo, icons, placeholder art, links) and stripped to the pages Sonoko has a job for now: Series (the
  franchise library), Add New, Settings (Tags, UI) and System Status. Sonarr's other pages stay in the tree
  unrouted, ready for the milestones that give them a backend; Library Import is deleted (the Shoko mirror replaces
  it, as the bible says).
- The franchise page (bible table "Franchise page, mapped from Sonarr's series page"): entry panels with the AniDB
  title, kind and relation badges, air range, main-line season, progress badge and AniDB / Shoko links; regular
  episodes, then an **Extras** group for specials, credits, trailers and the rest; AniDB numbers in `#` and an
  optional absolute-number column; **Refresh from Shoko**, **Open in Shoko**, **Newest first / Oldest first** (saved
  per franchise, defaulting to the UI setting `franchiseSort`), Edit (monitoring, new-entry monitoring, title,
  tags) and Delete (Sonoko only). Search, rename, manage episodes and history are gone until their milestones.
- **Layout editor** (Edit layout, on the franchise toolbar and in the Edit dialog): every entry in the engine's
  order, hidden and merged ones included, with move earlier / later, put on or take off the main line, hide / show,
  show inside another entry, and detach into its own franchise (after a confirmation); related anime outside the
  franchise (from its links) and any AniDB id can be pinned in; the franchise's overrides are listed in words, with
  orphaned ones marked, and each can be removed. Every change is a call to the override API, so it survives
  recomputes, and the page reloads the franchises after each one.
- Add New searches the mirror and Shoko's AniDB titles, previews the layout the anime would join, and adds it
  (or asks Shoko to fetch it first).
- `sonoko-api`: the routes the UI boots from (`initialize.json`, localization, settings sections, tags, custom
  filters, quality profile and other stubs), sign-in with the API key and a session cookie, the UI served from the
  binary, Sonarr's save routes (`PUT /series`, `PUT /series/{id}/season`, `/series/editor`), commands
  (`RefreshSeries`), a SignalR hub fed by library changes, and posters proxied from Shoko and cached on disk.
- CI: a `ui` workflow (install from the lockfile, type-check, lint, stylelint, build).

**Gate** (all must pass)

1. fmt, clippy and the workspace tests pass in CI, and the `ui` workflow passes.
2. Sign-in, the session cookie, the shell, `initialize.json`, assets, the startup resources, commands, the hub's
   handshake and live updates, posters and Sonarr's save routes answer as the UI expects
   (`crates/sonoko-api/tests/ui.rs`).
3. Against the binary in a browser (checked by hand with Playwright): the library, the franchise page, the sort
   toggle, Refresh from Shoko, Links, entry and episode monitoring, Edit, Delete, Add New with its preview, and
   the Layout editor (move, reset order, hide / show, show inside, main line, remove an override, pin an unknown id
   (refused with the server's message), detach, and opening it from Edit) all work, with no failed requests other
   than that refusal and no script errors.
4. **Since done:** the UI against a real Shoko 6.0.1 and a real collection (see "A real Shoko Server" below).

**Not in the UI port** (deferred on purpose): a control for `cut_edge` overrides (the series resource does not
carry the relations between entries, so the editor has nothing to show them by; the API takes them, and the
editor lists and removes them); drag and drop in the Layout editor; the monitoring options of the bible (future, missing, main line only) beyond new-entry
monitoring; Calendar, Activity, Wanted, the other Settings pages and System's Tasks, Logs and Updates (they come
back with their backends in M2–M4); renaming Sonarr's "Series" wording to "Franchise" across the UI; posters other
than the lead anime's, and fanart.

## M2: Settings, profiles and jobs

**Scope**

- **Secrets and settings in the database** (migration `0004_settings`): API keys and passwords sealed with
  AES-256-GCM under `SONOKO_SECRET_KEY` (else a generated `secret.key`, with a health notice) and never sent back
  (`********`). The Shoko connection moves out of `config.yaml` (moved automatically at start) to `/config/shoko`,
  which reconnects at once when saved (`ShokoLink`), and has a test route.
- **Jobs** (`sonoko-jobs`, migrations `0005_jobs`, `0007_job_held_key`): every background job is a row, run in the
  bible's lanes at their concurrency, de-duplicated while waiting, retried with back-off (30 s to 1 h, 8 attempts),
  and put back in the queue after a restart. Scheduled tasks (`/system/task`, intervals editable): Shoko full
  re-sync (daily at 04:00 local time, run inside the connected service), Housekeeping, Database backup (weekly, keep 4),
  Indexer status refresh and Check health (15 min). Commands are jobs. Backups are listed, downloaded and deleted
  under `/system/backup`.
- **Decision data** (`sonoko-decision`, pure; migration `0006_profiles`): the quality ladder (Sonarr's IDs and sizes
  in the bible's order), quality, release and delay profiles with Sonarr's validation, custom formats with Sonarr's
  eight condition kinds plus the bible's `anidb_group_in` and `group_crc_known`, and the bible's ten default custom
  formats. Served on Sonarr's routes; franchises take a `qualityProfileId`.
- **Integrations**: `sonoko-prowlarr` (status, indexers, back-off) behind `/config/prowlarr` and the read-only
  `/indexer` list with Sonoko's per-indexer settings; `sonoko-clients` (SABnzbd and qBittorrent connection tests)
  behind `/downloadclient` in Sonarr's provider shape, tested before saving; `/pathmap` with the bible's real-path
  check; `sonoko-sonarr` behind `POST /config/sonarr/import`, the one-time import of tags, definitions, custom
  formats, profiles and clients.
- **UI**: Sonarr's Profiles, Quality, Custom Formats, Download Clients (with Sonoko's path maps instead of remote path
  mappings), Tasks and Backups pages, routed again; new Shoko, Indexers (Prowlarr) and General (API key, Sonarr
  import) pages; the settings index and sidebar list them.

**Gate** (all must pass)

1. fmt, clippy and the workspace tests pass in CI, and the `ui` workflow passes.
2. Secrets are sealed and never returned; the Shoko settings move from `config.yaml` and reconnect when saved
   (`sonoko-store` and `sonoko-api` tests, `tests/settings.rs`).
3. Jobs dedupe, retry with the bible's back-off, respect lane concurrency, survive a restart, and scheduled tasks
   run and record their runs (`sonoko-jobs` tests, `tests/jobs.rs`).
4. Profiles and custom formats follow Sonarr's shapes and rules; a TRaSH export imports as it is
   (`sonoko-decision` tests, `tests/profiles.rs`).
5. Prowlarr, SABnzbd, qBittorrent and Sonarr are read through their adapters against fixtures; clients are tested
   before saving and path maps checked with real folders and files (`tests/integrations.rs`, `tests/import.rs`).
6. In a browser against the binary, with fake Prowlarr, SABnzbd and Sonarr services (checked by hand with
   Playwright): the Shoko page refuses missing credentials and reports a failed test, saves and masks the key;
   Prowlarr tests, saves and lists its indexers, and an indexer setting saves; a SABnzbd client is added through
   Sonarr's dialog; a client path map saves, and a wrong one shows the server's reason; a quality profile, a quality
   definition and a custom format are edited and saved; the Sonarr import reports what it copied; a task runs
   from Tasks; a backup is made from Backups. No failed requests other than the refusals provoked, and no script
   errors.
7. **Since done:** against real Shoko 6.0.1, Prowlarr 3.1, SABnzbd 4.2 and 5.2, qBittorrent 4.6 and 5.3, and Sonarr
   4.0 (the `live` workflow; see "Live download clients", "A real Shoko Server" and "Release" below).

**Not in M2** (deferred on purpose): searching, grabbing and the decision checks themselves (M3); adding to,
polling and removing from download clients, and the hand-off (M4); the internal event bus and `/api/v3/ws`; Connect (webhook and Discord).

## M3: Search, parsing and decisions

**Scope**

- **Parser** (`sonoko-parser`, pure): Sonarr's own regular expressions, generated from its source
  (`crates/sonoko-parser/tools/extract_sonarr_patterns.py`, 184 patterns), run on `fancy-regex` through a .NET-compatibility layer
  (`dotnet.rs`): variable-length lookbehinds become fixed-width alternations, and a repeated group is stepped again
  after a match so every capture is kept, as .NET does. `ParseTitle`, `QualityParser` and `ReleaseGroupParser` are
  ported line by line; the one pattern fancy-regex cannot run (a backreference inside a lookbehind) is rewritten as
  two lookbehinds. An anime layer (`anime.rs`, new patterns on `regex`) adds the bible's fields: season and special
  hints, batch, version, CRC32, source with streaming tags, video, audio, subtitles and flags. It also reads
  `One Piece - 1085` as absolute (not season 10 episode 85), and a fansub title with a resolution but no source
  word as WEB-DL rather than Sonarr's HDTV.
- **Mapping** (`sonoko-decision::map`, pure): titles are normalised and looked up in an index of franchise titles,
  search aliases and each entry's AniDB titles (exact, then close word matches at a lower score). The entry is the
  one the title names, else the season the release names, else the first season. Numbers resolve natively, by season
  hint, or as absolute numbers across the main line. Group and CRC matching a file Shoko has maps with confidence 1.
  Confidence = title score × how the number was resolved.
- **Decisions** (`sonoko-decision::decide`, pure): the bible's ten specifications in order (blocklist; mapped to a
  monitored episode; queue; protocol and delay; quality and size; release profiles; seeders and retention; minimum
  custom-format score; upgrade rule; batch rule), each failure a readable reason with a stable code. Delays and the
  minimum age are temporary. Custom formats match with Sonarr's rule (required ones all, optional ones at least one,
  per condition kind), including the AniDB-group and known-to-Shoko conditions. The best-release order is quality,
  then score, protocol preference, indexer priority, seeders or age, and size nearest the preferred size.
- **Search** (`sonoko-prowlarr::search`, `sonoko-api::search`, migration `0009_search`): queries built from the
  entry's titles and numbers (`sonoko-decision::queries`; at most `maxQueriesPerSearch`, default 6), sent to the
  indexers enabled for that kind of search, with the anime category and each indexer's extra categories; identical
  queries reuse results for 15 minutes. `GET /release?episodeId=` and `?seriesId=&seasonNumber=` answer in the UI's
  release shape, every release with its rejections. An episode search rejects batches; releases for other episodes
  are shown but rejected. The `EpisodeSearch`, `SeasonSearch`, `SeriesSearch` and `MissingEpisodeSearch` commands
  decide automatically (low-confidence mappings rejected), record the releases they would grab in history, and
  mark the episodes searched. A daily missing-episode sweep is a scheduled task, off by default.
  `GET/PUT /series/{id}/searchalias` edits a franchise's search aliases.
- **UI**: search and interactive-search buttons on every franchise entry and episode row (Sonarr's components),
  "Search Monitored" in the franchise toolbar, an "Uncertain" label on low-confidence releases, and the indexer
  options (Sonarr's, plus minimum seeders, automatic-grab confidence, batch coverage and queries per search) on the
  Indexers page.

**Gate** (all must pass)

1. fmt, clippy and the workspace tests pass in CI, and the `ui` workflow passes.
2. All 1,105 applicable Sonarr parser test cases pass (`crates/sonoko-parser/tests/sonarr.rs`, 100% required per
   fixture), and the 76-title anime corpus passes (`tests/anime.rs`). The bible asks for 99% on group, episodes,
   resolution and source.
3. Absolute numbers map correctly on a 12 + 13 + 12 franchise with and without season hints; batches, specials,
   decimal episodes and known files map as the bible says (`sonoko-decision` `map` tests).
4. Each of the ten specifications rejects with a readable reason, and the best release sorts first
   (`crates/sonoko-decision/tests/decide.rs`).
5. Interactive and automatic search run against a fake Prowlarr: queries, the cache, the release shape, batch
   handling, and the history record (`crates/sonoko-api/tests/search.rs`).
6. In a browser against the binary with a fake Prowlarr (checked by hand with Playwright): an episode's interactive
   search shows its releases with qualities, scores and rejection reasons; grabbing answers that it arrives with
   M4; an entry's interactive and automatic search and "Search Monitored" run; the indexer options show and save.
7. **Not yet done:** an anime corpus of real indexer titles. The bible asks for 2,000; this corpus is 81 titles (five of them real file names from a user's library)
   written in the forms anime indexers use, since no indexer could be reached from here. Also not tried against a
   live Prowlarr.

**Not in M3** (deferred on purpose): grabbing (`POST /release`), the queue and download clients (M4); RSS sync and
re-search on delete (need grabbing); the language parser (languages are Japanese, plus English for dubs and dual
audio); the existing files' custom-format scores (counted as 0 until M4 records them at import); placing decimal
episodes (`05.5`) after their regular episode, which needs AniDB's special placement.

## M4: Downloads, hand-off and verification

**Scope**

- **Clients** (`sonoko-clients`): one `DownloadClient` for SABnzbd and qBittorrent: add, list Sonoko's category,
  remove, mark failed, with each client's states mapped as the bible says. SABnzbd gets the NZB's bytes
  (`mode=addfile`) and answers its `nzo_id`; qBittorrent gets the `.torrent` bytes or the magnet link, tagged
  `sonoko,grab-<id>`, and keeps a session cookie, signing in again on 403. A torrent's info hash is worked out
  locally (`torrent.rs`: SHA-1 of the bencoded `info`, or the magnet's hex or base32 hash), so every grab's client ID
  is stored before the add returns, including qBittorrent 5.2's asynchronous adds.
- **Grabs** (`sonoko-api::grab`, migration `0010_grabs`): `POST /release` grabs any release from a search in the last
  30 minutes (as Sonarr, a rejected one too), with an episode or client override. Prowlarr's download link is
  fetched (a redirect to a magnet link included). Automatic searches grab their picks best first, falling through to
  the next accepted release for the same episodes when one cannot be grabbed (no client for its protocol, Prowlarr
  or the client down). Episodes become `grabbed`; history records the grab.
- **Queue** (`sonoko-api::queue`): the "Download Client Poll" task runs every minute, and right after a grab; with
  nothing downloading it asks the clients only every 5 minutes. It records progress, fails broken downloads and
  torrents stalled with no seeds (default 6 h): blocklisted, removed from the client (usenet with its data, torrents
  per the client's setting), episodes back to missing, and searched again (on by default). A download gone from its
  client is `removed`, not blocklisted. Items in Sonoko's category with no grab are shown as unknown. "Remove
  completed" takes verified downloads out of the client: usenet at once, torrents once their seeding limits stop
  them.
- **Hand-off** (`sonoko-api::handoff`, in the hand-off lane): the target is the folder picked for the grab, the
  franchise's folder, the folder holding most of the anime's files (option), or Shoko's drop source, inside
  `<grab id> <release title>/`; with none the grab waits in **needs target** until one is picked in the queue. Video
  files are collected (no samples under 40 MB, no NCOP/NCED); a file plainly of another show fails, and so does one
  whose name's CRC32 does not match its contents. Torrents are hardlinked (copied when that is impossible) so seeding
  continues; usenet files move. Shoko is told (`POST /api/v3/ManagedFolder/NotifyChangeDetected`, the route confirmed
  in Shoko's source).
- **Verification**: placed grabs are followed through the mirror, which re-reads a file on Shoko's `file:hashed` and
  `release:saved`: `hashing` once Shoko has the file (found by its placed path, or by size if Shoko already moved
  it), `verified` once Shoko links it to the grab's episodes, `verified_other` (flagged in the queue) when it links
  others, `unrecognized` after the identify timeout (default 2 h), with "notify Shoko again". The option "Remove
  replaced files" deletes an upgraded episode's other files through Shoko (off by default).
- **Activity**: Sonarr's Queue (with Sonarr's remove dialog), History and Blocklist pages, routed again on
  Sonarr-shaped `/queue`, `/queue/status`, `/queue/details`, `/history` and `/blocklist`; a Duplicates page
  (`/duplicates`) marking the file to keep by quality, version and size, deleting only on request, through Shoko.
  Episode rows show the grab state (grabbed, downloading with %, placed, hashing, needs target, unrecognized,
  other episodes). The Download Clients page has the hand-off options.

**Gate** (all must pass)

1. fmt, clippy and the workspace tests pass in CI, and the `ui` workflow passes.
2. Both client adapters add, list (with state mapping) and remove against fixtures in each client's API shape;
   qBittorrent signs in again on an expired session; the info hash is known up front for `.torrent` files and magnet
   links (`crates/sonoko-clients/tests/clients.rs`, `torrent.rs` tests).
3. A usenet grab goes from an automatic search through downloading, the hand-off into the drop source (samples left
   behind), Shoko hashing and linking it, to verified, and leaves SABnzbd's history (`tests/downloads.rs`).
4. A failed torrent is blocklisted, removed and searched again; the search falls through to the next release; the
   new torrent is hardlinked and keeps seeding. With no managed folder the grab waits for a target and is placed in
   the one picked. A file linked to other episodes is flagged, never silently accepted (`tests/downloads.rs`).
5. In a browser against the binary with fake Prowlarr and SABnzbd (checked by hand with Playwright): an interactive
   grab reaches the queue, downloads, and lands in the drop source; the episode row and History show it; a queue
   item is removed through Sonarr's dialog; Blocklist, Duplicates and the hand-off options work. No script errors.
6. **Since done (see "Live download clients" below):** contract tests against a real qBittorrent and SABnzbd.
   **Not yet done:** a live Shoko: the hand-off has not met a real `release:saved`.

**Not in M4** (deferred on purpose, then done in the follow-ups below): RSS sync and re-search on delete; choosing
files inside a multi-file torrent; mapping an unknown queue item by hand. The internal event bus and
`/api/v3/ws` came after (below), then Connect notifications.

## After M4: automatic grabbing, torrent files, unknown items

**Scope**

- **RSS sync** (bible, "Automatic grabbing"; off by default, Settings → Indexers → Options → RSS Sync): every
  `rssSyncInterval` minutes (the "RSS Sync" task checks every 5), Prowlarr is asked for the newest releases of each
  RSS-enabled indexer (a search with no query). Every release is decided on as in an automatic search; those for
  monitored episodes of entries that are airing (an unaired regular episode, or one aired in the last 30 days) are
  grabbed: missing episodes, and upgrades the profile allows.
- **Re-search on delete** (off by default, Settings → Indexers → Options → Re-search on Delete): episode status
  refreshes record episodes whose last file went (migration `0011_followups`, `episode_lost`). The "Re-search Deleted
  Episodes" task, every 5 minutes, searches those still monitored and missing after 10 minutes (so a file Shoko is
  only replacing does not set off a search). With the switch off, nothing is kept for later.
- **Torrent files** (qBittorrent `torrents/files` and `torrents/filePrio`): once a torrent's file list is known, only
  the video files of the grab's episodes are downloaded; samples, opening and ending credits, subtitles, fonts and
  other episodes are skipped (when nothing would be left, the torrent is left as it is). The hand-off takes only the
  chosen files. In the queue, "Choose files" shows a torrent's files and changes the choice
  (`GET`/`PUT /queue/{id}/files`).
- **Unknown items**: an item in Sonoko's category that Sonoko did not grab shows in the queue (as in this Sonarr UI
  version, unless the "Exclude unknown" filter is on) with "Map to episodes". Sonoko suggests the franchise and
  episodes from its name (`GET /queue/unknown/suggest`); mapping (`POST /queue/unknown/map`) makes it a grab, which
  the queue follows, hands to Shoko and verifies.

**Gate** (all must pass)

1. fmt, clippy and the workspace tests pass in CI, and the `ui` workflow passes.
2. RSS sync does nothing while off, grabs nothing for entries that are not airing, and grabs for an airing entry,
   asking Prowlarr for its feed with no query (`tests/downloads.rs`).
3. An episode that loses its last file is forgotten while the switch is off and searched again when it is on.
4. A batch torrent downloads only the grab's episode's file, the choice can be read and changed, and only that file
   is handed off; the choice itself is unit-tested with samples, credits, subtitles and fonts (`files.rs`).
5. An unknown SABnzbd job is listed, its mapping is suggested from its name, a mapping to another franchise's
   episodes is refused, and once mapped it is followed as a grab.
6. In a browser against the binary with fake Prowlarr and SABnzbd (checked by hand with Playwright): an unknown job
   appears in the queue, the mapping dialog pre-selects Sonoko's guess, mapping it hands it to Shoko; the RSS switch
   saves. No script errors.
7. **Not yet done:** choosing torrent files was not tried in a browser (no fake qBittorrent there); it is covered by
   the API tests above.

## Event bus and `/api/v3/ws`

**Scope**

- **Bus** (`sonoko-api::events`): modules publish typed events (`Event`); anything in the process can subscribe.
  The bible's core set: `franchise.added`, `franchise.restructured`, `entry.added`, `episode.status_changed`,
  `release.grabbed`, `download.progress`, `download.completed`, `download.failed`, `handoff.placed`,
  `handoff.verified`, `handoff.unrecognized`, `shoko.sync_progress`, `shoko.unreachable`, `health.changed`; and
  `franchise.updated`, `franchise.removed`, `handoff.needs_target` and `shoko.reachable` beside them.
- **Sources**: the library reports franchises added, changed, restructured (anime left, or franchises merged in) and
  removed, entries that joined, and every episode whose status changed (status refreshes now answer exactly which
  rows changed, with SQLite's `RETURNING`). Grabs, polls, hand-offs and verification publish their events where they
  happen. A watcher looks at the Shoko status and the health findings every 2 seconds and publishes changes.
- **WebSocket** `/api/v3/ws`: the API key (header, `?apikey=` or the session cookie); a `hello` listing every type;
  then `{"type", "at", "data"}` messages, optionally filtered (`?types=download.*,handoff.verified`); `lagged` when
  a slow client missed some; pings every 30 seconds.
- The ported Sonarr UI keeps its SignalR hub for its own messages; the bus is Sonoko's.

**Gate**

1. fmt, clippy and the workspace tests pass in CI.
2. The socket needs the API key, greets with the types, filters by type and family, and streams what the library and
   the bus publish (`tests/ui.rs`); a usenet grab publishes grabbed, progress, completed, placed and verified in
   order, with its episode going grabbed then have (`tests/downloads.rs`); Shoko reachability, mirror progress and
   health changes are published (`tests/ui.rs`).
3. Against the binary: a client on `/api/v3/ws?types=franchise.*` gets `franchise.updated` when a franchise is
   edited (checked by hand).

## Connect: webhook and Discord notifications

**Scope**

- **Triggers** (bible, "Notifications"): On Grab, On Verified, On Unrecognized, On Download Failure and On Health
  Issue (errors; warnings too with "Include Health Warnings"). In Sonarr's resource, On Verified is `onDownload`, On
  Unrecognized `onManualInteractionRequired`; `onDownloadFailure` is Sonoko's own. Sonarr's other triggers answer
  `supportsOn…: false`.
- **Targets**: a generic webhook (POST or PUT, optional basic auth; the password is sealed) and Discord (webhook URL,
  optional name and avatar). Sending lives in the adapter crate `sonoko-notify`.
- **Payload**: Sonarr's webhook payload (`Grab`, `Download`, `ManualInteractionRequired`, `Health`, `Test`) plus
  `DownloadFailure` (Lidarr's name), with `anidbId`/`anidbIds` on the series, `anidbId`/`anidbEpisodeId`/
  `shokoEpisodeId` on each episode, `shokoFileIds` and `otherAnidbEpisodeIds` on `Download`, and `grabId`. Discord
  gets one embed in Sonarr's colours.
- **Delivery**: the notifier listens on the event bus and queues a `SendNotification` job per connection that wants
  the event (and, when the connection has tags, whose franchise shares one), on a new `notify` lane (2 at once). A
  service that is down or rate-limiting is retried with the job back-off; a refusal (4xx) fails the job with the
  service's answer. Health issues present at start-up are not sent.
- **API**: Sonarr's provider shape at `/api/v3/notification` and `/api/v3/connection` (list, get, schema, add, edit,
  delete, bulk delete, test, testall). Saving sends a test first, unless `forceSave`.
- **UI**: Settings > Connect, with only Webhook and Discord to add and only Sonoko's five triggers to tick.

**Gate**

1. fmt, clippy and the workspace tests pass in CI.
2. The adapter posts JSON with basic auth, reports the service's answer, and reads Discord's rate limit
   (`sonoko-notify/tests`); the schema, saving with a test, masking, unique names, forced saves, testall and Discord's
   embed (`sonoko-api/tests/notifications.rs`); a usenet grab sends `Grab` and `Download` to a webhook with the
   franchise, the AniDB episode and the Shoko file (`tests/downloads.rs`).
3. In the browser against the binary: a webhook and a Discord connection added through Settings > Connect, their test
   messages received, and a search's grab sent to both.

## Live download clients

**Scope**

- **Contract tests** against the real programs, run when their addresses are set and skipped otherwise
  (`crates/sonoko-clients/tests/live.rs`): the connection test (a wrong password or API key, a missing category), adding
  a multi-file torrent whose files are already there (qBittorrent checks and seeds it), its files and choosing them,
  a duplicate refused, a magnet waiting for metadata, removal with the data; an NZB queued under Sonoko's name, a
  non-NZB refused, removal.
- **End to end** (`crates/sonoko-api/tests/downloads.rs`, `a_live_qbittorrent_grab_is_hardlinked_into_shoko`): an
  episode search grabs a real `.torrent`, qBittorrent finishes it, and the hand-off hardlinks the file into the drop
  source while it keeps seeding.
- **`scripts/live-clients.sh apt|docker <dir>`** starts both clients (Ubuntu's packages, or the linuxserver.io images)
  and writes the variables the tests read. The `live` workflow runs both ways, on changes to `crates/` and weekly.

**What the real clients showed**

- SABnzbd 4.2 answers a wrong API key with HTTP 403 and the text `API Key Incorrect`, not the JSON error the fixture
  had. Sonoko reported "the client answered HTTP 403" and flagged the host field; it now reports the key.
- SABnzbd 5 names jobs with a UUID instead of `SABnzbd_nzo_…`. Sonoko treats the ID as opaque, so only the test's
  expectation changed.
- qBittorrent 5.3 does not answer a sign-in with `Ok.` in every case; the start-up script now waits for the session
  cookie (the adapter already relied on the cookie).
- A single-file torrent's release title ends in `.mkv`, and the drop-source folder named after it did too. The folder
  name now drops a video extension.

**Gate**

1. fmt, clippy and the workspace tests pass in CI.
2. Here, against qBittorrent 4.6.3 and SABnzbd 4.2.2 (Ubuntu 24.04's packages): the contract tests and the end-to-end
   test pass. In the smoke app, a search grabbed a torrent to the real qBittorrent and it was hardlinked into the
   drop source.
3. In CI, the `live` workflow passes for Ubuntu's packages and for the current images (qBittorrent 5.3.1, SABnzbd
   5.2.0 when this was written).
4. **Not yet done:** SABnzbd finishing a download (it needs a news server).

## A real Shoko Server

Shoko Server 6.0.1, built from source (`dotnet build Shoko.CLI`) and run with its own `SHOKO_HOME`, checked by hand.
AniDB cannot be reached from where this ran, so Shoko got its anime from its own AniDB cache: two made-up anime
(990001, and its sequel 990002) written as `Anime_HTTP/AnimeDoc_<aid>.xml` and loaded with
`POST /api/v3/Series/AniDB/990001/Refresh?cacheOnly=true&createSeriesEntry=true`. Files were linked to episodes by
hand (`POST /api/v3/File/<id>/Link`), which saves a release exactly as AniDB identification does.

**What worked**

- **The plugin** loads and initialises in a real Shoko (`[Sonoko] Ready`). `status`, `franchise-graph`, `pending` and
  `fetch` answer as documented, and refuse requests without an API key. When 990001 was imported it followed the
  sequel, requested 990002, saw it arrive and continued the walk; the franchise graph had both, with the sequel edge.
- **Sonoko's connection**: the version probe, the plugin probe, AniDB's ban state, the five event feeds, and a full
  sync (both managed folders, both anime, five episodes, the relations). Sonoko built the two-entry franchise itself.
- **Files**: a file dropped into the drop source was hashed by Shoko and reached Sonoko's mirror through the event
  feed, with the same absolute path the hand-off writes.
- **The whole loop**: a search grabbed a torrent to a real qBittorrent; it was hardlinked into Shoko's drop source;
  Shoko hashed it (grab `hashing`, "Shoko is identifying it"); once the file was linked to the episode the grab was
  verified, the episode became `have` and the queue emptied. Linked to the wrong episode instead, the grab was flagged
  `verified_other` ("Shoko linked it to episodes the grab did not target"), the linked episode became `have` and the
  targeted one stayed `missing`.

**On a real collection.** The test Shoko also ran on a copy of a user's Shoko 6.0.1 database (7 anime, 108 episodes,
92 files; their AniDB cache files and title list beside it). Sonoko mirrored all of it, built seven one-entry
franchises with every regular episode had, left specials, credits and trailers unmonitored, and asked Shoko for the
three sequels the collection's anime name but Shoko lacks (not for an alternative version). That showed two gaps,
now closed:

- **"Waiting for AniDB data"** (bible, plugin `pending`): nothing told the user that a franchise is waiting for
  sequels Shoko has not fetched. The franchise resource now carries `waitingFor` (each related anime the engine would
  take in, with the entry and relation that name it and when Shoko was asked), and the franchise page says so.
- **Relation links on the franchise page**: the page took the franchise from the series list, which leaves the links
  out, so its Links popover never listed related franchises. It now reads the franchise's own resource as well.

**In CI** (the `live` workflow's `shoko` job): `scripts/live-shoko.sh` builds Shoko Server at tag v6.0.1 and the
plugin, completes Shoko's setup through its API (with AniDB's addresses pointed at a closed local port, so AniDB is never
contacted even where the network allows it), and loads the made-up anime in `fixtures/shoko-live` (990001, its
sequel 990002, and a sequel 990003 deliberately left out). `scripts/live_shoko_check.py` then starts Sonoko with a
fresh database and checks: Shoko's version, the plugin and the event feeds; the plugin's API key check, status and
walk to the sequel; one franchise with both entries, waiting for 990003; five missing episodes; a file dropped into
the drop source hashed by Shoko and mirrored; and, once linked to episode 1 in Shoko, only that episode had.

**Not checked**: identification by AniDB itself (no AniDB access), Shoko moving files out of the drop source, and
Shoko v5.

## Release (v0.1.0)

**Scope**

- **Security review** against the bible's list (`docs/app-notes.md`, "Security review"): API keys kept out of error
  messages (they rode in reqwest's URLs), hand-off writes checked to stay inside the managed folder, CORS tested.
- **Prowlarr and Sonarr, for real** (`scripts/live-arr.sh`): the Prowlarr adapter against Prowlarr 3.1, with a search
  and a download through its own Torznab indexer pointed at a mock feed; Sonoko's import from Sonarr 4.0 with a
  tag, a custom format and a delay profile of its own (no warnings).
- **The image** (bible, "Container"): `Dockerfile` builds the UI, then one static (musl) binary with it embedded, on
  Alpine with tini; `docker/entrypoint.sh` runs it as `PUID:PGID` and refuses root. The `image` workflow builds it
  and checks it answers, runs as the given user and keeps its state in `/config`.
- **The release workflow** (on a `v*` tag): the image for amd64 and arm64 on `ghcr.io/atssuroe/sonoko`, static
  binaries for x86_64 and aarch64, the plugin package, and a GitHub release with the changelog's section.

**Gate**

1. fmt, clippy, the workspace tests, the UI checks, and the `live` and `image` workflows pass in CI.
2. The static binary starts from an empty folder, serves the embedded UI and answers `/ping` (checked here).
3. **Done:** v0.1.0 is published: the image `ghcr.io/atssuroe/sonoko` (`0.1.0`, `0.1`, `latest`; amd64 and arm64,
   pullable without signing in), and on the GitHub release the static binaries with checksums and the plugin
   package. The first run of the workflow stopped at its last step (it downloaded the Docker build records with the
   release files); the fixed workflow finished it as a manual run for the tag. A downloaded binary matched its
   checksum and started.

## Artwork phase 0: proof

The design is `docs/artwork.md`. Phase 0 asks whether a preferred image in Shoko reaches Jellyfin through Shokofin and
stays there.

**Gate**: the poster shows after a scan, after "Replace existing images" and after a regrouping, in Shokofin's three
library structures.

**Passed** on Shoko Server 6.0.1, Jellyfin 12.4 and Shokofin 6.1.1, with the two made-up anime of `fixtures/shoko-live`
(the `artwork` workflow, `scripts/live_artwork_check.py`). What it showed, and what it did not test, is in
`docs/artwork.md` under "What phase 0 showed". The TheMovieDb job reads one real show from TMDB, so it needs TMDB to be up.

## Artwork phase 1: see

**Scope**: the `sonoko-jellyfin` adapter crate (the client moved out of `sonoko-api`, plus libraries, films, collections
and pictures), the rules for which entry supplies each picture (`sonoko_decision::artwork`), `GET
/api/v3/series/{id}/artwork`, and a read-only Artwork page beside the franchise page's Jellyfin button.

**Gate**: the correct entry and shared-entry marks for every case in the test matrix of `docs/artwork.md`; no writes.

**Passed** in eleven Shokofin setups on real software (the `artwork` workflow's `page` jobs,
`scripts/live_artwork_page_check.py`): every entry gets a poster of its own width, so the width Jellyfin reports tells
where a picture came from, whatever Sonoko says. `crates/sonoko-api/tests/artwork.rs` checks that only reads are sent.
What was not covered is in `docs/artwork.md` under "What phase 1 showed".

## Artwork phase 2: pick

**Scope**: choosing a poster, backdrop or logo on the Artwork page, from Shoko's images or an upload; setting it in Shoko
and on every Jellyfin item that shares it; undo; history (`artwork_change.rs`, migration 0024).

**Gate**: a season poster changes, survives a refresh, and undo restores the old one.

**Passed** in Shokofin's three structures on real software (the `artwork` workflow's `pick` jobs,
`scripts/live_artwork_pick_check.py`), for posters, backdrops and logos. What was not covered is in `docs/artwork.md`
under "What phase 2 showed".

## Artwork phase 3: keep

**Scope**: a picture of an item's own where it shares its Shoko entry, kept by Sonoko; the `CheckArtwork` task that puts
it back after scans; System > Status findings for pictures replaced twice in a day, files in the way and Shokofin
settings that ignore choices (`artwork_keep.rs`, migration 0025).

**Gate**: a show poster different from season 1's survives a Sonoko regrouping.

**Passed** on real software (the `artwork` workflow's `keep` jobs, `scripts/live_artwork_keep_check.py`), also when the
regrouping makes Jellyfin build a new show. What was not covered is in `docs/artwork.md` under "What phase 3 showed".

## Artwork phase 4: sources

**Scope**: pictures from TMDB, fanart.tv and MediUX in the picture window (`sonoko-artwork`, `artwork_sources.rs`), the
TMDB season an anime is (`match_season`, migration 0026) and setting it by hand, Settings > General > Artwork.

**Gate**: candidates from all four sources for one matched anime; an uncertain match is never used automatically.

**Passed**: Shoko and MediUX on real software (the `artwork` workflow's `sources` job,
`scripts/live_artwork_sources_check.py`). TMDB and fanart.tv need keys and the tests use made-up answers for them; both were
confirmed with real keys on December 31, 2026. See `docs/artwork.md`, "What phase 4 showed".

**Added after it**: episodes' pictures, thumbs, banners, clear art and discs, and the check for missing artwork with its
filling of episodes (`artwork_missing.rs`), which is phase 5's first rule. Checked on real software by the `episodes`
jobs (`scripts/live_artwork_episodes_check.py`).

## Artwork phase 5: sets

**Scope**: whole MediUX sets, posters and title cards, seen before they are used, applied and undone together
(`artwork_sets.rs`, migration 0027). Also following a set
(migration 0028) and boxsets. Then filling the other
missing kinds (`artwork_fill.rs`, `sonoko_decision::artwork_pick`), which completes the phase.

**Gate**: a set never touches a picture chosen by itself unless it is ticked; two previews give identical results.
`crates/sonoko-api/tests/artwork_episodes.rs` checks the first, and a preview is worked out from lists in a fixed order. The
`sources` job applies and undoes a real MediUX set.

**Added after it**: TheTVDB as a source, tested on made-up answers only (0.1.31).

## Franchise Audit (0.1.32)

**Scope**: every franchise compared with what AniDB's relations alone would make, and moving series back
(`crates/sonoko-api/src/audit.rs`). How it works is in `docs/app-notes.md`, "Franchise Audit".

## Franchise collections (0.1.33)

**Scope**: a Jellyfin collection per franchise, without Shoko's groups (`collections.rs`).

**Gate**: made, updated and removed on a real Jellyfin 12, never touching a collection Sonoko didn't make (the `collections`
workflow).

## From release to Jellyfin, faster (0.1.34)

**Scope**: release times by the audio rule (`releases.rs`, migration 0031), Move and keep seeding, polling every 10 seconds near
the end of a download, Activity > Timings.

**Gate**: the `live` workflow moves a real torrent in qBittorrent 5.3.2 into Shoko's folder and goes on seeding it. Real dub times
need an AnimeSchedule.net token, and were tested on made-up answers only.

## Wrong links and the dump folder (0.1.36)

**Scope**: finding and fixing files linked to the wrong episode (`links.rs`, `sonoko_decision::links`, migration 0033), the dump folder
(`dumpfolder.rs`, `queue_dump.rs`), and bringing files back (`restore.rs`), all with undo.

**Gate**: `crates/sonoko-api/tests/links.rs` runs each of them, a restart half way, and a failing Shoko, against a stand-in that keeps
files and release records as Shoko 6.0.1 does. The `live` workflow finds, fixes and undoes a wrong link on a real Shoko, and brings a
file back there and sends it out again (`scripts/live_links_check.py`). **Not covered**: anything that asks AniDB, which that Shoko
cannot reach, such as Rescan and MyList.

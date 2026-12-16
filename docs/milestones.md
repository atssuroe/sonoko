# Milestones

The design bible's roadmap says to build "the Shoko mirror, the companion plugin and the franchise view (M0–M1)
before any search or download code" and that each milestone ends at a gate. Its milestone diagram did not survive
in `design-bible.md`, so the split and gates below are this repository's reading of the bible. Change them here if
the intended plan differs.

| Milestone | Scope | State |
| --- | --- | --- |
| Plugin | `Shoko.Plugin.Sonoko`: filtered related-anime fetching, `franchise-graph`, `fetch`, settings page | Done (v0.1.0) |
| **M0** | Workspace, Shoko adapter, schema, initial mirror, live sync, server shell | **Done** |
| **M1** | Franchise engine (pure, golden-file tests first), franchises in the database, the Sonarr-shaped series / episode API and a small read-only franchise view | **Done** |
| UI | Port of Sonarr's React UI onto the series / episode API (library, franchise page, add flow, overrides) | Next |
| M2 | Settings in the app (Shoko, Prowlarr, clients, path maps; secrets encrypted), quality profiles and custom formats imported from Sonarr, the job table and worker lanes | |
| M3 | Prowlarr search, release parser (ported Sonarr regexes and tests), decision engine, interactive search | |
| M4 | SABnzbd and qBittorrent, hand-off into Shoko folders, verification via `release:saved`, queue, history, duplicates | |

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
6. **Not yet done: run against a live Shoko v6.0.x.** The fixtures were written from Shoko's source, not recorded
   from a running server. Point Sonoko at a real Shoko and compare `/api/v3/system/status` counts with Shoko's
   own before relying on the mirror; record any shape differences as new fixtures.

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
6. **Not yet done: run against a live Shoko v6.0.x** (as in M0), and check the layouts of a few real franchises
   against AniDB.

**Not in M1** (deferred on purpose): the port of Sonarr's UI (its own milestone, above); the global policy in the
database and a policy editor (the engine's defaults apply, with a per-franchise `policy_json` read when set);
episode monitoring carried over when two franchises merge (the merged-away franchise's episode states are rebuilt
from its entries' monitoring); adding an anime Shoko has not cached in one step (Sonoko asks Shoko for it and the
user adds it again once it arrives); posters.

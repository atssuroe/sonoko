# Milestones

The design bible's roadmap says to build "the Shoko mirror, the companion plugin and the franchise view (M0–M1)
before any search or download code" and that each milestone ends at a gate. Its milestone diagram did not survive
in `design-bible.md`, so the split and gates below are this repository's reading of the bible. Change them here if
the intended plan differs.

| Milestone | Scope | State |
| --- | --- | --- |
| Plugin | `Shoko.Plugin.Sonoko`: filtered related-anime fetching, `franchise-graph`, `fetch`, settings page | Done (v0.1.0) |
| **M0** | Workspace, Shoko adapter, schema, initial mirror, live sync, server shell | **Done** |
| M1 | Franchise engine (pure, golden-file tests first) and the franchise view (series list + franchise page, read-only) | Next |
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

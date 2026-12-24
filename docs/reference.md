# Sonoko: reference

How the app works, its settings, its API and how to build it. For installing it, see the [README](../README.md).

## How it works

The Rust server keeps a copy of what Shoko knows: every AniDB anime Shoko has cached (owned or not) with titles,
relations and episodes, every file with its locations and the episodes it holds, and Shoko's managed folders. It
makes the copy on first start (resuming page by page if interrupted), then follows Shoko's SignalR events, and
re-syncs files after every reconnect and everything once a day.

From that copy it builds **franchises**: every collected anime joins one, grouped along AniDB's sequel, prequel and
side-story relations and ordered by air date, with the main line numbered as seasons. Related anime Shoko has not
cached yet are asked for through the companion plugin. Open `http://localhost:8995/`, make the account the first
visit asks for, and sign in for Sonarr's interface: the library, each franchise with its entries as season panels, and Add
New, which previews the franchise an anime would join before adding it.

## Environment variables

| Variable | Overrides |
| --- | --- |
| `SONOKO_CONFIG_DIR` | The config folder (default `/config` if it exists, else `./config`) |
| `SONOKO_PORT`, `SONOKO_BIND_ADDRESS`, `SONOKO_URL_BASE` | Where Sonoko listens |
| `SONOKO_LOG_LEVEL`, `SONOKO_LOG_FORMAT` | `info`, `debug`, …; `text` or `json` |
| `SONOKO_SECRET_KEY` | The key that seals stored secrets (at least 32 characters) |
| `SONOKO_SHOKO_URL`, `SONOKO_SHOKO_API_KEY`, `SONOKO_SHOKO_USERNAME`, `SONOKO_SHOKO_PASSWORD`, `SONOKO_SHOKO_DEVICE` | The Shoko connection, saved into the database at start |
| `SONOKO_UI_DIR` | Serve the web UI from this folder instead of the copy built into the binary |
| `SONOKO_PLUGIN_DIR` | A folder of plugin archives served at `/plugin/repository.json` (the image sets it to its own build; `<config>/plugin` is read too) |
| `SONOKO_ANIMESCHEDULE_URL` | Another address for AnimeSchedule.net's API (`https://animeschedule.net/api/v3/`), such as a relay; posters are then read from its `img/` path |

The first start writes `config.yaml` with a new API key. Set `SONOKO_SECRET_KEY` to 32 or more random characters
(`openssl rand -base64 32`): Sonoko seals the passwords and API keys it stores with it. Without it, Sonoko makes
`secret.key` next to the database and warns, since a key next to the database protects little.

## API

Send the key from `config.yaml` as `X-Api-Key` (or `?apikey=`).

| Route | Returns |
| --- | --- |
| `GET /ping` | `{"status":"OK"}`, no key needed |
| `GET /api/v3/system/status` | Version, database and schema version, the Shoko connection (reachable, version, event feed, companion plugin, AniDB pauses, mirror progress) and mirror row counts |
| `GET /api/v3/health` | Sonarr-style findings: Shoko unreachable, event feed down, plugin missing or incompatible, AniDB paused, sync failed |
| `GET /api/v3/shoko/folder` | Shoko's managed folders with their drop source / destination flags |
| `GET /api/v3/series`, `GET /api/v3/series/{id}` | Franchises as Sonarr series; entries are its seasons |
| `POST /api/v3/series` | Add the franchise around an anime: `{"aid": 1234, "monitorNewEntries": "all"}` (`all`, `main_only` or `none`) |
| `PUT /api/v3/series/{id}` (or `PUT /api/v3/series` with the id in the body), `DELETE /api/v3/series/{id}` | Monitoring, title override, sort direction, season monitoring, tags; remove (files are never touched) |
| `PUT /api/v3/series/{id}/season`, `PUT`/`DELETE /api/v3/series/editor` | One entry's monitoring; monitoring, tags or removal for several franchises |
| `POST /api/v3/command`, `GET /api/v3/command`, `DELETE /api/v3/command/{id}` | Queue a job: `{"name": "RefreshSeries", "seriesId": 1}`, or a task's name (`ShokoFullResync`, `Housekeeping`, `Backup`, `RefreshIndexers`, `CheckHealth`); list; cancel a queued one |
| `GET /api/v3/system/task`, `PUT /api/v3/system/task/{id}` | Scheduled tasks; `{"interval": 60, "enabled": true}` changes one |
| `GET /api/v3/system/backup`, `DELETE /api/v3/system/backup/{id}`, `GET /backup/{kind}/{file}` | Database backups (the download needs the session cookie) |
| `GET`/`PUT /api/v3/config/shoko`, `POST /api/v3/config/shoko/test` | The Shoko connection; secrets read as `********` |
| `GET`/`PUT /api/v3/config/prowlarr`, `POST /api/v3/config/prowlarr/test`, `GET /api/v3/indexer`, `PUT /api/v3/indexer/{id}` | Prowlarr, its indexers (read-only), and Sonoko's settings for each |
| `/api/v3/downloadclient` (+ `/schema`, `/test`, `/testall`, `/bulk`) | SABnzbd and qBittorrent, in Sonarr's shape; tested before saving unless `?forceSave=true` |
| `/api/v3/pathmap` | Path maps `{service, downloadClientId, remotePath, localPath}`, checked with real paths before saving |
| `/api/v3/qualitydefinition`, `/api/v3/qualityprofile`, `/api/v3/customformat`, `/api/v3/releaseprofile`, `/api/v3/delayprofile` | Sonarr's profile and custom format routes, schemas included |
| `POST /api/v3/config/sonarr/import` | `{"url": "http://sonarr:8989", "apiKey": "…"}`: copies Sonarr's tags, profiles, custom formats and clients |
| `GET /api/v3/series/lookup?term=`, `GET /api/v3/series/preview?aid=` | Find anime (the mirror, then AniDB through Shoko); the layout an anime would get |
| `POST /api/v3/series/{id}/recompute` | Recompute a franchise now |
| `GET`/`POST /api/v3/series/{id}/override`, `DELETE /api/v3/override/{id}` | Layout overrides: `{"aid": 12, "action": {"hide": {}}}`, `order`, `main_line`, `merge_display`, `pin`, `detach`, `cut_edge`, `title` |
| `GET /api/v3/episode?seriesId=`, `PUT /api/v3/episode/monitor` | Episodes with absolute numbers and status; monitor or unmonitor some |

## Build and test

The web UI is built first and then embedded in the binary (a binary built without it serves a small read-only page):

```bash
cd ui && yarn install --frozen-lockfile && yarn build && cd ..
cargo build --release -p sonoko
cargo test --workspace
```

To work on the UI, run Sonoko and then the UI's dev server, which proxies to it (`SONOKO_URL`, default
`http://localhost:8995`), and open `http://localhost:8996`:

```bash
cd ui && yarn start
```

`SONOKO_UI_DIR=ui/dist` makes a running binary serve a fresh `yarn build` without rebuilding it.

Where the app differs from the bible's Shoko section, and why, is in [app-notes.md](app-notes.md).

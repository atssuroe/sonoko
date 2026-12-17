# Sonoko

Sonoko is a lightweight companion to [Shoko Server](https://github.com/ShokoAnime/ShokoServer) that will give you
Sonarr's web interface for the anime Shoko manages, shaped the AniDB way. Each AniDB anime is one season-style
panel, and AniDB relations chain the panels into a **franchise** ordered by air date. Sonoko shows what is missing,
finds the right release through Prowlarr, sends it to SABnzbd or qBittorrent, drops the finished file into the
folder Shoko expects and waits for Shoko to confirm it.

The full design is in [docs/design-bible.md](docs/design-bible.md).

## Status

| Part | State |
| --- | --- |
| **Shoko companion plugin** (`plugin/`) | **v0.1.0: built and tested**, and run inside a real Shoko Server 6.0.1 (anime from Shoko's cache; no AniDB access) |
| Sonoko app: M0, Shoko mirror (`crates/`) | **Done**: mirrors Shoko's AniDB data, files and folders into SQLite and follows Shoko's live events (fixture-tested, and run against a real Shoko Server 6.0.1) |
| Sonoko app: M1, franchise engine and view | **Done**: groups the mirror into franchises, serves them as Sonarr-shaped series, and has a read-only view (fixture-tested) |
| Sonoko app: Sonarr UI port (`ui/`) | **Done**: Sonarr's web UI for the franchise library, franchise pages, the layout editor and adding franchises ([milestones](docs/milestones.md)) |
| Sonoko app: M2, settings, profiles and jobs | **Done**: Shoko, Prowlarr, download clients and path maps set in the app (secrets sealed), quality and release profiles, custom formats, the Sonarr import, and the job queue with scheduled tasks and backups (fixture-tested; no live services yet) |
| Sonoko app: M3, search and decisions | **Done**: Sonarr's release parser ported (all of its applicable test cases pass) with an anime layer, mapping to AniDB episodes, the ten decision checks, and automatic and interactive search through Prowlarr |
| Sonoko app: M4, downloads and the hand-off | **Done**: grabs to SABnzbd and qBittorrent, the queue with failure handling, the hand-off into a Shoko managed folder, verification as Shoko identifies the file, history, blocklist and duplicates (tested against real qBittorrent, SABnzbd and Shoko Server 6.0.1; AniDB identification itself not tried) |
| Sonoko app: after M4 | **Done**: RSS sync and re-search on delete (both off by default), choosing files inside multi-file torrents, mapping unknown queue items by hand |
| Sonoko app: v0.1.0 | **Released**: Docker image (amd64, arm64), static Linux binaries and the plugin package; see [CHANGELOG.md](CHANGELOG.md) |
| Sonoko app: Connect | **Done**: webhook (Sonarr's payload plus AniDB and Shoko IDs) and Discord notifications for grabs, verified and unrecognized files, failed downloads and health issues |

## Sonoko app

The Rust server keeps a copy of what Shoko knows: every AniDB anime Shoko has cached (owned or not) with titles,
relations and episodes, every file with its locations and the episodes it holds, and Shoko's managed folders. It
makes the copy on first start (resuming page by page if interrupted), then follows Shoko's SignalR events, and
re-syncs files after every reconnect and everything once a day.

From that copy it builds **franchises**: every collected anime joins one, grouped along AniDB's sequel, prequel and
side-story relations and ordered by air date, with the main line numbered as seasons. Related anime Shoko has not
cached yet are asked for through the companion plugin. Open `http://localhost:8995/`, make the account the first
visit asks for, and sign in for Sonarr's interface: the library, each franchise with its entries as season panels, and Add
New, which previews the franchise an anime would join before adding it.

### Install

With Docker (images for amd64 and arm64 on GitHub's registry).

**Which folders Sonoko needs.** Sonoko has no folder names of its own: it learns every path from the other services.
It needs to see two kinds of folder:

- **Where your download client puts finished downloads.** SABnzbd and qBittorrent report each finished download's
  path, and Sonoko reads the video files from there.
- **Shoko's drop source** (a managed folder with "Drop Source" set in Shoko). Sonoko puts each finished download
  into a new subfolder of it, and Shoko takes it from there: it hashes and identifies the file, and moves it into your
  library if you set that up. Sonoko never writes anywhere else.

Sonoko looks for them under **the paths Shoko and the client report**, so the simplest setup mounts them at the same
paths in every container. And keep them **on one mount**: a torrent is hardlinked into the drop source so it can keep
seeding, and a hardlink only works within one mount (otherwise Sonoko copies the file, which takes twice the space).

A layout that works, with everything under one host folder, `/mnt/data`:

```text
/mnt/data
├── downloads
│   ├── torrents      qBittorrent's save path (its "sonoko" category)
│   └── usenet        SABnzbd's completed folder
└── anime
    ├── drop          Shoko managed folder: Drop Source
    └── library       Shoko managed folder: Drop Destination (your collection)
```

Mount `/mnt/data` at `/data` in **all** of them, and set the paths inside each app as they look in its container
(`/data/downloads/torrents`, `/data/anime/drop`, …):

```yaml
services:
  sonoko:
    image: ghcr.io/atssuroe/sonoko:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=Europe/London
      - SONOKO_SECRET_KEY=<32 or more random characters: openssl rand -base64 32>
    volumes:
      - ./sonoko:/config
      - /mnt/data:/data
    ports:
      - 8995:8995
    restart: unless-stopped

  shoko:
    image: ghcr.io/shokoanime/server:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=Europe/London
    volumes:
      - ./shoko:/home/shoko/.shoko
      - /mnt/data:/data           # managed folders: /data/anime/drop, /data/anime/library
    ports:
      - 8111:8111
    restart: unless-stopped

  qbittorrent:
    image: lscr.io/linuxserver/qbittorrent:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=Europe/London
    volumes:
      - ./qbittorrent:/config
      - /mnt/data:/data           # save path: /data/downloads/torrents
    ports:
      - 8080:8080
    restart: unless-stopped
```

(SABnzbd the same way, with its completed folder at `/data/downloads/usenet`.) Then, in Sonoko, point **Settings >
Shoko** at `http://shoko:8111` and add the client under **Settings > Download Clients** with the host `qbittorrent`.

**If the paths cannot match** (Shoko already runs elsewhere, say, with its folders under `/share/Anime`), mount them
anywhere in Sonoko and add a path map, "the path it reports" → "where Sonoko sees it", such as `/share/Anime/` →
`/data/anime/`: Shoko's under **Settings > Shoko**, a download client's under **Settings > Download Clients >
Remote Path Mappings**.
Sonoko checks each map with a real file when you save it, and its health page says when a folder cannot be reached.

Sonoko runs as `PUID:PGID` (never root), and that user needs to read the downloads and write in the drop source. It
keeps its database, `config.yaml` and backups in `/config`.

Without Docker, each [release](../../releases) has a static Linux binary (x86_64 and aarch64): unpack it and run
`./sonoko --config-dir ./config`. Or build it:

```bash
cd ui && yarn install --frozen-lockfile && yarn build && cd ..
cargo run --release -p sonoko -- --config-dir ./config
```

The first start writes `config/config.yaml` with a new API key. Open the web UI, make your account, and point Sonoko at Shoko
under **Settings > Shoko** (or set the `SONOKO_SHOKO_*` variables, which are saved into the database at every start).
Set `SONOKO_SECRET_KEY` to 32 or more random characters (`openssl rand -base64 32`): Sonoko seals the passwords and
API keys it stores with it. Without it, Sonoko makes `config/secret.key` and warns, since a key next to the database
protects little.

| Variable | Overrides |
| --- | --- |
| `SONOKO_CONFIG_DIR` | The config folder (default `/config` if it exists, else `./config`) |
| `SONOKO_PORT`, `SONOKO_BIND_ADDRESS`, `SONOKO_URL_BASE` | Where Sonoko listens |
| `SONOKO_LOG_LEVEL`, `SONOKO_LOG_FORMAT` | `info`, `debug`, …; `text` or `json` |
| `SONOKO_SECRET_KEY` | The key that seals stored secrets (at least 32 characters) |
| `SONOKO_SHOKO_URL`, `SONOKO_SHOKO_API_KEY`, `SONOKO_SHOKO_USERNAME`, `SONOKO_SHOKO_PASSWORD`, `SONOKO_SHOKO_DEVICE` | The Shoko connection, saved into the database at start |
| `SONOKO_UI_DIR` | Serve the web UI from this folder instead of the copy built into the binary |

Install the companion plugin in Shoko too, so Shoko fetches the related anime franchises need.

### API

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

### Build and test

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

Where the app differs from the bible's Shoko section, and why, is in [docs/app-notes.md](docs/app-notes.md).

## Shoko companion plugin

`Shoko.Plugin.Sonoko` makes sure Shoko already holds the AniDB data of every anime next to what you import. When a
series is added, or Shoko refreshes an anime in your collection from AniDB, the plugin walks that anime's AniDB
relations. It follows only the franchise relations (sequel, prequel, side story, parent story, summary, full story,
plus alternative version if you turn it on) and asks Shoko's own AniDB queue to fetch the related anime Shoko lacks.
It never follows "Other", "Same setting", "Alternative setting" or "Character". Without that filter, Shoko's built-in
**Always download related anime** pulls in whole loosely related universes.

### Install

Requires Shoko Server 6.0 or later.

1. In Shoko's Web UI, open **Settings > Plugins**, add a repository with this URL, and install **Sonoko** from it:

   ```text
   https://raw.githubusercontent.com/atssuroe/sonoko/main/plugin/repository.json
   ```

   Shoko downloads the plugin from this project's releases, checks its SHA-256, and offers updates as new releases
   come. Restart Shoko when it asks. (Or download `Sonoko-Plugin-…-any.zip` from a [release](../../releases),
   unzip it into a folder of its own under Shoko's `plugins` folder, and restart Shoko.)
2. In Shoko's settings, turn **Always download related anime** off.
3. Open **Settings → Plugins → Sonoko** in Shoko's Web UI. Check the settings, then optionally run
   **Fetch related anime for the whole collection** once so your existing library gets the same coverage.

Every decision appears in Shoko's log with the prefix `[Sonoko]`: one Information line per import, and every edge at
Debug.

### Settings

| Setting | Default | Effect |
| --- | --- | --- |
| Enabled | on | Walk imports and refreshes. `POST /fetch` keeps working when off. |
| Dry run | off | Log what would be fetched; queue nothing. |
| Relations to follow | sequel, prequel, side story, parent story, summary, full story | Alternative version is off by default |
| Chain depth | 5 (0–10) | Prequel/sequel hops from the imported anime |
| Side depth | 1 (0–3) | Side story / parent story / summary / full story hops |
| Stale after (days) | 30 | Refresh a related anime cached longer than this; never ask twice within it |
| Max requests per import | 40 | Stop queuing after this many from one import, with a warning |

### API for Sonoko

Under `/api/plugin/sonoko/v1`, authenticated with a Shoko API key in the `apikey` header. Read routes take any
user's key; `fetch`, `settings`, `recent` and `backfill` need an admin.

| Route | Returns |
| --- | --- |
| `GET /status` | Plugin version, `apiVersion` (1), settings, queue counts (requested / done in 24 h, pending, deferred), last backfill, AniDB suspension state, relation index size |
| `GET /franchise-graph?aid=<aid>[&sideDepth=n][&alternativeVersion=true]` | The filtered relation closure around `aid`: `nodes` (aid, type, title, titles, start/end dates as `2026-10-??`, episode counts, restricted, cached, Shoko series ID, pending) and typed `edges`, plus `links` (relations not followed, for cross-linking). Prequel/sequel chains are followed to the end. |
| `POST /fetch?aid=<aid>` | 202. Queues that anime (even if Shoko has never seen it) and its filtered neighbours |
| `GET /pending` | Requested anime not stored yet, oldest first |

Relation and anime types use snake case, as in Sonoko's schema (`side_story`, `tv_series`).

### Build

```bash
cd plugin
dotnet test Sonoko.Plugin.slnx
```

Packing the installable zip:

```bash
cd plugin && dotnet tool restore && cd src/Sonoko.Plugin
dotnet shoko-build --configuration Release --tag v0.1.0 --output ../../dist/Sonoko-{tag}-{runtime}.zip --url https://example.invalid/{tag}
```

`plugin/src/Sonoko.Plugin.Core` holds the walk, fetch planning, request ledger and graph builder, with no Shoko
types and no I/O, so most of the logic is tested without a server. `plugin/src/Sonoko.Plugin` connects them to Shoko.
[docs/plugin-notes.md](docs/plugin-notes.md) records where the build differs from the design bible, and why.

## License

GPL-3.0. Sonoko ports code and test data from Sonarr, which makes it a derivative work. The web UI in `ui/` is
Sonarr's front end (copyright Mark McDowall, Keivan Beigi, Taloth Saldono and Sonarr contributors), changed for
Sonoko; `ui/UPSTREAM.md` records the upstream commit and what changed.

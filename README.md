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
| **Shoko companion plugin** (`plugin/`) | **v0.1.0: built and tested** (fake Shoko only; not yet tried on a live server) |
| Sonoko app (Rust backend + ported Sonarr UI) | Not started. Next: milestone M0/M1 (Shoko mirror and franchise view) |

## Shoko companion plugin

`Shoko.Plugin.Sonoko` makes sure Shoko already holds the AniDB data of every anime next to what you import. When a
series is added, or Shoko refreshes an anime in your collection from AniDB, the plugin walks that anime's AniDB
relations. It follows only the franchise relations (sequel, prequel, side story, parent story, summary, full story,
plus alternative version if you turn it on) and asks Shoko's own AniDB queue to fetch the related anime Shoko lacks.
It never follows "Other", "Same setting", "Alternative setting" or "Character". Without that filter, Shoko's built-in
**Always download related anime** pulls in whole loosely related universes.

### Install

Requires Shoko Server 6.0 or later.

1. Download `Sonoko-…-any.zip` from the latest run of the [plugin workflow](../../actions/workflows/plugin.yml)
   (Artifacts), or build it yourself (below).
2. Unzip it into a folder of its own under Shoko's `plugins` folder, then restart Shoko.
3. In Shoko's settings, turn **Always download related anime** off.
4. Open **Settings → Plugins → Sonoko** in Shoko's Web UI. Check the settings, then optionally run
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

GPL-3.0. Sonoko will port code and test data from Sonarr, which makes it a derivative work.

# Plugin notes: how the plugin works, and where it differs from the bible

For developers. [The Shoko plugin](plugin.md) describes it for users.

Decisions made while building `Shoko.Plugin.Sonoko` v0.1.0 against `Shoko.Abstractions` 6.0.0, where the design
bible ("Shoko companion plugin" section) left room or Shoko's API differs from what it assumed.

## AniDB bans: the suspension service, not `BanOccurred`

The bible says to pause on `IAnidbService.BanOccurred` / `BanExpired`. In 6.0 those members (and
`IsAnidbHttpBanned`) are marked obsolete in favour of `ISuspensionService`, and the build treats warnings as errors.
The plugin reads `ISuspensionService.GetForSource(MetadataSource.AniDB)`, which covers bans, rate limits,
maintenance and the like. While any of these is active, new requests are recorded as **deferred** rather than handed
to Shoko. When `SuspensionChanged` reports the end of the suspension, or Shoko restarts without one, the deferred
requests are handed over.

## Walks continue when a requested anime arrives

Shoko only knows the relations of anime it has cached, so a walk from an import stops at the first uncached
neighbour. Each request therefore stores the hop counts it was reached with. When Shoko stores that anime
(`SeriesAdded` for the AniDB anime), the walk carries on from it with the remaining budget. A five-season chain is
fetched one season at a time, and `chain_depth` still counts from the imported anime, so arrivals cannot cascade
across a universe.

## Relations both ways

AniDB data can be one-sided. At start (after `ISystemService.Started`) the plugin reads the relations of every cached
AniDB anime into an in-memory index that holds each edge both ways. Shoko's events keep the index current. A walk
can then reach an anime through an edge that only the far anime records, and `franchise-graph` answers without
paging Shoko's relation table (under 200 ms on a synthetic 7,500-anime library in the tests).

## Walk rules in detail

- Prequel/sequel hops count against `chain_depth`. Side story, parent story, summary, full story and alternative
  version hops count against `side_depth`.
- A route with fewer side hops but more chain hops is walked as well, because it can reach anime the first route
  cannot. A side story that is also a later season's prequel gets its own side stories followed.
- Importing a side story walks up to its parent (one side hop), then along the parent's whole main line.
- The walk stops at 500 anime. `franchise-graph` uses 300 and reports `truncated`.

## Which events start a walk

| Event | Action |
| --- | --- |
| `SeriesAdded` for a Shoko series (an import) | Walk from its AniDB anime |
| `SeriesAdded` / `SeriesUpdated` (Added/Updated) for an AniDB anime the plugin requested | Mark the request done; continue the walk |
| The same for an AniDB anime in the collection | Walk again (a newly announced sequel appears this way) |
| Image-only updates, Shoko-series updates (user data) | Ignored |
| `SeriesRemoved` for an AniDB anime | Drop its relations from the index |

## Fetch decisions, in order

1. Requested within `stale_days` → "already requested" (as the bible's acceptance criterion words it).
2. Cached and refreshed within `stale_days` (or with no refresh time recorded) → "already cached".
3. Over `max_per_import` for this walk → skipped, with a warning.
4. Otherwise `ScheduleRefreshOfAnimeByID(aid, AnidbRefreshMethod.Default, prioritize: false)`. The plugin never
   passes `DownloadRelations` or `CreateShokoSeries`.

The ledger (`requests.json` in the plugin's data folder) keeps entries for `stale_days`. A request Shoko never
answered can then be made again.

## API choices

- Read routes (`status`, `franchise-graph`, `pending`) accept any user's API key. `fetch`, `settings`, `recent` and
  `backfill` need an admin, which Sonoko has anyway.
- `franchise-graph` follows the whole prequel/sequel chain, whatever `chain_depth` says (that limit is for fetching),
  and accepts `sideDepth` and `alternativeVersion` overrides so Sonoko can apply its own franchise policy. Besides
  the joining `edges`, it returns `links`, every other relation of the nodes, which Sonoko needs for "separate
  franchise, cross-linked".
- `GET /status` returns `apiVersion: 1`. Sonoko should check that number, not the plugin version.

## Checked on a real Shoko

The unit tests run against a fake Shoko built from the 6.0 interfaces. On a real Shoko 6.0.1 the plugin loaded, followed a
sequel Shoko lacked, saw it arrive (`SeriesAdded` for the AniDB anime) and went on from there. The `live` workflow repeats this on
every change; see [milestones](milestones.md#a-real-shoko-server).

Not checked: whether `AnidbRefreshMethod.Default` leaves out `DownloadRelations` on servers where "Always download related anime"
is on. The install guide tells users to turn that off either way.

## Distribution

Shoko 6 installs plugins from repositories: a JSON manifest at a URL, listing each plugin's releases and their
archives with a SHA-256. This project's manifest is `plugin/repository.json`, served at
`https://raw.githubusercontent.com/atssuroe/sonoko/main/plugin/repository.json`; the release workflow adds each
stable release to it (`scripts/plugin_repository.py`). Checked against a real Shoko 6.0.1: it added the repository,
listed the plugin, downloaded the v0.1.0 archive from the GitHub release, verified its checksum and, after a
restart, loaded it. (The bible's open question 7, "ship the plugin from the same repository or through Shoko's
plugin repository", is answered both ways: from this repository, and in a form Shoko's community repository could
list.)

Sonoko also serves the plugin as a repository of its own: `GET /plugin/repository.json` and `GET /plugin/<archive>`,
open without the API key (`crates/sonoko-api/src/plugin.rs`). The Docker image builds the plugin in a .NET SDK stage
and ships the archive in `/usr/share/sonoko/plugin` (`SONOKO_PLUGIN_DIR`); archives dropped into `plugin` in the
config folder are served too. The manifest is built per request with the checksum and sizes of the archives found.
Shoko downloads an archive from the address the manifest names as it is (`PluginPackageManager` passes it to
`HttpClient` unresolved), so the addresses are absolute, built from the request's `Host` (or `X-Forwarded-Host` and
`X-Forwarded-Proto`) and the URL base. A manifest fetched over http may name http archives; over https, Shoko refuses
http ones, which is why the forwarded scheme is followed.

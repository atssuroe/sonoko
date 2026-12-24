<p align="center">
  <img src="docs/assets/banner.jpg" alt="Sonoko: Sonarr's interface for the anime Shoko manages, organised into franchises the AniDB way" width="100%">
</p>

<p align="center">
  <a href="https://github.com/atssuroe/sonoko/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/atssuroe/sonoko?label=release&color=f4c34f"></a>
  <a href="https://github.com/atssuroe/sonoko/pkgs/container/sonoko"><img alt="Docker image" src="https://img.shields.io/badge/docker-ghcr.io%2Fatssuroe%2Fsonoko-2b3150?logo=docker&logoColor=white"></a>
  <a href="https://github.com/atssuroe/sonoko/actions/workflows/app.yml"><img alt="Tests" src="https://img.shields.io/github/actions/workflow/status/atssuroe/sonoko/app.yml?branch=main&label=tests"></a>
  <a href="https://github.com/atssuroe/sonoko/actions/workflows/live.yml"><img alt="Live tests" src="https://img.shields.io/github/actions/workflow/status/atssuroe/sonoko/live.yml?branch=main&label=live%20tests"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-f7a8c4"></a>
</p>

**Sonoko** gives you Sonarr's web interface for the anime that
[Shoko Server](https://github.com/ShokoAnime/ShokoServer) manages. Instead of forcing anime into TVDB-style seasons, it
groups anime the way AniDB relates them: a series, its sequels, movies, OVAs and side stories become one
**franchise**, in air-date order. Sonoko shows which episodes you are missing, finds releases through Prowlarr and
Anime Tosho, sends them to qBittorrent or SABnzbd, and hands the finished files to Shoko, which identifies and files
them. A small companion plugin for Shoko makes sure the related anime are there to see, and Sonoko serves that plugin
to Shoko itself.

**Keywords:** anime · Shoko · AniDB · Sonarr · Prowlarr · Anime Tosho · qBittorrent · SABnzbd · self-hosted ·
media automation · Docker · Rust

## What it does

Shoko is good at knowing what you have: it hashes your files, identifies them against AniDB and organises your
collection. It does not go looking for what you lack. Sonarr does, but it thinks in TVDB seasons, which fit anime
badly: sequels with their own AniDB entries, split cours, recaps, movies that sit between seasons.

Sonoko joins the two. It reads your collection from Shoko (it never scans your files itself), builds franchises from
AniDB's relations, and shows each one as a Sonarr series page whose "seasons" are the franchise's entries. From there
it works like Sonarr: monitor what you want, search by hand or let it search for you, pick the best release by your
quality profile and custom formats, and download it. When the download finishes, Sonoko puts the file into Shoko's
drop folder and waits until Shoko has recognised it before counting the episode as done.

```mermaid
flowchart LR
  P[Prowlarr] -->|releases| S((Sonoko))
  T[Anime Tosho] -->|releases by AniDB ID| S
  S -->|grab| D[qBittorrent or SABnzbd]
  D -->|finished file| F[Shoko's drop folder]
  F --> K[Shoko identifies it]
  K -->|recognised| S
  S -->|serves the plugin| K
```

## Features

**Your library, as franchises**

- Every anime in Shoko joins a franchise built from AniDB's sequel, prequel, side story, parent story, summary and
  full story relations. Loose links ("same setting", "character") are left out, so a franchise stays one story.
- Entries are listed by air date, with no invented season numbers. Movies split into parts are shown whole and by
  part.
- Change a franchise's layout when you disagree with it. **Add New** previews the franchise an anime would join before
  you add it.
- Per franchise and per entry: what you have, what is downloading and what is missing, straight from Shoko's data.

**Finding releases**

- **Prowlarr** for your indexers, torrent and usenet, with per-indexer RSS, automatic and interactive search switches,
  as in Sonarr.
- **Anime Tosho by AniDB ID** (optional, no account needed): looks up wanted episodes by their AniDB anime and episode
  IDs, so releases are matched exactly, whatever they are called. Works without Prowlarr too.
- **Interactive search** shows every release with the reasons it was accepted or rejected; grab any of them.
- **Automatic search**: RSS sync for new releases, a daily Missing Episode Search you can switch on, re-searching
  when a file is deleted, and **Search All Missing** on the Series page, which works through every monitored missing episode at a pace you set, so indexers with request
  limits are not flooded.
- A release-name parser built for anime naming (absolute numbers, fansub groups, batches, CRCs), with search queries
  that follow the franchise's own titles.

**Choosing the right release**

- Sonarr's quality definitions, quality profiles, custom formats, release profiles and delay profiles.
- **Audio language rule**, per franchise or for the whole library: any audio, English audio required (dub or dual
  audio), or Japanese audio (no English-only dubs). It reads dub terms and a list of dub groups from release names,
  can check a release's real audio tracks through Anime Tosho's MediaInfo before grabbing, learns dub groups from the
  files you already have, and checks the audio of every file in your library against the rule.
- Blocklist, duplicate detection, and upgrades within your profile's cutoff.

**Downloading and the hand-off to Shoko**

- qBittorrent and SABnzbd, with a category just for Sonoko.
- Finished torrents are **hardlinked** into Shoko's drop folder so they keep seeding, or **moved** and removed from
  the client if you prefer (Settings > Download Clients). Usenet downloads are moved.
- Picks the right files out of multi-file torrents and batches; you can choose them by hand.
- **Library clean-up**: Activity > Wrong Audio lists files whose audio breaks their franchise's rule, and Activity >
  Duplicates the episodes held in more than one file. Keep, delete, or move a file into a folder you mount (such as
  `/wronglanguage` or `/duplicates`) to check it before deciding; Sonoko can do the moving by itself. A hardlink of a
  torrent still seeding is only unlinked from the library, and the download shows as orphaned in the queue.
- Downloads Sonoko did not start can be matched to an episode by hand from the queue.
- An episode only counts as done once Shoko has hashed and recognised the file. Path maps translate folders when your
  containers see them under different paths.

**Running it**

- Queue, history, blocklist and health pages, and System > Tasks with scheduled jobs you can run or switch off.
- Notifications by webhook or Discord, in Sonarr's payload format.
- **Import from Sonarr**: tags, quality definitions, custom formats, profiles and download clients, from a running
  Sonarr or a Sonarr backup file.
- Database backups, with restore from the app.
- Sign-in with a user and password, an API key for scripts, URL base support for reverse proxies.
- **Serves the Shoko plugin**: the Docker image carries the plugin of its own version, and Shoko installs and updates
  it from Sonoko.
- One small static binary (the web UI is built in) in a Docker image for amd64 and arm64.

## Requirements

| What | Needed for | Notes |
| --- | --- | --- |
| **Shoko Server 6.0** or later | Everything | Sonoko reads your collection from Shoko and hands files to it. Shoko needs a managed folder marked **Drop Source**. |
| **Docker** (amd64 or arm64), or Linux | Running Sonoko | Static Linux binaries for x86_64 and aarch64 are on each release. |
| **Prowlarr** and/or **Anime Tosho** | Finding releases | Anime Tosho needs nothing but network access to `feed.animetosho.net`. |
| **qBittorrent** or **SABnzbd** | Downloading | Tested with qBittorrent 4.6 and 5.3, SABnzbd 4.2 and 5.2. |
| **Shared folders** | The hand-off | Sonoko must see the download client's finished downloads and Shoko's drop folder. Keep them on one drive for hardlinks. |

The companion plugin is strongly recommended: without it Sonoko asks Shoko for relations one anime at a time, so
franchises fill in more slowly. The audio track checks need Anime Tosho; learning dub groups needs Shoko to have read
your files' media info.

## Getting it working

### 1. Plan your folders

Sonoko has no folders of its own to configure: it learns paths from Shoko and the download client. It has to see two
of them: where the **download client saves finished downloads**, and Shoko's **drop folder**. The simplest setup mounts
one host folder at the same path in Sonoko, Shoko and the download client, with downloads and anime side by side on
one drive:

```text
/mnt/data
├── downloads     where qBittorrent or SABnzbd saves
└── anime
    ├── drop      Shoko managed folder: Drop Source
    └── library   Shoko managed folder: Drop Destination (your collection)
```

If the paths differ between your containers, Sonoko translates them with path maps
([docs/install.md](docs/install.md) explains them).

### 2. Run Sonoko

With Docker Compose, ideally on the same Docker network as Shoko:

```yaml
services:
  sonoko:
    image: ghcr.io/atssuroe/sonoko:latest
    environment:
      - PUID=1000
      - PGID=1000
      - TZ=Europe/London
      - SONOKO_SECRET_KEY=change-me   # 32+ random characters: openssl rand -base64 32
    volumes:
      - ./sonoko:/config              # Sonoko's database and settings
      - /mnt/data:/data               # your downloads and Shoko's folders
      # Optional: folders files leave the library into for checking (Settings > Download Clients)
      # - /mnt/data/check/wronglanguage:/wronglanguage
      # - /mnt/data/check/duplicates:/duplicates
    ports:
      - 8995:8995
    restart: unless-stopped
```

`SONOKO_SECRET_KEY` seals the passwords and API keys Sonoko stores; keep it with your other secrets.
[docs/install.md](docs/install.md) has a full Compose file with Shoko and qBittorrent, and running without Docker.

### 3. Create your account and connect Shoko

1. Open `http://<your-server>:8995` and create your account.
2. **Settings > Shoko:** enter Shoko's address (such as `http://shoko:8111`) and an API key made in Shoko, or a Shoko
   admin user and password. Press **Test**, then **Save**. Sonoko copies what Shoko knows and builds your franchises,
   which takes a minute or two on a large collection.

### 4. Install the plugin in Shoko, from Sonoko

1. In Sonoko's **Settings > Shoko**, copy the address under **Plugin Repository**. It looks like
   `http://<sonoko>:8995/plugin/repository.json`. Use the address Shoko reaches Sonoko at: when both run on one
   Docker network, that is `http://sonoko:8995/plugin/repository.json`, not `localhost`.
2. In Shoko's Web UI, open **Settings > Plugins**, add a plugin repository with that address, and install **Sonoko**
   from it. Restart Shoko when it asks.
3. In Shoko's AniDB settings, turn off **Always download related anime**. The plugin fetches only the related anime
   that belong to a franchise, rather than whole loosely related universes.
4. Back in Sonoko, **Settings > Shoko > Status** shows the **Companion Plugin** version once Shoko has loaded it.

When you update Sonoko, Shoko offers the matching plugin update. Running without Docker, put a
`Sonoko-Plugin-v<version>-any.zip` from a [release](https://github.com/atssuroe/sonoko/releases) into the `plugin`
folder of Sonoko's config folder first. (Shoko can also install the plugin from this GitHub repository:
`https://raw.githubusercontent.com/atssuroe/sonoko/main/plugin/repository.json`.)

### 5. Add your indexers

- **Prowlarr:** in **Settings > Indexers**, enter Prowlarr's address and API key. Sonoko lists Prowlarr's indexers;
  choose which ones are used for RSS, automatic search and interactive search.
- **Anime Tosho:** in **Settings > Indexers > Options**, turn on **Search Anime Tosho by AniDB ID**, and choose
  whether it may be used for automatic search.

### 6. Add a download client

In **Settings > Download Clients**, add qBittorrent or SABnzbd with a category just for Sonoko (`sonoko`), and press
**Test**. Under the hand-off options, choose whether torrents are hardlinked (keep seeding) or moved. If the client
sees folders under other paths than Sonoko does, add a path map there.

### 7. Optional settings

- **Import from Sonarr** (Settings > General) brings over your profiles, custom formats and download clients.
- **Audio Language** (Settings > Indexers > Options) sets the library's audio rule; a franchise's **Edit** window can
  override it.
- **Notifications** (Settings > Connect): a webhook or Discord.
- **Library Clean-up** (Settings > Download Clients): the wrong-audio and duplicates folders, and whether files move
  there automatically. Keep them on the same drive as your library so a move is a rename, not a copy.
- **Missing Episode Search** (System > Tasks): tick **Enabled** to search for monitored missing episodes once a day,
  oldest-searched first. It is off by default.

### 8. Start downloading

Open a franchise, monitor the entries you want, and press **Search Monitored**, or use **Search All Missing** on the
Series page to work through the whole library. Grabs show in **Activity > Queue**, and move to History once Shoko has
recognised the file.

## Documentation

- [Install in detail](docs/install.md): folders, path maps, a full Docker Compose file, running without Docker
- [Reference](docs/reference.md): how it works, environment variables, the API, building from source
- [The Shoko plugin](docs/plugin.md): what it fetches, its settings and API
- [Changelog](CHANGELOG.md) · [Design](docs/design-bible.md) · [Milestones](docs/milestones.md)

## Status

Sonoko is young (0.1.x) and changes quickly; the [changelog](CHANGELOG.md) lists every release. CI tests it against
real Shoko Server 6.0.1, qBittorrent 4.6 and 5.3, SABnzbd 4.2 and 5.2, Prowlarr 3.1, Sonarr 4.0 and Anime Tosho.
Shoko 5 is not supported. Please report problems in [Issues](https://github.com/atssuroe/sonoko/issues).

## License

GPL-3.0. Sonoko ports code and test data from Sonarr, which makes it a derivative work. The web UI in `ui/` is
Sonarr's front end (copyright Mark McDowall, Keivan Beigi, Taloth Saldono and Sonarr contributors), changed for
Sonoko; `ui/UPSTREAM.md` records the upstream commit and what changed. Sonoko is not affiliated with Sonarr, Shoko or
AniDB.

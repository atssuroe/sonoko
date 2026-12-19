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

**Sonoko** gives you Sonarr's familiar web interface for the anime that
[Shoko Server](https://github.com/ShokoAnime/ShokoServer) manages. Instead of forcing anime into TVDB-style seasons, it
groups anime the way AniDB relates them: a series, its sequels, movies and side stories become one **franchise**,
ordered by air date. Sonoko shows what you are missing, finds releases through Prowlarr, sends them to qBittorrent or
SABnzbd, and hands the finished files to Shoko, which identifies and files them. A small companion plugin for Shoko
makes sure the related anime are there to see.

**Keywords:** anime · Shoko · AniDB · Sonarr · Prowlarr · qBittorrent · SABnzbd · self-hosted · media automation ·
Docker · Rust

## What it does

- 📚 **Your anime, as franchises.** Every anime you collect joins a franchise built from AniDB's relations: the main
  series as seasons, with movies, OVAs and side stories alongside. You can change a layout when you disagree with it.
- 🔎 **Shows what is missing.** Which episodes you have, are downloading or still lack, per franchise, from what Shoko
  already knows. Nothing is scanned twice: Shoko stays in charge of your files.
- ⬇️ **Finds and downloads.** Search by hand, or let Sonoko search for you through Prowlarr's indexers, and Anime
  Tosho by AniDB episode ID if you turn it on. A release parser built for anime names, quality profiles and custom
  formats pick the best release, as in Sonarr.
- 🤝 **Hands off to Shoko.** Finished downloads go into Shoko's drop folder (torrents are hardlinked, so they keep
  seeding), and an episode only counts as done once Shoko has recognised the file.
- 🔔 **Keeps you posted.** Queue, history and health pages, plus webhook and Discord notifications.
- ↪️ **Easy to move from Sonarr.** Import your Sonarr profiles, custom formats and download clients in one step.

```mermaid
flowchart LR
  P[Prowlarr] -->|releases| S((Sonoko))
  S -->|grab| D[qBittorrent or SABnzbd]
  D -->|finished file| F[Shoko's drop folder]
  F --> K[Shoko identifies it]
  K -->|recognised| S
```

## Install

You need **Shoko Server 6.0** or later. For downloading, you also need Prowlarr and a download client (qBittorrent or
SABnzbd).

### 1. Add the plugin to Shoko

In Shoko's Web UI, open **Settings > Plugins**, add a plugin repository with this URL, and install **Sonoko** from it:

```text
https://raw.githubusercontent.com/atssuroe/sonoko/main/plugin/repository.json
```

Or let Sonoko serve the plugin itself, so Shoko never has to reach GitHub: once Sonoko runs (step 2), add
`http://<sonoko's address>:8995/plugin/repository.json` instead. **Settings > Shoko** in Sonoko shows the address under
**Plugin Repository**; use the name Shoko knows Sonoko by (such as `http://sonoko:8995` when both are on one Docker
network). The Docker image carries the plugin of its own version, so updating Sonoko offers Shoko the matching plugin
update. Without Docker, put a `Sonoko-Plugin-v<version>-any.zip` from a release into the `plugin` folder of Sonoko's
config folder.

Restart Shoko when it asks. Then turn off **Always download related anime** in Shoko's AniDB settings: the plugin
fetches only the related anime that belong to a franchise, rather than whole loosely related universes. Shoko offers
plugin updates as new releases come out.

### 2. Run Sonoko

With Docker Compose:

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
      - /mnt/data:/data               # your downloads and Shoko's folders (see below)
    ports:
      - 8995:8995
    restart: unless-stopped
```

**About `/data`:** Sonoko needs to see two folders: where your **download client saves finished downloads**, and
Shoko's **drop folder** (the managed folder marked "Drop Source" in Shoko). The simplest setup mounts the same host
folder at the same path in Sonoko, Shoko and the download client, with downloads and anime side by side:

```text
/mnt/data
├── downloads     where qBittorrent or SABnzbd saves
└── anime
    ├── drop      Shoko: Drop Source
    └── library   Shoko: Drop Destination (your collection)
```

If the paths differ between your containers, Sonoko can translate them (path maps).
[docs/install.md](docs/install.md) has a full example with Shoko and qBittorrent, explains path maps, and covers running
Sonoko without Docker (static binaries for x86_64 and aarch64 are on each release).

### 3. Set it up

1. Open `http://<your-server>:8995` and create your account.
2. **Settings > Shoko:** your Shoko address and an API key (or a user and password). Sonoko copies what Shoko knows
   and builds your franchises, which takes a minute on a large collection.
3. **Settings > Indexers:** your Prowlarr address and API key. Optionally, under Options, turn on **Search Anime
   Tosho by AniDB ID** (no account or key needed; it works without Prowlarr too).
4. **Settings > Download Clients:** add qBittorrent or SABnzbd, with a category just for Sonoko (`sonoko`).
5. Optional: **Settings > General > Import from Sonarr** brings over your profiles and custom formats.

Then open a franchise and press **Search Monitored**.

## Documentation

- [Install in detail](docs/install.md): folders, path maps, a full Docker Compose file, running without Docker
- [Reference](docs/reference.md): how it works, environment variables, the API, building from source
- [The Shoko plugin](docs/plugin.md): what it fetches, its settings and API
- [Changelog](CHANGELOG.md) · [Design](docs/design-bible.md) · [Milestones](docs/milestones.md)

## Status

0.1.0 is the first release. CI tests it against real Shoko Server 6.0.1, qBittorrent 4.6 and 5.3, SABnzbd 4.2 and 5.2,
Prowlarr 3.1 and Sonarr 4.0. Not yet tested: AniDB identifying files on a live server (the tests never contact
AniDB), and Shoko 5. Please report problems in [Issues](https://github.com/atssuroe/sonoko/issues).

## License

GPL-3.0. Sonoko ports code and test data from Sonarr, which makes it a derivative work. The web UI in `ui/` is
Sonarr's front end (copyright Mark McDowall, Keivan Beigi, Taloth Saldono and Sonarr contributors), changed for
Sonoko; `ui/UPSTREAM.md` records the upstream commit and what changed. Sonoko is not affiliated with Sonarr, Shoko or
AniDB.

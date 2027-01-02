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

**Sonoko** finds and downloads anime for your [Shoko Server](https://github.com/ShokoAnime/ShokoServer) library. It looks
and works like Sonarr, but it is organised the way anime is: by franchise, not by invented season numbers.

Shoko knows what you have. Sonoko notices what you don't, picks the right release in the audio you want, downloads it,
and hands it to Shoko. If you watch in Jellyfin, it also looks after your artwork and collections there.

**[Quick start](#quick-start)** · **[Documentation](docs/README.md)** · **[Changelog](CHANGELOG.md)** ·
**[Report a problem](https://github.com/atssuroe/sonoko/issues)**

## See it in a minute

https://github.com/user-attachments/assets/26d9e7e4-0611-4028-84c9-b7accb011fbd

<p align="center"><sub>Press play for the 51-second overview.</sub></p>

## What Sonoko does

- [Franchises instead of seasons](#franchises-instead-of-seasons)
- [From missing to in your library](#from-missing-to-in-your-library)
- [The audio you want, when it is released](#the-audio-you-want-when-it-is-released)
- [Torrents that keep seeding](#torrents-that-keep-seeding)
- [A tidy library](#a-tidy-library)
- [Artwork and collections in Jellyfin](#artwork-and-collections-in-jellyfin)
- [Everything else](#everything-else)

### Franchises instead of seasons

<img src="docs/assets/slides/slide-1.gif" alt="Why seasons don't fit anime: sequels have their own titles, films come between seasons, and recaps are not new seasons. AniDB records how titles relate, and Sonoko uses that." width="100%">

A sequel often has its own name, a film can sit between two seasons, and a recap isn't "season 3".
[AniDB](https://anidb.net), the database Shoko uses, records how each anime relates to the others.

<img src="docs/assets/slides/slide-2.gif" alt="Related titles become one franchise: sequels, prequels and side stories are linked and put in release order, and titles that only share a setting are left out." width="100%">

Sonoko follows those links. A series, its sequels, films and side stories become one **franchise**, in the order they came
out. Anime that only share a setting or a character stay out.

- **Change what you disagree with.** Hide an entry, reorder it, split it off, pull one in, or rename the franchise. Your
  changes survive updates from AniDB.
- **Add New** shows which franchise an anime would join before you add it, and lists the season's anime, subbed or dubbed.
- **Shoko's groups** can follow your franchises, or lead them.

<img src="docs/assets/slides/slide-11.gif" alt="Franchise Audit: a side story in the wrong franchise is listed with the reason, and Move puts it where AniDB has it. Nothing moves until you say so, and files are never touched." width="100%">

**Franchise Audit** compares every franchise with AniDB's relations and lists what is out of place, and why. Move it back,
or keep it where you want it.

### From missing to in your library

<img src="docs/assets/slides/slide-3.gif" alt="Who does what: Shoko identifies and organises files, the Sonoko plugin inside Shoko fetches related anime from AniDB, and Sonoko tracks, finds, downloads and hands over." width="100%">

Each app keeps to its own job. Sonoko never renames your files or decides where they live: that stays Shoko's.

<img src="docs/assets/slides/slide-4.gif" alt="From missing episode to complete: Sonoko sees a missing episode, indexers return releases, Sonoko picks one, the download client fetches it, Shoko identifies it, and the episode is complete." width="100%">

- **Finds releases** through Prowlarr, your own torrent RSS feeds, and [Anime Tosho](https://animetosho.org) by exact AniDB
  number.
- **Picks with Sonarr's tools:** quality profiles, custom formats, release and delay profiles, and upgrades until your
  cutoff. It reads anime names properly: absolute numbers, fansub groups, batches, CRCs and `v2`s.
- **Works alone if you want it to:** new releases, a daily search for what's missing, and another search when a file is
  deleted. All off until you turn them on.
- **Counts an episode as done only when Shoko has identified the file.** Failed downloads are blocklisted and replaced.

<img src="docs/assets/slides/slide-12.gif" alt="See where the time goes: example figures for each step from an episode's release until Shoko has identified it." width="100%">

**Activity > Timings** shows how long each step took for your own recent episodes, and which settings add a wait.

### The audio you want, when it is released

<img src="docs/assets/slides/slide-5.gif" alt="Audio language preferences: any audio, English audio required, or Japanese audio, for the library or one franchise. Each release is checked before it is grabbed." width="100%">

Choose **any audio**, **English audio required** or **Japanese audio**, for the whole library or one franchise. Sonoko checks
release names, known dub groups and, through Anime Tosho, the release's real audio tracks before it grabs anything.

<img src="docs/assets/slides/slide-7.gif" alt="The release that matches your audio: with Japanese or any audio the subbed release is grabbed; with English audio Sonoko waits for the dub, weeks later, and grabs that." width="100%">

The choice also decides **when**. English-audio franchises follow the dub's release times, in the calendar and in what gets
grabbed, even when the dub comes out long after the show ended in Japan.

### Torrents that keep seeding

<img src="docs/assets/slides/slide-8.gif" alt="Four ways a torrent reaches Shoko: hardlink, move and keep seeding, move, and seed then move, with when Shoko gets the file and whether it keeps seeding." width="100%">

| Setting | Shoko gets it | Seeding | Good to know |
| --- | --- | --- | --- |
| **Hardlink** (default) | At once | Goes on | One copy on disk, if downloads and library share a drive and a mount; otherwise it is copied |
| **Move and keep seeding** | At once | Goes on, from Shoko's folder | Works across drives. Needs qBittorrent 5.0 or later that can write to Shoko's folder |
| **Move** | At once | Stops | The torrent leaves qBittorrent |
| **Seed, then move** | After seeding | To your limits | Set a ratio or time on the client or per feed |

Usenet downloads through SABnzbd are always moved.

### A tidy library

<img src="docs/assets/slides/slide-6.gif" alt="Library maintenance: files without the wanted audio and extra copies can be moved to folders for you to check. Hardlinks of seeding torrents are only unlinked." width="100%">

- **Wrong Audio** lists every file whose tracks don't match its franchise's rule, including files Sonoko didn't download.
- **Duplicates** lists episodes you have twice and marks the best copy.
- Keep, delete, or move files to a check folder, one at a time, all at once, or automatically. The only copy of an episode
  is never moved as a duplicate.
- **Wrong Links** finds files Shoko linked to the wrong episode, and **Dump Folder** brings back files you set aside. Both can be undone.

### Artwork and collections in Jellyfin

For Jellyfin 12 libraries made by [Shokofin](https://github.com/ShokoAnime/Shokofin), Shoko's Jellyfin plugin. The
[Jellyfin guide](docs/jellyfin.md) covers all of it.

<img src="docs/assets/slides/slide-9.gif" alt="Artwork you choose, and keep: pictures from Shoko, MediUX, TMDB, fanart.tv, TheTVDB or your own file go through Sonoko and Shoko to Jellyfin, and stay after a library scan." width="100%">

- **Choose any picture:** posters, backdrops, logos, banners, thumbs, clear art and episode pictures, from Shoko,
  [MediUX](https://mediux.pro), TMDB, fanart.tv, TheTVDB, or your own file.
- **Whole MediUX sets** in one go, title cards included. Follow a set and its new pictures are added for you.
- **Fill in what's missing**, on request or daily, without ever replacing a picture.
- **It stays.** Choices survive scans and refreshes, and each can be undone.

<img src="docs/assets/slides/slide-10.gif" alt="Each franchise, one collection in Jellyfin: instead of one show with invented seasons, the series, sequel and film stay shows and movies of their own inside a collection." width="100%">

**Franchise Collections** makes a Jellyfin collection for each franchise, so every anime stays a show or film of its own. It
only touches collections it made. Prefer one show with a season per anime? The
[Shokofin guide](docs/shokofin.md) has a recipe for that, and for everything between.

### Everything else

- **Calendar** by week, month or agenda, with dub or sub times.
- **Queue, History and Blocklist** like Sonarr's. Downloads you add by hand can be matched to episodes.
- **Notifications** by webhook or Discord.
- **System > Status** checks Shoko, Jellyfin, Shokofin, Prowlarr and your download clients, and says what to fix.
- **Import from Sonarr:** tags, quality settings, custom formats, profiles and download clients.
- **Weekly backups** you can restore in the app, a sign-in, and an API key for scripts.
- **Themes:** light, dark, and 51 more to pick from previews.
- **One small program** with its web page built in, as a Docker image for amd64 and arm64 or a plain Linux binary.

## Quick start

### What you need

| | Notes |
| --- | --- |
| **Shoko Server 6.0 or later** | With a managed folder set as **Drop Source**. Shoko 5 isn't supported. |
| **Docker**, or a Linux computer | Linux programs for x86_64 and aarch64 are on each [release](https://github.com/atssuroe/sonoko/releases). |
| **Prowlarr**, **Anime Tosho**, a **torrent RSS feed**, or several | Anime Tosho needs no account. |
| **qBittorrent** or **SABnzbd** | Tested with qBittorrent 4.6 and 5.3, and SABnzbd 4.2 and 5.2. |
| Optional: an **AnimeSchedule.net** token | Free. For dub release times and the season's anime. |
| Optional: **Jellyfin 12** with **Shokofin** | For artwork and collections. |

### 1. Start it

Mount the one folder that holds both your downloads and your anime library, so torrents can be hardlinked:

```yaml
services:
  sonoko:
    image: ghcr.io/atssuroe/sonoko:latest
    environment:
      - PUID=1000                     # the user Sonoko runs as
      - PGID=1000
      - TZ=Europe/London              # your time zone
      - SONOKO_SECRET_KEY=change-me   # 32+ random characters: openssl rand -base64 32
    volumes:
      - ./sonoko:/config              # Sonoko's database and settings
      - /mnt/media:/data              # holds your downloads and your Shoko folders
    ports:
      - 8995:8995
    restart: unless-stopped
```

Folders on several drives, or already mounted separately? See [Installing Sonoko](docs/install.md).

### 2. Connect everything

Open `http://<your server>:8995`, make your account, then:

1. **Settings > Shoko:** Shoko's address and an API key made **by an administrator**. Sonoko copies what Shoko knows and
   builds your franchises.
2. **Settings > Shoko > Plugin Repository:** copy the address into Shoko's **Settings > Plugins** and install **Sonoko** there.
   The plugin fetches related anime, so franchises are complete.
3. **Settings > Indexers:** Prowlarr, Anime Tosho or your own feeds.
4. **Settings > Download Clients:** qBittorrent or SABnzbd, with a category named `sonoko`. Add a **path map** for each app
   that sees a folder under another path than Sonoko does.
5. Optional: **Settings > Indexers > Options** for your **Audio Language** and **RSS Sync**, and **Settings > Connect** for
   Jellyfin.

Now open a franchise and press **Search Monitored**, or press **Search All Missing** on the Series page.
[Installing Sonoko](docs/install.md) goes through each step in detail.

## Documentation

| | |
| --- | --- |
| [Installing Sonoko](docs/install.md) | Folders, Docker, path maps, permissions, first setup, updating |
| [Using Sonoko](docs/guide.md) | What each part does and how to work with it |
| [Every setting](docs/features.md) | Each setting and scheduled task, page by page |
| [Jellyfin: artwork and collections](docs/jellyfin.md) | Connecting it, choosing pictures, sets, collections |
| [Shows, seasons and collections with Shokofin](docs/shokofin.md) | Which settings give which layout in Jellyfin |
| [The Shoko plugin](docs/plugin.md) · [Reference](docs/reference.md) | What it fetches; environment variables, API, building |
| [All documents](docs/README.md) | Also how Sonoko is designed and tested |

## Status

Sonoko is young and changes quickly; the [changelog](CHANGELOG.md) lists every release. Automatic tests run it against real
copies of Shoko Server 6.0.1, Jellyfin 12.4 with Shokofin 6.1.1, qBittorrent 4.6 and 5.3, SABnzbd 4.2 and 5.2, Prowlarr 3.1,
Sonarr 4.0, Anime Tosho and MediUX. TMDB and fanart.tv
need keys, so the tests use made-up answers for them, but both work in use. TheTVDB hasn't been tried with a real key. Please report problems in
[Issues](https://github.com/atssuroe/sonoko/issues).

## License

GPL-3.0. Sonoko ports code and test data from Sonarr, which makes it a derivative work. The web UI in `ui/` is Sonarr's
front end (copyright Mark McDowall, Keivan Beigi, Taloth Saldono and Sonarr contributors), changed for Sonoko;
[`ui/UPSTREAM.md`](ui/UPSTREAM.md) records the upstream commit and what changed.

This product uses the TMDB API but is not endorsed or certified by TMDB. Metadata provided by [TheTVDB](https://thetvdb.com); please consider
adding missing information or subscribing. Sonoko is not affiliated with Sonarr, Shoko, AniDB, Jellyfin or MediUX.

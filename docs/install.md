# Installing Sonoko

This page takes you from nothing to a first download. Set aside half an hour; most of it is deciding which folders to mount.

- [1. Plan your folders](#1-plan-your-folders)
- [2. Start Sonoko](#2-start-sonoko)
- [3. Connect Shoko](#3-connect-shoko)
- [4. Install the plugin in Shoko](#4-install-the-plugin-in-shoko)
- [5. Add places to find releases](#5-add-places-to-find-releases)
- [6. Add your download client](#6-add-your-download-client)
- [7. Map paths](#7-map-paths)
- [8. Choose how torrents reach Shoko](#8-choose-how-torrents-reach-shoko)
- [9. Optional extras](#9-optional-extras)
- [10. Start downloading](#10-start-downloading)
- [Without Docker](#without-docker)
- [Updating and backups](#updating-and-backups)
- [When something doesn't work](#when-something-doesnt-work)

**You need** Shoko Server 6.0 or later, qBittorrent or SABnzbd, and at least one of Prowlarr, Anime Tosho or a torrent RSS
feed.

## 1. Plan your folders

Sonoko has no media folders of its own. It learns paths from Shoko and your download client, but it must be able to *see*
these folders:

| Folder | Set in | What Sonoko does there |
| --- | --- | --- |
| Finished downloads | qBittorrent's save path, SABnzbd's completed folder | Reads finished downloads |
| Shoko's drop folder | Shoko: a managed folder marked **Drop Source** | Puts each finished download in a new folder here |
| Your library | Shoko: managed folders marked **Drop Destination** | Nothing, unless you use the clean-up, which moves files out |
| Check folders (optional) | Sonoko | Puts wrong-audio files and extra copies here for you to check |

There are two ways to mount them. Only **Sonoko's** container matters here; Shoko and your download client keep the mounts
they have.

| | One mount of the common root | One mount per folder |
| --- | --- | --- |
| Choose it when | Downloads and library are on the same drive | They are on different drives, or scattered |
| Torrents | Hardlinked: they keep seeding and use no extra space | Copied with **Hardlink** (twice the space), or use [Move and keep seeding](#8-choose-how-torrents-reach-shoko) |
| Moving files to check folders | Instant | A copy, then a delete |

A **hardlink** is a second name for the same file. Linux can only make one inside a single mount, even when two mounts are
on the same drive.

## 2. Start Sonoko

### One mount of the common root

Find the highest folder that holds both your downloads and your anime, here `/mnt/media`, and mount it as `/data`:

```text
/mnt/media                     Sonoko sees it as /data
├── downloads
│   ├── torrents               qBittorrent's download folder
│   └── usenet                 SABnzbd's completed folder
├── anime
│   ├── drop                   Shoko: Drop Source
│   └── library                Shoko: Drop Destinations are in here
└── check                      optional, for the clean-up
    ├── wronglanguage
    ├── duplicates
    └── dump
```

Your folders don't have to look like this. Whatever is inside the root appears at the same place under `/data`.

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
      - /mnt/media:/data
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
      - /mnt/media/anime/drop:/anime/drop          # managed folder: Drop Source
      - /mnt/media/anime/library:/anime/library    # managed folder: Drop Destination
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
      - /mnt/media/downloads/torrents:/downloads   # save path of the "sonoko" category
      - /mnt/media/anime/drop:/anime/drop          # only for Move and keep seeding
    ports:
      - 8080:8080
    restart: unless-stopped
```

### One mount per folder

Replace Sonoko's `volumes` with a line for each folder, wherever it is:

```yaml
    volumes:
      - ./sonoko:/config
      - /path/to/qbittorrent/downloads:/data/downloads/torrents
      - /path/to/sabnzbd/complete:/data/downloads/usenet
      - /path/to/shoko/drop:/data/anime/drop
      - /path/to/shoko/library:/data/anime/library
      - /path/to/check/wronglanguage:/data/check/wronglanguage   # optional
      - /path/to/check/duplicates:/data/check/duplicates         # optional
      - /path/to/check/dump:/data/check/dump                     # optional
```

### The settings in the file

- **`SONOKO_SECRET_KEY`** locks the passwords and keys Sonoko stores. Keep a copy: without it, a restored backup can't read
  them. If you leave it out, Sonoko makes `config/secret.key` and warns you, because a key beside the database protects little.
- **`PUID` and `PGID`** are the user Sonoko runs as, never root. That user must read your downloads, write in Shoko's drop
  folder, and, for the clean-up, move files out of the library and write in the check folders.
- **`TZ`** sets when daily tasks run.

Open `http://<your server>:8995` and make your account.

## 3. Connect Shoko

1. In Shoko, make an API key **as an administrator**. Shoko lets no one else delete files, change groups or set pictures.
2. In Sonoko, open **Settings > Shoko**. Enter Shoko's address, such as `http://shoko:8111`, and the key. A Shoko
   administrator's user name and password work too.
3. Press **Test**, then **Save**.

Sonoko copies what Shoko knows and builds your franchises. A large collection takes a minute or two.

> Containers in one Compose file reach each other by name: `http://shoko:8111`, `http://sonoko:8995`, host `qbittorrent`.

## 4. Install the plugin in Shoko

The plugin has Shoko fetch the related anime a franchise needs, and only those. Without it, Sonoko asks for them one at a
time and franchises fill in slowly.

1. In Sonoko's **Settings > Shoko**, copy the address under **Plugin Repository**, for example
   `http://sonoko:8995/plugin/repository.json`. Use the address *Shoko* reaches Sonoko at, not `localhost`.
2. In Shoko, open **Settings > Plugins**, add that repository, install **Sonoko**, and restart Shoko when asked.
3. In Shoko's AniDB settings, turn off **Always download related anime**. It also fetches anime that only share a setting.
4. Back in Sonoko, **Settings > Shoko > Status** shows the plugin's version.

When you update Sonoko, Shoko offers the matching plugin. To get it from GitHub instead, use
`https://raw.githubusercontent.com/atssuroe/sonoko/main/plugin/repository.json`.

## 5. Add places to find releases

Any one of these is enough:

- **Prowlarr** (**Settings > Indexers**): its address and API key. Then choose which indexers are used for RSS, automatic
  search and interactive search.
- **Anime Tosho** (**Settings > Indexers > Options**): turn on **Search Anime Tosho by AniDB ID**. It needs no account and finds
  releases by exact AniDB numbers. **Automatic Search** beside it lets searches Sonoko starts use it too.
- **Torrent RSS feeds** (**Settings > Indexers > Torrent RSS Feeds**): such as a Nyaa search or SubsPlease. Press **Test** to see
  what a feed holds. Feeds are read by RSS sync, so turn on **RSS Sync** under Options.

## 6. Add your download client

In **Settings > Download Clients**, add qBittorrent or SABnzbd.

1. In the client, make a category just for Sonoko, `sonoko` by default.
2. Enter the client's address, credentials and category in Sonoko, and press **Test**.
3. For qBittorrent, leave **Content Layout** at **Original**. If torrents should stop seeding by themselves, set **Seed Ratio** or
   **Seed Time**, and set qBittorrent's own action at its limits (Options > BitTorrent > Seeding Limits) to **Stop torrent**.

## 7. Map paths

Each app reports folders as *its* container sees them. A **path map** tells Sonoko where the same folder is for it. With the
examples above:

| App | It reports | Sonoko sees | Add it in |
| --- | --- | --- | --- |
| qBittorrent | `/downloads` | `/data/downloads/torrents` | Settings > Download Clients > Path Maps |
| qBittorrent, for Move and keep seeding | `/anime/drop` | `/data/anime/drop` | Settings > Download Clients > Path Maps |
| SABnzbd | its completed folder | `/data/downloads/usenet` | Settings > Download Clients > Path Maps |
| Shoko, drop folder | `/anime/drop` | `/data/anime/drop` | Settings > Shoko > Path Maps |
| Shoko, library | `/anime/library` | `/data/anime/library` | Settings > Shoko > Path Maps |

- Map the **root** of your library. One map then covers every destination folder in it.
- An app that reports a folder at exactly the path Sonoko sees needs no map.
- The check folders need none: only Sonoko uses them.

Sonoko tests each map with real files when you save it, and System > Status warns if one stops working.

## 8. Choose how torrents reach Shoko

**Settings > Download Clients > Hand-off to Shoko > Torrents:**

| Choice | Pick it when |
| --- | --- |
| **Hardlink** (default) | Downloads and library are in one mount on one drive |
| **Move and keep seeding** | They are on different drives, and you still want to seed |
| **Move** | You don't seed |
| **Seed, then move** | You want one copy, and don't mind waiting for seeding to end |

**Move and keep seeding** has qBittorrent move the torrent into Shoko's drop folder and seed it from there. It needs:

- **qBittorrent 5.0 or later**, with Shoko's drop folder mounted in *its* container and writable by its user;
- a path map on the qBittorrent client if it sees that folder under another path;
- **renaming and moving on import turned off in Shoko**, as they are by default. Otherwise the torrent loses its file.

Sonoko checks the folder when you save the setting, and tells you what's missing.

## 9. Optional extras

- **Audio language.** **Settings > Indexers > Options > Audio Language** sets it for the library; a franchise's **Edit** window can
  differ. With a rule set, Sonoko also checks the audio of the files you have.
- **AnimeSchedule.net** (**Settings > General**), for dub release times and the season's anime. Sign in at
  [animeschedule.net](https://animeschedule.net), create an application on the API tab of your account settings (any redirect
  address will do), and paste its **application token**.
- **Clean-up folders.** Make the check folders, then enter them in **Settings > Download Clients > Library Clean-up** as
  Sonoko sees them: `/data/check/wronglanguage`, `/data/check/duplicates` and `/data/check/dump`.
- **Jellyfin.** See [the Jellyfin guide](jellyfin.md).
- **Coming from Sonarr?** **Settings > General > Import from Sonarr** copies tags, quality settings, custom formats, profiles and
  download clients.

## 10. Start downloading

Open a franchise, tick the parts you want, and press **Search Monitored**. Or press **Search All Missing** on the Series page to
work through everything. Follow it in **Activity > Queue**.

To have Sonoko find new episodes by itself, turn on **RSS Sync** in **Settings > Indexers > Options**.
[Using Sonoko](guide.md) goes on from here.

## Without Docker

Each [release](https://github.com/atssuroe/sonoko/releases) has a Linux program for x86_64 and aarch64. Unpack it and run:

```bash
./sonoko --config-dir ./config
```

The plugin isn't built in. To let Shoko install it from Sonoko, put `Sonoko-Plugin-v<version>-any.zip` from the same release in
`config/plugin/`. To build Sonoko yourself, see the [reference](reference.md#build-and-test).

## Updating and backups

Pull the new image and start it again. The [changelog](../CHANGELOG.md) says when to take a backup first: some versions change
the database, and an older version can't open it afterwards.

Sonoko backs up its database every week and keeps the last four. **System > Backup** makes one now or restores one. Keep
copies outside `/config`, together with your `SONOKO_SECRET_KEY`.

## When something doesn't work

Look at **System > Status** first: it checks every service and says what is wrong.

| What you see | Likely cause |
| --- | --- |
| A download waits at the **hand-off** with a warning | Sonoko can't read the finished file: check the client's path map and `PUID` |
| A torrent was copied, not hardlinked | Downloads and drop folder are in different mounts or on different drives |
| **Move and keep seeding** can't be saved | qBittorrent is older than 5.0, or doesn't see Shoko's drop folder |
| **Shoko did not identify it** | AniDB doesn't know the file yet. **Import Selected** in the queue asks Shoko again |
| Franchises lack sequels | The plugin isn't installed, or AniDB is paused (System > Status) |
| Changing a group or picture is refused | The Shoko key doesn't belong to an administrator |
| Nothing is grabbed by itself | **RSS Sync** is off, or a delay profile holds releases back. **Activity > Timings** lists such settings |

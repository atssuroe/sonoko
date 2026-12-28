# Installing Sonoko

The [README](../README.md#setting-it-up) has the short version. This page goes into more detail:
- which folders Sonoko needs, and why
- complete Docker Compose files with Shoko and qBittorrent
- two ways to mount them: one shared mount that keeps hardlinks, or one mount per folder
- the path maps that connect each app's folders to Sonoko's
- running Sonoko without Docker

## The folders Sonoko needs

Sonoko doesn't have its own media folders. It learns every path from Shoko and your downloader. But it has to be
able to *see* a few folders:

| Folder | Who sets it | What Sonoko does there |
| --- | --- | --- |
| **Finished downloads** | Your downloader (qBittorrent's save path, SABnzbd's completed folder) | Reads the video files when a download finishes. |
| **Shoko's drop folder** | Shoko (a managed folder with **Drop Source** turned on) | Puts each finished download in its own new folder here. Shoko takes over from there. |
| **Your library** | Shoko (a managed folder with **Drop Destination** turned on) | Nothing, unless you use the clean-up feature: then it can move files *out* of here. |
| **Check folders** (optional) | You, in Sonoko's **Settings > Download Clients > Library Clean-up** | Moves files without the audio you want, or extra copies of episodes, here for you to check. |

These are the only places Sonoko writes. It never renames files in your library or decides where they go. Shoko
does that.

### Two ways to mount them

Both ways end with the folders at the same places inside Sonoko's container, so the rest of the setup is the same:

| Inside Sonoko (example) | Folder | Matching setting elsewhere |
| --- | --- | --- |
| `/data/downloads/torrents` | qBittorrent download folder | qBittorrent's save path for the `sonoko` category |
| `/data/downloads/usenet` | SABnzbd completed downloads folder | SABnzbd's completed download folder |
| `/data/anime/drop` | Shoko drop folder | The Shoko managed folder marked **Drop Source** |
| `/data/anime/library` | Root of your Shoko library | The folder holding your Shoko **Drop Destination** folders |
| `/data/check/wronglanguage` | Folder for files with the wrong audio | Sonoko's **Wrong Audio Folder** (optional) |
| `/data/check/duplicates` | Folder for extra copies of episodes | Sonoko's **Duplicates Folder** (optional) |

- **Option 1: hardlinks.** Mount the highest folder that holds both your downloads and your library into Sonoko,
  once. Torrents are hardlinked into the drop folder, so they keep seeding without using extra space, and moves to
  the check folders are instant.
- **Option 2: separate mounts.** Mount each folder on its own line. It fits around folders you already have, but
  Sonoko must copy finished torrents, and moves to the check folders are copies.

Hardlinks are made by Sonoko, so only **Sonoko's** container needs the single mount. Shoko and your downloader can
keep the mounts they already have; path maps in Sonoko connect their paths to Sonoko's.

### Option 1: hardlinks (one mount of the common root)

Find the highest folder on your computer that contains both your downloads and your Shoko library, for example
`/srv/media`, and mount it into Sonoko as `/data`. Put the check folders inside it too.

```text
/srv/media                     (mounted in Sonoko as /data)
├── downloads
│   ├── torrents               qBittorrent's download folder
│   └── usenet                 SABnzbd's completed folder
├── anime
│   ├── drop                   Shoko managed folder: Drop Source
│   └── library                Shoko destination folders live inside this one
└── check
    ├── wronglanguage          Sonoko: files without the audio you want
    └── duplicates             Sonoko: extra copies of episodes
```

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
      - /srv/media:/data                      # the common root of downloads, library and check folders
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
      - /srv/media/anime/drop:/anime/drop     # managed folder: Drop Source
      - /srv/media/anime/library:/anime/library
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
      - /srv/media/downloads/torrents:/downloads   # save path for the "sonoko" category
    ports:
      - 8080:8080
    restart: unless-stopped
```

The folders inside the common root can be laid out any way you like; they appear under `/data` at the same place
(`/srv/media/torrents` would be `/data/torrents`). The downloads and the library must be on the **same drive** on your
computer: if they are on different drives, nothing can hardlink between them, so use Option 2.

### Option 2: separate mounts (one per folder)

Each folder is mounted into Sonoko on its own line, wherever it already is:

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
      - /srv/qbittorrent/downloads:/data/downloads/torrents   # qBittorrent's download folder
      - /srv/sabnzbd/complete:/data/downloads/usenet          # SABnzbd's completed folder
      - /srv/anime/drop:/data/anime/drop                      # Shoko's drop (source) folder
      - /srv/anime/library:/data/anime/library                # the root of your Shoko library
      - /srv/check/wronglanguage:/data/check/wronglanguage    # files removed for audio language issues
      - /srv/check/duplicates:/data/check/duplicates          # duplicates moved out of the library
    ports:
      - 8995:8995
    restart: unless-stopped
```

Shoko and qBittorrent are set up as in Option 1, with their own mounts of the same folders.

Linux treats every mount line as its own mount, even on the same drive, and it can't hardlink or instantly move a
file between mounts. So with Option 2 a finished torrent is **copied** into Shoko's drop folder (twice the space; the
torrent keeps seeding from its own copy), and moving a file into a check folder is a copy followed by a delete.

### Path maps (both options)

Each app sees the folders under its own paths, so Sonoko needs a **path map** for each, from the path the app reports
to where Sonoko sees the same folder. With the examples above:

| In Sonoko | Path the app reports | Where Sonoko sees it |
| --- | --- | --- |
| **Settings > Download Clients > Remote Path Mappings** (qBittorrent) | `/downloads` | `/data/downloads/torrents` |
| **Settings > Download Clients > Remote Path Mappings** (SABnzbd) | its completed folder, such as `/complete` | `/data/downloads/usenet` |
| **Settings > Shoko > Path Maps** | `/anime/drop` | `/data/anime/drop` |
| **Settings > Shoko > Path Maps** | `/anime/library` | `/data/anime/library` |

Map the **root** of your Shoko library rather than each destination folder: one map then covers every destination
folder inside it, including ones you add later. The check folders need no path map, because only Sonoko uses them.
If an app reports a folder at exactly the path Sonoko sees it (for example, every container mounts the common root
as `/data`), that folder needs no map.

### Reaching the other apps

When Sonoko, Shoko and your downloader are in one Compose file, they share a Docker network and can reach each other
by name:

- In Sonoko's **Settings > Shoko**, use `http://shoko:8111`.
- In **Settings > Download Clients**, use the host `qbittorrent`.
- In Shoko, the plugin repository address is `http://sonoko:8995/plugin/repository.json`.

Images are on GitHub's registry, `ghcr.io/atssuroe/sonoko`, for regular PCs (amd64) and ARM boards (arm64).

### Users and permissions

Sonoko runs as the user `PUID:PGID`, never as root. That user must be able to:

- read your finished downloads,
- write in Shoko's drop folder,
- and, to use the clean-up feature, move files out of your library and write in the check folders.

Sonoko keeps its database, `config.yaml` and its backups in `/config`.

### Setting up the check folders

1. Make the folders on your computer: inside the common root (Option 1), or mounted at
   `/data/check/wronglanguage` and `/data/check/duplicates` (Option 2).
2. In Sonoko, open **Settings > Download Clients > Library Clean-up**. Enter `/data/check/wronglanguage` and
   `/data/check/duplicates`.
3. Choose whether Sonoko moves files there automatically, or only when you press **Move** on Activity > Wrong Audio
   or Activity > Duplicates.

If a check folder you entered doesn't exist inside the container, System > Status shows a warning.

When Sonoko moves a file, it goes into `<check folder>/<franchise name>/`. Shoko is told to forget the file, but
the file itself is kept. One exception: if the file is a hardlink of a torrent that's still seeding, Sonoko only
removes the library link. The downloader keeps its copy, so nothing ends up in the check folder.

## How Sonoko checks path maps

Sonoko tests each path map with a real file when you save it. If it can't reach a folder later, the health page tells
you. The clean-up feature uses the Shoko path maps too, to find files in your library. If Shoko runs on another
machine, mount its folders anywhere in Sonoko's container and map Shoko's paths (for example `/share/Anime/`) to
them (for example `/data/anime/`) the same way.

## Running without Docker

Each [release](https://github.com/atssuroe/sonoko/releases) has a ready-made Linux program for x86_64 and aarch64.
Unpack it and run:

```bash
./sonoko --config-dir ./config
```

Or build it yourself:

```bash
cd ui && yarn install --frozen-lockfile && yarn build && cd ..
cargo run --release -p sonoko -- --config-dir ./config
```

Without Docker, the plugin isn't built in. To let Shoko install it from Sonoko, put the
`Sonoko-Plugin-v<version>-any.zip` file from the same release into `config/plugin/`.

## The first start

- Sonoko writes `config/config.yaml` with a new API key.
- Open the web page, make your account, and point Sonoko at Shoko in **Settings > Shoko**. The API key must be made in
  Shoko **by an administrator**: other users may not change groups or images. You can also set the
  `SONOKO_SHOKO_*` variables, which are saved into the database every time Sonoko starts.
- Set `SONOKO_SECRET_KEY` to 32 or more random characters (`openssl rand -base64 32`). Sonoko uses it to lock the
  passwords and API keys it saves. Without it, Sonoko makes `config/secret.key` and shows a warning. A key stored
  right next to the database doesn't protect much.

All environment variables are listed in the [reference](reference.md#environment-variables).

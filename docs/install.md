# Installing Sonoko

The [README](../README.md#setting-it-up) has the short version. This page goes into more detail:
- which folders Sonoko needs, and why
- a complete Docker Compose file with Shoko and qBittorrent
- what to do when your apps see folders under different paths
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

### Keep everything on one drive

Put all of these folders on **the same drive**, inside **one shared folder**. There are two reasons:

- **Hardlinks only work on one drive.** A hardlink gives the same file a second name. With hardlinks, a torrent keeps
  seeding from the download folder while Shoko uses the copy in your library, and the file only takes up space once.
  Across two drives, Sonoko has to copy the file instead, which uses twice the space.
- **Moving within one drive is instant.** Moving a file to another drive means copying all of it, then deleting the
  original. That's slow for big video files.

### A layout that works

Everything lives under `/mnt/data` on your computer. Every container sees that same folder as `/data`:

```text
/mnt/data                      (seen as /data in every container)
├── downloads
│   ├── torrents               qBittorrent saves here (its "sonoko" category)
│   └── usenet                 SABnzbd's completed folder
├── anime
│   ├── drop                   Shoko managed folder: Drop Source
│   └── library                Shoko managed folder: Drop Destination (your collection)
└── check
    ├── wronglanguage          Sonoko: files without the audio you want
    └── duplicates             Sonoko: extra copies of episodes
```

Inside each app, type the paths the way that app's container sees them: `/data/downloads/torrents`,
`/data/anime/drop`, `/data/check/wronglanguage`, and so on.

## A complete Docker Compose file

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
      - /mnt/data:/data           # downloads, Shoko's folders and the check folders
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
      - /mnt/data:/data           # managed folders: /data/anime/drop and /data/anime/library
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

SABnzbd works the same way, with its completed folder at `/data/downloads/usenet`.

Because all three are in one Compose file, they share a Docker network and can reach each other by name:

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

1. Make the folders on your computer, for example `mkdir -p /mnt/data/check/wronglanguage /mnt/data/check/duplicates`.
2. In Sonoko, open **Settings > Download Clients > Library Clean-up**. Enter `/data/check/wronglanguage` and
   `/data/check/duplicates`.
3. Choose whether Sonoko moves files there automatically, or only when you press **Move** on Activity > Wrong Audio
   or Activity > Duplicates.

If a check folder you entered doesn't exist inside the container, System > Status shows a warning.

When Sonoko moves a file, it goes into `<check folder>/<franchise name>/`. Shoko is told to forget the file, but
the file itself is kept. One exception: if the file is a hardlink of a torrent that's still seeding, Sonoko only
removes the library link. The downloader keeps its copy, so nothing ends up in the check folder.

## When the paths don't match

Sometimes your apps see the same folder under different paths. Maybe Shoko already runs on another machine and calls
its folder `/share/Anime`. That's fine. Mount the folder anywhere in Sonoko's container, then add a **path map**.

A path map says: "the path this app reports" → "where Sonoko sees it". For example, `/share/Anime/` → `/data/anime/`.

- For Shoko's paths, add the map in **Settings > Shoko**.
- For a downloader's paths, add it in **Settings > Download Clients > Remote Path Mappings**.

Sonoko tests each map with a real file when you save it. If it can't reach a folder later, the health page tells
you. The clean-up feature uses the Shoko path map too, to find files in your library.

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
- Open the web page, make your account, and point Sonoko at Shoko in **Settings > Shoko**. You can also set the
  `SONOKO_SHOKO_*` variables, which are saved into the database every time Sonoko starts.
- Set `SONOKO_SECRET_KEY` to 32 or more random characters (`openssl rand -base64 32`). Sonoko uses it to lock the
  passwords and API keys it saves. Without it, Sonoko makes `config/secret.key` and shows a warning. A key stored
  right next to the database doesn't protect much.

All environment variables are listed in the [reference](reference.md#environment-variables).

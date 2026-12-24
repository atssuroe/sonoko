# Torrent RSS feeds

Real feeds, recorded on 2026-12-24 and cut to their first 20 items, for Sonoko's torrent RSS reader
(`crates/sonoko-rss`).

- `nyaa.xml`: `https://nyaa.si/?page=rss&c=1_2&f=0` (Anime - English-translated). `<link>` is the `.torrent`;
  `nyaa:seeders`, `nyaa:leechers`, `nyaa:infoHash` (hex) and `nyaa:size` (`1.3 GiB`) carry the rest.
- `subsplease-magnet.xml`: `https://subsplease.org/rss/?r=1080`. `<link>` is a magnet link whose info hash is base32;
  `subsplease:size` (`906.23 MiB`).
- `subsplease-torrent.xml`: `https://subsplease.org/rss/?t&r=1080`. `<link>` is a Nyaa page ending in `/torrent`
  (the `.torrent` itself); `<guid>` is the base32 info hash.
- `animetosho.xml`: `https://feed.animetosho.net/rss2`. Two `<enclosure>`s, the `.torrent` and the NZB, with the size
  as their `length`; `<link>` is the release's page.

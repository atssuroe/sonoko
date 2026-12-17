# qBittorrent 5 fixtures

Answers in the shapes qBittorrent's WebUI API v2 sends, written from its API documentation (WebUI API, qBittorrent
5.0), not recorded from a running qBittorrent.

| File | Request |
| --- | --- |
| `app-version.txt` | `GET /api/v2/app/version` (plain text) |
| `app-webapiversion.txt` | `GET /api/v2/app/webapiVersion` (plain text) |
| `torrents-categories.json` | `GET /api/v2/torrents/categories` |
| `torrents-info.json` | `GET /api/v2/torrents/info?category=sonoko`: downloading, seeding, and missing files |

`POST /api/v2/auth/login` answers `Ok.` with a `SID` cookie, or `Fails.` (older versions) or HTTP 401 (5.2 and later)
for wrong credentials; the tests serve those inline.

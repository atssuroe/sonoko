# Sonarr API v3 fixtures (for the settings import)

Answers in the shapes Sonarr's API v3 sends, written from Sonarr's `Sonarr.Api.V3` resources (`develop`, commit
`5c6c271`), not recorded from a running Sonarr. Trimmed to what the import reads: two qualities in the definitions,
one profile, two custom formats. Secrets read as `********`, as Sonarr sends them.

| File | Route |
| --- | --- |
| `system-status.json` | `GET /api/v3/system/status` |
| `tag.json` | `GET /api/v3/tag` |
| `qualitydefinition.json` | `GET /api/v3/qualitydefinition` |
| `customformat.json` | `GET /api/v3/customformat` |
| `qualityprofile.json` | `GET /api/v3/qualityprofile` |
| `releaseprofile.json` | `GET /api/v3/releaseprofile` |
| `delayprofile.json` | `GET /api/v3/delayprofile` |
| `downloadclient.json` | `GET /api/v3/downloadclient`: SABnzbd, qBittorrent and a Transmission client Sonoko skips |
| `backup.sql` | The settings tables of a Sonarr backup's `sonarr.db`, as SQL; the tests build a backup zip from it |

# Prowlarr API v1 fixtures

Answers in the shapes Prowlarr's API v1 sends (camelCase, nulls included), written from the `IndexerResource`,
`IndexerStatusResource` and `SystemResource` schemas of Prowlarr's `src/Prowlarr.Api.V1/openapi.json` (branch
`develop`, read 2026-12-17). They were not recorded from a running Prowlarr. Indexers and hosts are made up.

| File | Route |
| --- | --- |
| `system-status.json` | `GET /api/v1/system/status` |
| `indexer.json` | `GET /api/v1/indexer`: a usenet and a torrent indexer, the second disabled |
| `indexerstatus.json` | `GET /api/v1/indexerstatus`: the torrent indexer backing off after failures |

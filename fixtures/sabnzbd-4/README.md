# SABnzbd 4 fixtures

Answers in the shapes SABnzbd's API (`/sabnzbd/api?output=json`) sends, written from its API documentation
(sabnzbd.org/wiki/configuration/4.4/api), not recorded from a running SABnzbd.

| File | Request |
| --- | --- |
| `version.json` | `mode=version` (needs no key) |
| `get-cats.json` | `mode=get_cats` |
| `bad-key.json` | any keyed mode with a wrong key: HTTP 200 with `status: false` |
| `addfile.json` | `POST mode=addfile` (multipart field `name`): the new job's `nzo_id` |
| `queue.json` | `mode=queue&cat=sonoko` |
| `history.json` | `mode=history&cat=sonoko`: one completed job, one failed |

# AnimeSchedule.net API v3

Real answers of `https://animeschedule.net/api/v3`, recorded on 2026-12-24 with an application token (the token is
sent as `Authorization: Bearer …` and never appears in an answer). Documentation:
<https://animeschedule.net/api/v3/documentation>.

- `anime-fall-2026-page-1.json`: `GET /anime?years=2026&seasons=fall&page=1`. 18 anime a page; `totalAmount` counts
  every match. With a token, each anime's `websites` carries `anidb` (`anidb.net/anime/<aid>`); without one, the
  answer leaves it out.
- `anime-fall-2026-dub-page-1.json`: the same with `dub-exists=1`, the anime with an English dub.
- `anime-psyren.json`: `GET /anime/psyren`, one anime.
- `timetables-sub-2026-51.json`, `timetables-dub-2026-51.json`: `GET /timetables/{sub|dub}?tz=UTC&year=2026&week=51`,
  one week's episodes. They carry the anime's `route`, not its AniDB ID. `sub` falls back to the Japanese airing
  when an anime has no separate sub release. The timetables answer 401 without a token.
- `anime-by-anidb-ids.json`: `GET /anime?anidb-ids=19765&anidb-ids=17789&anidb-ids=1&mt=any`, anime looked up by
  AniDB ID. Without `mt=any` the IDs must all match one anime, so nothing does; when nothing matches, `/anime` answers
  404 with a text body.

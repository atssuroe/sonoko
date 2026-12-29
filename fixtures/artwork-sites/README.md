# Artwork sites

Made-up answers in the shapes of three sites (2026-12-29). No answer was recorded, and the IDs name nothing real.

| File | Request | Shape from |
| --- | --- | --- |
| `tmdb-images.json` | `GET /3/tv/{id}/images` (seasons, films and collections alike) | <https://developer.themoviedb.org/reference/tv-series-images> |
| `tmdb-episode-images.json` | `GET /3/tv/{id}/season/{n}/episode/{n}/images` | <https://developer.themoviedb.org/reference/tv-episode-images> |
| `fanart-tv.json` | `GET /v3.2/tv/{tvdb}` | Jellyfin's fanart plugin, commit `933264e` (`Dtos/SeriesRootObject.cs`, `SeriesImage.cs`) |
| `mediux-show-assets.json` | `GET /shows/{tmdb}/assets` (seasons, films and collections alike) | <https://docs.mediux.io/api/reference/shows/retrieve-assets/> |
| `mediux-season-assets.json` | `GET /seasons/{tmdb}/assets` (title cards are only here; there is no route for one episode's) | <https://docs.mediux.io/api/reference/seasons/retrieve-assets/> |

`scripts/live_artwork_sources_check.py` asks the real MediUX, which needs no key.

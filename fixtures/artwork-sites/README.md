# Artwork sites

Made-up answers in the shapes of four sites (2026-12-29). No answer was recorded, and the IDs name nothing real.

| File | Request | Shape from |
| --- | --- | --- |
| `tmdb-images.json` | `GET /3/tv/{id}/images` (seasons, films and collections alike) | <https://developer.themoviedb.org/reference/tv-series-images> |
| `tmdb-episode-images.json` | `GET /3/tv/{id}/season/{n}/episode/{n}/images` | <https://developer.themoviedb.org/reference/tv-episode-images> |
| `fanart-tv.json` | `GET /v3.2/tv/{tvdb}` | Jellyfin's fanart plugin, commit `933264e` (`Dtos/SeriesRootObject.cs`, `SeriesImage.cs`) |
| `mediux-show-assets.json` | `GET /shows/{tmdb}/assets` (seasons, films and collections alike) | <https://docs.mediux.io/api/reference/shows/retrieve-assets/> |
| `mediux-season-assets.json` | `GET /seasons/{tmdb}/assets` (title cards are only here; there is no route for one episode's) | <https://docs.mediux.io/api/reference/seasons/retrieve-assets/> |
| `mediux-show-sets.json` | `GET /shows/{tmdb}/sets` (films and collections alike) | <https://docs.mediux.io/api/reference/shows/retrieve-sets/> |
| `mediux-show-set.json` | `GET /show-set/{id}` | <https://docs.mediux.io/api/reference/sets/retrieve-show-set/> |
| `mediux-collection-set.json` | `GET /collection-set/{id}` (a film's is the same with `movie`) | <https://docs.mediux.io/api/reference/sets/retrieve-collection-set/> |
| `mediux-boxset.json` | `GET /boxsets/{id}` (its sets come whole, without their maker) | <https://docs.mediux.io/api/reference/boxsets-and-loadouts/retrieve-boxset/> |
| `tvdb-login.json`, `tvdb-artwork-types.json`, `tvdb-series-artworks.json` | `POST /v4/login`, `GET /v4/artwork/types`, `GET /v4/series/{tvdb}/artworks` | <https://thetvdb.github.io/v4-api/>; type names from Jellyfin's TVDB plugin (`TvdbSdkExtensions.cs`), type numbers from memory and never relied on |

`scripts/live_artwork_sources_check.py` asks the real MediUX, which needs no key.

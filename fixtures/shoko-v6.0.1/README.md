# Shoko v6.0.1 fixtures

Answers in the shapes Shoko Server v6.0.1 sends (Newtonsoft, PascalCase, nulls
included), written from the v6.0.1 source (tag `v6.0.1`, commit `fc4bbfa`). The
anime, files and paths are made up: the "Hoshizora Relay" franchise does not exist.

| File | Route |
| --- | --- |
| `auth-signin.json` | `POST /api/v3/Auth/SignIn` |
| `init-version.json` | `GET /api/v3/Init/Version` |
| `suspension.json` | `GET /api/v3/Suspension` |
| `series-anidb-page-1.json`, `-page-2.json` | `GET /api/v3/Series/AniDB?pageSize=2&page=n&inCollection=True&includeRestricted=True` |
| `series-anidb-relations-page-1.json` | `GET /api/v3/Series/AniDB/Relations?pageSize=100&page=1` |
| `episode-anidb-page-1.json`, `-page-2.json` | `GET /api/v3/Episode/AniDB?pageSize=4&page=n` |
| `file-page-1.json` | `GET /api/v3/File?pageSize=1000&page=1&include=XRefs,AbsolutePaths,ReleaseInfo` |
| `file-502-moved.json` | `GET /api/v3/File/502?include=...` after Shoko moved it |
| `managedfolder.json` | `GET /api/v3/ManagedFolder` |
| `series-anidb-9004.json` | `GET /api/v3/Series/AniDB/9004` |
| `series-anidb-9004-relations.json` | `GET /api/v3/Series/AniDB/9004/Relations` |
| `series-anidb-9004-episode.json` | `GET /api/v3/Series/AniDB/9004/Episode?pageSize=0&include...=True` |
| `series-anidb-search.json` | `GET /api/v3/Series/AniDB/Search?query=hoshizora&fuzzy=True&includeTitles=True&searchById=True&pageSize=25&page=1`: a cached anime, then a title-dump-only one (`Type` `Unknown`, no dates) |
| `tmdb-season-44001.json`, `tmdb-movie-5500.json` | `GET /api/v3/TMDB/Season/44001`, `GET /api/v3/TMDB/Movie/5500` (a film in no collection) |
| `series-11-tmdb-episode-links.json` | `GET /api/v3/Series/11/TMDB/Show/CrossReferences/Episode` (one episode linked to nothing); shape from `TmdbEpisode.CrossReference` |
| `tmdb-show-4400.json`, `tmdb-show-4400-season.json`, `tmdb-show-4400-episode.json` | `GET /api/v3/TMDB/Show/4400`, its `/Season` and `/Episode`; shapes from `Models/TMDB/` |
| `episode-103-tmdb-episode.json`, `tmdb-episode-440013.json` | `GET /api/v3/Episode/103/TMDB/Episode` (numbered in a preferred alternate ordering), `GET /api/v3/TMDB/Episode/440013?alternateOrderingID=default`; shapes from `Models/TMDB/TmdbEpisode.cs` |
| `series-11-tmdb-season.json`, `series-13-tmdb-movie.json` | `GET /api/v3/Series/11/TMDB/Season`, `GET /api/v3/Series/13/TMDB/Movie` |
| `episode-101-images.json` | `GET /api/v3/Episode/101/Images`: a still (a backdrop), no poster |
| `episode-101.json` | `GET /api/v3/Episode/101` (the parts Sonoko reads) |
| `image-links-series-11.json` | `GET /api/v3/Image/Management/CrossReference/Entity/Shoko/Series/11` |
| `image-upload.json` | `POST /api/v3/Image/Management/Upload` |
| `plugin-status.json` | `GET /api/plugin/sonoko/v1/status` (companion plugin, camelCase) |
| `plugin-fetch.json` | `POST /api/plugin/sonoko/v1/fetch?aid=9005` (202) |
| `settings.json` | `GET /api/v3/Settings`: only the rename and move part (`Plugins.Renamer`, from `Settings/RelocationSettings.cs`) and the automatic deletion (`ReleaseComparisonPreferences`) Sonoko reads |
| `release-info-file-502.json` | `GET /api/v3/ReleaseInfo/File/502`, linked to the wrong episode; shape from `Models/Release/ReleaseInfo.cs`. A file with no record answers 204 with no body |
| `release-info-file-502-saved.json` | What `POST /api/v3/ReleaseInfo/File/502` answers (201) after the link was put right; `DELETE` on the same route answers 200 with no body |
| `file-path-ends-with.json` | `GET /api/v3/File/PathEndsWith?path=…&include=XRefs,AbsolutePaths,ReleaseInfo`: a plain list, not a page; from `Controllers/FileController.cs` |
| `episode-anidb-90011-episode.json` | `GET /api/v3/Episode/AniDB/90011/Episode?includeFiles=true` (the parts Sonoko reads); from `Controllers/EpisodeController.cs` and `Models/Shoko/Episode.cs`. Its files carry no cross references or absolute paths |
| `user-current.json` | `GET /api/v3/User/Current`; shape from `Models/Shoko/User.cs` |
| `signalr-*.json` | Aggregate hub messages: `{target, arguments}` as the client receives them |

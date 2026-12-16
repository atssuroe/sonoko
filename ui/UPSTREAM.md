# Upstream

Sonoko's web UI is a port of [Sonarr](https://github.com/Sonarr/Sonarr)'s React front end.

- Upstream: https://github.com/Sonarr/Sonarr, branch `develop`
- Commit: `5c6c271fdabaf3f6dda17511672f1f2ad7596ec5` (2026-12-07)
- Taken: `frontend/`, `package.json`, `yarn.lock`, `tsconfig.json`, `vite.config.ts`, `index.html`,
  and the English strings (`src/NzbDrone.Core/Localization/Core/en.json`, now `localization/en.json`)
- License: GPL-3.0, as Sonoko is. Copyright (c) Mark McDowall, Keivan Beigi, Taloth Saldono and Sonarr contributors.

Sonoko's changes: its own name and strings (`localization/sonoko-en.json` overrides `en.json`), sign-in with the API key,
pages Sonoko has no use for left out of the menus, and franchise pages built from the franchise engine's layout
(a Sonarr series is a franchise; its seasons are the franchise's entries).

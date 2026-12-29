# Sonoko

Read `docs/design-bible.md` first; it is the spec. One milestone per work session (bible, "Roadmap and milestones"); `docs/milestones.md` lists them with their gates.

- `plugin/`: the Shoko companion plugin, C# on .NET 10 against `Shoko.Abstractions` 6.0.0.
  - Test: `cd plugin && dotnet test Sonoko.Plugin.slnx` (warnings are errors).
  - `Sonoko.Plugin.Core` must stay free of Shoko types and I/O; put logic there and test it with `FakeCatalog`.
  - Never change `PluginID` in `Sonoko.Plugin.csproj`.
  - `docs/plugin-notes.md` records where the plugin differs from the bible; keep it current.
- The Rust app: a Cargo workspace in `crates/` (Rust 2024).
  - Check: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
  - `sonoko-franchise` is pure (no I/O, no database): change a layout rule by adding or editing a golden file in its `tests/golden/` first.
  - Only the adapter crates (`sonoko-shoko`, `sonoko-prowlarr`, `sonoko-clients`, `sonoko-sonarr`, `sonoko-jellyfin`, `sonoko-artwork`, `sonoko-notify`) may depend on reqwest or talk to the network (tests may use it as a dev-dependency). `sonoko-decision` and `sonoko-parser` are pure, like `sonoko-franchise`.
  - Adapters are written against fixtures (`fixtures/<service>-<version>`) with a README saying where their shapes come from.
  - The Shoko adapter is tested against `fixtures/shoko-v6.0.1`; add a fixture for every new Shoko route or event.
  - Schema changes go in a new file in `crates/sonoko-store/migrations/`; never edit an applied migration.
  - `docs/app-notes.md` records where the app differs from the bible; keep it current.
- `ui/`: Sonarr's React UI, ported (upstream commit in `ui/UPSTREAM.md`). Yarn 1, Node 22.
  - Check: `cd ui && yarn install --frozen-lockfile && yarn typecheck && yarn lint && yarn stylelint && yarn build`.
  - Mark Sonoko changes in Sonarr's files with a `// Sonoko:` comment; put new components under `Series/Franchise/` and similar.
  - Leave Sonarr's unrouted pages in place unless the bible removes them; they come back with their backends.
  - New UI strings go in `ui/localization/sonoko-en.json` (it overrides Sonarr's `en.json`, which stays as upstream has it).

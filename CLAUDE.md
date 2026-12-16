# Sonoko

Read `docs/design-bible.md` first; it is the spec. One milestone per work session (bible, "Roadmap and milestones").

- `plugin/`: the Shoko companion plugin, C# on .NET 10 against `Shoko.Abstractions` 6.0.0.
  - Test: `cd plugin && dotnet test Sonoko.Plugin.slnx` (warnings are errors).
  - `Sonoko.Plugin.Core` must stay free of Shoko types and I/O; put logic there and test it with `FakeCatalog`.
  - Never change `PluginID` in `Sonoko.Plugin.csproj`.
  - `docs/plugin-notes.md` records where the plugin differs from the bible; keep it current.
- The Rust app (`crates/`, `ui/`) is not started yet. Follow the bible's backend stack and crate layout.

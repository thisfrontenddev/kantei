# NTE Companion

See [README.md](README.md) for what the project is, its layout and commands.

## repos/ is off context

`repos/` holds vendored third-party repositories (`repos/NTE_Assets`: 4 GB of
extracted game data and images). It is not part of this project's code:

- Do not read, search, lint, format, edit or review anything under it, and
  leave it out of builds, CI, tooling configs and file listings.
- The only things that touch it are `nte tables` (crate `nte-gamedata`),
  which reads a handful of its JSON tables to generate
  `crates/nte-engine/data/*.json`, and `scripts/update-assets.ps1`, which
  updates it from upstream. Go through those.
- If a task needs a value from the game data, extend the generator rather
  than reading the files by hand.

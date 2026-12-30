---
name: update-game-data
description: Bring Kantei up to date after a game update - fetch the new game data, read the generator's report, teach it a changed table, and check the diff. Use when the user says the game was updated, a new version or character is out, new names or pictures are missing, or when `nte tables` stops with "not in the shape the generator reads" or prints LARGE DROP.
---

# Update the game data

The game data is a clone outside the repository (`KANTEI_ASSETS`, else
`~/Projects/nte-assets`), shared by every worktree. Nothing in it is read or
searched by hand: look with `nte tables` (see the `game-data` skill). In Bash, first
`export PATH="$HOME/.cargo/bin:$PATH"`. Run from the repository root.

## 1. Fetch and generate

```
powershell -NoProfile -ExecutionPolicy Bypass -File ./scripts/update-assets.ps1
```

It moves the shared clone forward, pushes it to the private mirror (the
clone's remote `mirror`), runs the generator and writes the map
(`.claude/skills/game-data/map.md`). It commits nothing here: be on a
branch, not on `main`, for the generated files.

- "up to date" and no changed tables: upstream has not extracted the new
  game version yet. Tell the user and stop.
- "the mirror was NOT updated": the data is fine, the backup is behind. Tell
  the user; the next run pushes again.
- Other worktrees read the same clone: after an update, their
  `nte tables --check` says "out of date" until they have the new tables.

## 2. Read the report

- **It stopped: "not in the shape the generator reads".** No file was
  written. Each line names the table, the field, what was expected and what
  was found. Go to step 3.
- **`LARGE DROP`.** The files were written, but more than a tenth of the ids
  of one kind are gone from them (or all). Treat it as a mistake until you
  know why.
  - Data: the run compares with the files on disk, so a second run no longer
    says it. To see it again, put the old files back first
    (`git restore crates/nte-engine/data apps/desktop/src/assets/game/characters.json`).
  - Pictures: the old ones stay in the folder, so every run says it again.
    When the game really has them no more and the app does not use them,
    delete them there; then it stops.
- **`No name`, `no en text yet`.** Normal for new content: upstream's English
  often comes later. Add a fallback only for a name you know.
- **`Fallback unused`.** Delete that entry from the fallback file it names.

## 3. Fix the generator

1. Look at the table as it is now:
   `cargo run -q -p nte-cli -- tables --describe <table>` (add `--row <id>`
   for one row). A table that is gone: `--find "<words>"`.
2. Change the code that reads it (`crates/nte-gamedata/src/`) and the
   expected fields in `src/shape.rs`, both. Do not loosen the check just to
   get past it: a field that is really gone needs another source, or the
   user's decision to lose what it gave. One exception: when only a few new
   rows lack the field or hold `null`, and the code that reads it passes
   over such rows, change that field from `Always` to `Somewhere`.
3. Change the small tables in the tests to the new shape.
4. The clone is already updated, so run the script again with
   `-SkipFetch`, or run the two commands it runs:
   `cargo run -q -p nte-cli -- tables` and
   `cargo run -q -p nte-cli -- tables --icons apps/desktop/src/assets/game`.

## 4. Look at the diff

`git diff --stat -- crates/nte-engine/data apps/desktop/src/assets/game`,
then the diff itself, one file at a time (`kits.json` is long: read it in
parts). Expect mostly added lines. Look for:

- removed ids, and names that became another name;
- ranks, elements or abilities that disappeared from lines that stay;
- the new game version and the new `commit` in `source.json`.

The check cannot see a value that changed its meaning but not its kind.

## 5. Finish

`bun run check` must pass, and `cargo run -q -p nte-cli -- tables --check`
must say "up to date". Commit the generated files and the map. Tell the user what is
new, what has no name yet and what you did not verify. Installing the new
build is the user's decision (the `install` skill).

---
name: update-game-data
description: Bring Kantei up to date after a game update - fetch the new game data, read the generator's report, teach it a changed table, and check the diff. Use when the user says the game was updated, a new version or character is out, new names or pictures are missing, or when `nte tables` stops with "not in the shape the generator reads" or prints LARGE DROP.
---

# Update the game data

Nothing under `repos/` is read or searched by hand: look with `nte tables`
(see the `game-data` skill). In Bash, first
`export PATH="$HOME/.cargo/bin:$PATH"`. Run from the repository root.

## 1. Fetch and generate

The working tree must be clean, and the script makes a merge commit when
there is new data: be on a branch, not on `main`.

```
powershell -NoProfile -ExecutionPolicy Bypass -File ./scripts/update-assets.ps1
```

"up to date" and no changed tables: upstream has not extracted the new game
version yet. Tell the user and stop.

## 2. Read the report

- **It stopped: "not in the shape the generator reads".** No file was
  written. Each line names the table, the field, what was expected and what
  was found. Go to step 3.
- **`LARGE DROP`.** The files were written, but hold far fewer of something
  (more than a tenth less, or none). Treat it as a mistake until you know
  why. The run compares with the files on disk, so a second run no longer
  says it: to see it again, put the old files back first
  (`git restore crates/nte-engine/data apps/desktop/src/assets/game`).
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
   user's decision to lose what it gave.
3. Change the small tables in the tests to the new shape.
4. The fetch is already committed, so commit the fix and run the script
   again with `-SkipFetch`, or run the two commands it runs:
   `cargo run -q -p nte-cli -- tables` and
   `cargo run -q -p nte-cli -- tables --icons apps/desktop/src/assets/game`.

## 4. Look at the diff

`git diff --stat -- crates/nte-engine/data apps/desktop/src/assets/game`,
then the diff itself, one file at a time (`kits.json` is long: read it in
parts). Expect mostly added lines. Look for:

- removed ids, and names that became another name;
- ranks, elements or abilities that disappeared from lines that stay;
- the new game version in `source.json`.

The check cannot see a value that changed its meaning but not its kind.
Pictures the game no longer has stay in the folder; they are not deleted.

## 5. Finish

`bun run check` must pass, and `cargo run -q -p nte-cli -- tables --check`
must say "up to date". Commit the generated files. Tell the user what is
new, what has no name yet and what you did not verify. Installing the new
build is the user's decision (the `install` skill).

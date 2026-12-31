---
name: game-data
description: Find a value, a text or a picture in the game's data and bring it into Kantei. Use when a task needs something from the game files (an icon, an ability text, a table row, an element, a reaction), and always before opening anything in the game data's folder (nte-assets).
---

# Game data

The game data is not in the repository. It is one clone of
Waifus-Grace/NTE_Assets that the main checkout and every worktree share:
the folder `KANTEI_ASSETS` names, else `~/Projects/nte-assets`. `nte tables`
finds it by itself; `--assets <folder>` names another.

Start with `nte tables` (crate `nte-gamedata`): the folder is 4 GB of files,
and a search through it is slow and floods the context. In Bash, first
`export PATH="$HOME/.cargo/bin:$PATH"`, and run from the repository root.

## Look around

```
cargo run -q -p nte-cli -- tables --find "<words>"
cargo run -q -p nte-cli -- tables --describe <table>
cargo run -q -p nte-cli -- tables --describe <table> --row <id>
cargo run -q -p nte-cli -- tables --text "<words>"
cargo run -q -p nte-cli -- kit <character>
```

`--find` takes ONE argument: put several words in one pair of quotes.

## When that cannot answer

`nte tables` looks at `DataTable` and the game's texts. For the rest
(pictures, `DataTable_4N`, `Text`, a language's own file):

1. Read [map.md](map.md), the map of the folders.
2. List one folder, without its subfolders, to find the file. The Read,
   Grep and Glob tools need no permission there; a shell command can ask.
3. Open that one file. For a big one, read a part or search in that file
   alone.

Never search or list the whole folder, and never edit it: a hook refuses
the common ways to do it.

If `nte tables` says the game data is not there (a new machine), run
`powershell -NoProfile -ExecutionPolicy Bypass -File ./scripts/update-assets.ps1`.
It clones the folder (7.5 GB, several minutes), from the private mirror when
upstream is gone. A new worktree needs nothing: it reads the same folder.

## Bring it in

1. Find the table and the field with the commands above.
2. Teach the generator to read it: add a function in
   `crates/nte-gamedata/src/` (pictures are in `icons.rs`) and call it from
   `crates/nte-cli/src/main.rs`.
3. Run the generator:
   - data: `cargo run -q -p nte-cli -- tables` writes
     `crates/nte-engine/data/*.json`
   - pictures:
     `cargo run -q -p nte-cli -- tables --icons apps/desktop/src/assets/game`
4. Use the generated file from the app (`apps/desktop/src/lib/pictures.ts`
   for pictures). Never point the app at the game data's folder:
   builds and CI do not have it.
5. `bun run check`.

## Known places

- Element signs: table `Reaction/DT_ReactionElementTypeData`, field
  `ActiveReactionImage`. Ids look like `CHARACTER_ELEMENT_TYPE_NATURE`
  (that one is Anima): the id is not the name the player sees.

Say when the data and the game's own text disagree, and say when something
is a guess (for example: the Cycle gauge is not in the data we read).

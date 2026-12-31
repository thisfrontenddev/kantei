# The game data

The traffic names everything by internal id. Display names, ability texts,
damage ratios and icons come from the game's own files, which the community
project [Waifus-Grace/NTE_Assets](https://github.com/Waifus-Grace/NTE_Assets)
extracts after each patch. The steps to look in it, and to bring a value
into Kantei, are in the skills `game-data` and `update-game-data`. This file
holds the decisions.

## Where it is, and why

- **One clone outside the repository**, shared by the main checkout and every
  worktree: the folder `KANTEI_ASSETS` names, else `Projects\nte-assets` in
  the home folder. `nte tables` reads it by default, and `--assets <folder>`
  names another. `scripts\update-assets.ps1` clones it when it is missing.
- **It was in this repository once**, as a squashed git subtree at
  `repos/NTE_Assets`. The old commits still hold it, which is why a clone of
  this repository is large. The folder is 4 GB of files with a history of the
  same size, too much to carry in each worktree.
- **No licence.** Upstream has no licence file, and the content is the game
  publisher's. The folder stays out of anything that is published, and the
  mirror is private. The generated tables are excerpts of it.
- **A private mirror** on GitHub, `thisfrontenddev/nte-assets-mirror`, is the
  script's `-Mirror` default. The script pushes to it after each fetch. When
  upstream cannot be reached, the first run clones the mirror instead, and a
  later run leaves the folder as it is.
- **Builds, CI and tests do not need the folder.** The tables and pictures
  made from it are committed. `source.json` in `crates/nte-engine/data` holds
  the commit of the game data they were made from.
- **Long paths.** Some image paths are over 100 characters. The script clones
  with `core.longpaths`. Keep the folder at a short path.
- **Claude never searches, lists or edits the folder** (CLAUDE.md). A hook
  refuses the common ways to do it. The allow rule for the Read tool names
  the usual place only. `.claude/skills/game-data/map.md`, written by the
  script, is a short map of the folders for the rare time one file has to be
  opened by hand.

## The generator rule

**A value from the game data enters Kantei through the generator, never by
hand.** `nte tables` (crate `nte-gamedata`) reads the folder and writes the
tables the app embeds to `crates/nte-engine/data`, and `nte tables --icons`
copies the pictures the app shows. Every name is resolved through the
language file (`--language` picks another). The files are written one id per
line in a fixed order, so a patch shows up as a readable diff. A hand-copied
value has no source to check against the next patch, and the review treats
one as a blocker (REVIEW.md).

Two guards protect the generated files against a game update that changes
the tables themselves. The steps that follow each are in the skill
`update-game-data`.

- **A changed shape stops the generator.** Before it writes anything, it
  checks every table, field and text key it reads
  ([`shape.rs`](../crates/nte-gamedata/src/shape.rs)). It names all that
  does not fit at once, and writes no file.
- **A large drop is reported.** The generator compares the new ids of each
  kind with the files on disk. When more than a tenth of them are gone, or
  all of them, it says so and still writes the files. A second run compares
  with the new files, so it no longer says so. Pictures differ: a picture
  the game no longer has stays in the folder. The drop is told on every run
  until that picture is deleted there.

Neither guard sees a value that changed its meaning but not its kind. That
is what reading the diff is for.

## The fallback files, and the override

**Upstream's English trails its data tables.** A new character has rows in
the tables before the English text names them. A Chinese client's data can
hold a kit in Chinese only. Two files in `crates/nte-engine/data` are kept by
hand to bridge that. `nte tables` says which of their entries the game data
caught up with, so the entry can be deleted:

- `names.fallback.json` names ids the tables list but the text does not
  name. A name in it came from asset paths in a capture, or from community
  sites, so these are the least certain names. The ranks come from the
  game's tables.
- `texts.fallback.json` holds English for text keys the game data has in
  Chinese only. The generator uses it only where the language's own file has
  nothing. Names and row labels in it are the English client's, as two sites
  that reproduce its text give them. Descriptions are our own translation.
  Formulas are the data's own text. `nte kit` says so above such a kit.

**A `names.json` in the data folder** adds or corrects display names without
a rebuild. It has the same format as the generated one, and its entries win.
Ids are matched without regard to letter case, as the game does: the pull
history says `Fashion_Glide_1036`, the game's item table `Fashion_glide_1036`.

Some readings of the tables are Kantei's own: a board's name comes from the
interface text, not from an item table. A glider skin or outfit also says
whose it is, read off its id. Cosmetics carry the game's own rank.

## Character kits

A capture names an attack by its animation section (`Branch1`) and each hit
by its gameplay effect (`GE_Player_Zankou_Branch1_Damage`). What the attack
is meant to do is in the character's kit, so `nte kit <name>` is read before
a character's hits. It prints, in the game's own words:

- each ability's parts and titles.
- the damage ratios, with how the figures add up and the effects that carry
  them.
- the glossary terms the texts use.
- the character's element and the Esper Cycle reactions it takes part in.

The effect names contain the section names of the wire, so the kit links the
two by name. The kit holds how the ratios combine and which effects carry
them, not their figures per level.

# Kantei

A desktop companion for _Neverness to Everness_: record what the game sends over
the network, work out what the messages mean, and build tools on top of that
knowledge (damage history, a HUD, pull tracking, build simulation).

This is the proof of concept. It captures and stores the game's traffic and
gives you a workbench for reading it. Nothing game-specific is decoded with
confidence yet; that is the next stage and it needs real captures.

## Ground rules

The app is **passive by design**:

- it never injects into the game, reads its memory, or opens a handle to it;
- it never sends, changes or blocks a packet;
- the overlay is a separate window kept right above the game's, not
  something drawn inside the game, so it needs the game in borderless or
  windowed mode. It never takes a click or the keyboard;
- to hide the overlay while the game hides its own interface, it reads a
  small rectangle of the screen (80 by 56 pixels at 1440p, where the game's
  chat bubble is) about twelve times a second, the way a screenshot does;
- the optional fight recording grabs the desktop from outside, the way
  streaming software does;
- to show your inputs next to the traffic, it asks Windows which of a dozen
  keys are down (`GetAsyncKeyState`, no keyboard or mouse hook), and only
  while the game's window is in front. Alt, the left button and the cursor's
  place are also read while the overlay shows, to move its widgets. It never
  sends a key or a click.

The game ships with a kernel anti-cheat (ACE). Passive capture from outside the
process is the least intrusive approach available, but whether the publisher
tolerates third-party tools of this kind is **not confirmed**. Use it on your own
account at your own risk, and read the terms of service before sharing anything
built on it.

Captures contain your account's traffic. They stay on this machine, and
`*.pcap` and `*.sqlite` are git-ignored. Look through a capture before sharing it.

## What works today

| Area                                                                                                                                                                            | State                                                                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Live capture of the game's UDP/TCP traffic (IPv4)                                                                                                                               | Built; needs administrator rights                                                                                                                                                                                                                                   |
| Game-only filtering (by the ports `HTGame.exe` owns)                                                                                                                            | Built                                                                                                                                                                                                                                                               |
| Capture files (`.pcap`, opens in Wireshark) and session history                                                                                                                 | Built                                                                                                                                                                                                                                                               |
| Packet table, hex view, bit-shifted string finder, traffic chart                                                                                                                | Built                                                                                                                                                                                                                                                               |
| Overlay over the game: in combat or not, and where you are                                                                                                                      | Built, on by default; see "Overlay" for what was checked                                                                                                                                                                                                            |
| Location: open world, which instance and difficulty, or which world boss's arena (`nte fights`, overlay, fight log)                                                             | Works live for a Console instance (Clock Tricks, Sculpture Gallery); a "Beyond the Rails" stage was read live on entering, but no fight there has been seen live yet. A world boss's arena (Nestbound Bird) is read from the two recorded visits, not seen live yet |
| Pull-history request recognizer                                                                                                                                                 | Matched 80 of 80 pages in a real capture                                                                                                                                                                                                                            |
| Pull-history decoder (`nte pulls`)                                                                                                                                              | Decodes 80 of 80 real pages; see caveats below                                                                                                                                                                                                                      |
| Pull-history page count (how many pages the game lists)                                                                                                                         | Confirmed: 475 announced, 475 pages paged                                                                                                                                                                                                                           |
| Stored pull history, merged across captures, updated live                                                                                                                       | Built; stored 475 pages live in a real capture                                                                                                                                                                                                                      |
| Pulls page: history, pity and Points Gift counters                                                                                                                              | Built; shows the stored history                                                                                                                                                                                                                                     |
| Automatic capture while the game runs (Settings)                                                                                                                                | Run with the game: starts on launch, ends on exit                                                                                                                                                                                                                   |
| Start with Windows, notification-area icon, single copy                                                                                                                         | Built; the sign-in task is **untested**                                                                                                                                                                                                                             |
| The game's own board counters (pity, Points Gift, roll totals)                                                                                                                  | Decoded and shown on Pulls; read from 2 logins, no roll between                                                                                                                                                                                                     |
| Mystery Box request recognizer                                                                                                                                                  | From community notes, **unverified**                                                                                                                                                                                                                                |
| Game channel framing: packets, messages, remote calls (`nte calls`)                                                                                                             | Built; 11,072 of 11,076 real packets split exactly                                                                                                                                                                                                                  |
| In combat or not (`nte fights`, header indicator during a capture)                                                                                                              | Works live: the running app saw real fights start and end as they happened. In one instance fight the game sent no enter call, and the fight was noticed at its first hit instead                                                                                   |
| Record fights (debug setting: a screen recording per fight)                                                                                                                     | Works: the installed app recorded a real fight from its first hit to 3 s after its end                                                                                                                                                                              |
| Hits: who hit whom, damage, health left, max health (`nte hits`)                                                                                                                | Decoded from capture files: all 1,251 server answers in six captures read to the last bit, and six numbers read off a fight video match. Not in the running app yet                                                                                                 |
| What dealt a hit: the game's damage effect, named in the hit report (`nte hits`, overlay, fight log)                                                                            | Decoded: all 843 hits by characters in five captures carry the effect's number, and the game data names every one. Shown by the kit's word for it ("Flickering Shadow") where the kit has English text, else by the effect's own name                               |
| Overlay damage meter per fight (with what each enemy took from an action) and keys held                                                                                         | Works live: see "Overlay". The per-enemy lines are new and not seen on the game yet                                                                                                                                                                                 |
| Fights page: every fight kept, videos or not, with its damage by character, attack, enemy and time, and a timeline of key presses, skill calls and hits (the app and `nte log`) | Built and checked on 13 fights the app had logged and on the captures 11 of them came from: see "Fights page". Redesigned since, with the map; not run in the installed app yet                                                                                     |
| Enemy names: which monster a hit's target is (`nte hits`, overlay, fight log)                                                                                                   | From the spawner, the instance stage or the boss arena: every target named in five captures (open world, Sculpture Gallery, "Beyond the Rails", Nestbound Bird), 10 of 39 in two others. Not seen live yet                                                          |
| Character kits: the game's ability texts and damage ratios (`nte kit`)                                                                                                          | Generated from the game data for 35 characters; Nitsa and one other have no English text in it yet                                                                                                                                                                  |
| Critical hits (`nte hits`, fight log)                                                                                                                                           | Decoded from capture files: 38 hits compared with a fight video, 29 critical and 9 not, by three characters, all agree. Not in the overlay yet, not seen live                                                                                                       |
| The enemy's Break bar: what a hit took, what is left, the Break (`nte hits`, fight log)                                                                                         | Decoded from capture files: each of 72 attacks always takes the same amount, and one value was measured on the video. Not in the overlay yet, not seen live                                                                                                         |
| Combat: other attribute changes, buffs                                                                                                                                          | Found in the traffic, **not decoded**                                                                                                                                                                                                                               |
| Drift reports: traffic that no longer matches what the app reads (`nte drift`, header line, Settings)                                                                           | Built for eleven shapes; checked on synthetic traffic with one call number moved. No real capture with a changed game build seen yet                                                                                                                                |
| Damage meter, HUD, build simulation                                                                                                                                             | Not started                                                                                                                                                                                                                                                         |

"Load sample" in the app, and `nte sample`, produce **synthetic** traffic for
trying the interface. It is not game data. The sample holds one fight written
as the game writes it, so that `nte fights`, `nte hits` and `nte drift` read
it.

## Layout

```
crates/
  nte-capture    raw-socket capture, IPv4/UDP/TCP parsing, pcap read/write,
                 process-to-port attribution
  nte-protocol   Unreal bit-stream reader/writer, string scanner, recognizers
                 (pull history, board counters, fight state, instance)
  nte-store      SQLite store with append-only migrations
  nte-engine     ties the above together: capture thread, packet ring,
                 statistics, sessions. The UI and CLI both sit on this
  nte-gamedata   builds the name tables and character kits from
                 the game data (`nte tables`)
  nte-cli        `nte` command-line tool
apps/desktop
  src-tauri      Tauri 2 shell: thin commands over nte-engine
  src            React 19 + TypeScript + Tailwind 4 interface
scripts          install and update helpers
.claude          Claude Code: skills, agents, and hooks that stop common mistakes
```

Everything that matters lives in the Rust crates and is testable without a
window. The desktop shell only forwards calls.

### The shape of the data

The same data passes through the database, the app and the pages. `bun run
check` fails when they disagree:

- **App and pages.** The types of what the pages are sent are written once, in
  Rust. `bun run types` makes `apps/desktop/src/lib/wire.ts` from them (with
  the crate `ts-rs`), and `types.ts` passes them on. To change a field, change
  it in Rust, run `bun run types` and follow the type errors in the pages. The
  test in `src-tauri/src/wire_types.rs` compares the file with the Rust types
  and names each field that differs. Which command returns which type is still
  written by hand in `backend.ts`. `bun run types` builds the desktop crate, so
  a new clone needs `bun run web:build` once before it.
- **Database versions.** A test in `nte-store` upgrades a database of every
  older version, with rows in every table, and compares every value. A new
  entry in `MIGRATIONS` needs rows in `ROWS` next to that test, with a value in
  every new column, and its fingerprint in `SHIPPED`: an edit to a shipped
  entry fails. An entry that
  changes stored values on purpose needs an exception there.
- **Stored fights.** Their records are JSON, as the version that stored them
  wrote it. `crates/nte-engine/tests/stored_fights.rs` keeps a made-up record
  of each older shape and checks that it opens with all it holds. A field
  added to a record is an `Option` or has a default; one that is renamed keeps
  its old name as an alias.
  A record that cannot be read at all hides no other: the list leaves it out
  and the Fights page and `nte log` say how many were. It is never
  overwritten, and while it is locked the clean-up keeps every video that
  could be its, for good; delete those by hand in the recordings folder.

## Requirements

- Windows 10/11
- Rust (stable; pinned by `rust-toolchain.toml`) with the MSVC build tools
- Bun 1.4+
- WebView2 runtime (preinstalled on Windows 11)
- Optional: `ffmpeg` on `PATH`, for the "Record fights" debug setting

Keep the checkout at a short path such as `C:\dev\kantei`. Deep paths
push build outputs past Windows' 260-character limit and both the linker and
the TypeScript tooling fail.

## Commands

```powershell
bun install            # once

bun run dev            # desktop app with hot reload
bun run build          # release build and installer
bun run web:dev        # interface only, in a browser, on simulated data

.\scripts\refresh-test-data.ps1         # copy the installed app's data to data\test
.\scripts\start-test-app.ps1            # this checkout's app on that copy, next to the installed one
.\scripts\start-test-app.ps1 -Seed long # the same on made-up data

bun run check          # everything CI runs
bun run lint           # Biome
bun run typecheck
bun run types          # the pages' types, made anew from the Rust ones
bun run test:web       # Vitest
bun run test:hooks     # the guards for Claude Code, see below
bun run test:scripts   # update-assets.ps1, in a made-up repository
bun run test:rust      # cargo test
```

Command-line tool:

```powershell
cargo run -p nte-cli -- doctor                # can this machine capture?
cargo run -p nte-cli -- capture               # record the game until Ctrl+C
cargo run -p nte-cli -- capture --all         # record every process
cargo run -p nte-cli -- capture --stop-file <file>   # ends when <file> appears
cargo run -p nte-cli -- inspect <file.pcap> --interesting
cargo run -p nte-cli -- sessions
cargo run -p nte-cli -- calls <file.pcap> --from 185 --to 215   # remote calls in a time window
cargo run -p nte-cli -- fights <file.pcap>    # when each fight started and ended
cargo run -p nte-cli -- hits <file.pcap>      # every hit, fight by fight, with totals per character
cargo run -p nte-cli -- hits <file.pcap> --fight 2 --limit 0 --csv exports/hits.csv
cargo run -p nte-cli -- log                   # the stored fights, newest first
cargo run -p nte-cli -- log 12 --json exports/fight.json   # one fight; its whole record to a file
cargo run -p nte-cli -- log 12 --reread       # its hits again from its capture; without a number, every fight's
cargo run -p nte-cli -- kit Zankou            # what the game says a character's abilities do
cargo run -p nte-cli -- record-fights on      # the debug setting; `off`, or nothing to show it
cargo run -p nte-cli -- record <out.mkv>      # 4 s test video of the game's monitor
cargo run -p nte-cli -- share <video>         # a recording as MP4, plus a small copy to send
cargo run -p nte-cli -- pulls                 # stored pull history and what is missing
cargo run -p nte-cli -- pulls --limit 0 --csv exports/pulls.csv
cargo run -p nte-cli -- pulls <file.pcap>     # the pages of one capture file only
cargo run -p nte-cli -- drift                 # where the traffic did not match what the app reads
cargo run -p nte-cli -- drift <file.pcap>     # the same, read anew from one capture file (--keep stores them; a second --keep of one file adds its counts again)
cargo run -p nte-cli -- sample out.pcap --move-call 822=823   # synthetic traffic with a call moved, for `nte drift`
```

### Working with agents

`.claude/` holds what Claude Code needs to take a card from the board to a
merged PR, without the user. `CLAUDE.md` gives
the ticket flow; [docs/agentic-workflow.md](docs/agentic-workflow.md) gives
the research behind it, the comparison of the methods that were tested, and
the measured results.

| Part                  | Where                              | What it does                                                                                                                                                                         |
| --------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Skill `start-ticket`  | `.claude/skills/start-ticket`      | takes a card, moves it to doing, puts the worktree on `kantei-<n>-<name>` from `origin/main`, plans                                                                                  |
| Skill `finish-ticket` | `.claude/skills/finish-ticket`     | check, PR, wait for CI without polling, review by a second agent, rebase, merge when CI passed and the review said ready, card to done with the report                               |
| Skill `review`        | `.claude/skills/review`            | three reviewers that did not write the change, a verifier, only confirmed findings are shown or posted                                                                               |
| Skill `write-card`    | `.claude/skills/write-card`        | the card template: title as a result, Goal, Done when, Limits, priority, tags; a finding of an agent is a proposal (`human`, tag `proposal`, a dedupe key) until the user accepts it |
| Agents                | `.claude/agents`                   | `code-reviewer` (bugs), `rules-reviewer` (the written rules), `test-reviewer` (Done when and tests), `finding-verifier`, `design-reviewer` (pages), `capture-reader`                 |
| `REVIEW.md`           | repository root                    | what counts as a finding, the severities, the checks for a change written by an agent                                                                                                |
| PR template           | `.github/pull_request_template.md` | Card, Change, Checked (each command and its result), Not checked, Done when                                                                                                          |
| Skill `dispatch`      | `.claude/skills/dispatch`          | the scheduled run that picks the next card, leases it and starts its thread in a worktree; the limits are in `scripts/dispatch/dispatch.mjs`; a file `PAUSE` stops it                |

### Several worktrees at the same time

One card is one worktree, and two or three of them build, preview and test
at the same time without touching each other:

- **Setup.** The T3 project makes a worktree for each new thread, from
  `origin/main`, and runs `bun scripts/setup-worktree.ts` in it (the
  project's "run on worktree create" script): `bun install`, the link to the
  copy of the real data (below), `bun run web:build`, then
  `cargo build --workspace --all-targets`. Run it by hand in a worktree made
  another way; it is safe to run again.
- **Build folder.** Each worktree builds in its own `target`. Never share
  one between worktrees (`CARGO_TARGET_DIR`): on 2026-12-30, with cargo
  1.101, a shared folder gave one worktree the other one's program. Measured
  on 2026-12-31 (32 cores, dependencies already downloaded): the first
  `cargo build --workspace --all-targets` of a new worktree took 58 s, the
  setup script as a whole 64 s. `sccache` 0.23 was tried and not kept: 73 s
  with an empty cache, 53 s with a warm one (38 % hits: binaries, proc
  macros and incremental crates are never cached).
- **Ports.** The page takes the first free port from 1420
  (`scripts/ports.ts`), so the preview of a second worktree is on 1421;
  Vite prints the address. `bun run dev` (`scripts/dev.ts`) tells Tauri the
  same port; `bun run dev -- --test-data <folder>` opens the app in its test
  mode. A preview tool that sets `PORT` is obeyed (`autoPort` in
  `.claude/launch.json`). Vite allows one preview per worktree. The test
  app's `-Port` takes the next free one when the one asked for is taken, and
  says which.
- **The copy of the real data.** One copy serves all worktrees: `data\test`
  in a worktree is a junction to the main checkout's `data\test`, made by
  the setup script and by `refresh-test-data.ps1` when it is missing. A
  worktree with a `data\test` folder of its own keeps it. The test app
  holds a lock per folder, so one worktree at a time opens the copy. The
  seeds are not shared: each worktree writes them to its own
  `data\seeds\<name>`, outside the link. A test app of a branch that
  changes the database upgrades the copy: refresh it before an older branch
  opens it. Removing the worktree removes the link, not the copy (checked
  with `rm -rf`, `Remove-Item -Recurse`, Node's `rmSync` and
  `git worktree remove`).
- **Checked on 2026-12-31** with two worktrees: a preview in each (1420 and
  1421, both answered), then `bun run check` in both at the same time while
  the previews stayed open (both passed, in 101 s and 102 s, and both
  previews still answered after). With 1420 and 1421 taken,
  `bun run dev -- --test-data data/seeds/short` put the page on 1422
  and the app's WebView loaded `http://localhost:1422/`.
  `bun run test:scripts` tests the link and the free port in a made-up
  repository.

### Guards for Claude Code

`.claude/settings.json` starts four small scripts (with Bun) around Claude's
tool calls, in the main checkout and in every worktree:

| Script              | When                             | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `guard.mjs`         | before a tool                    | refuses broad searches over the game data's folder, changes to it, and any way into the installed app's data except its `app.log`; at a `git commit`, refuses data files and runs the lint first; refuses a commit, merge or push on `main`, a push to `main`, a force push and `--no-verify`; allows `gh pr merge <n> --squash --delete-branch` only when CI passed on the head and the review summary for that head says ready, and refuses the other known forms of a merge |
| `format.mjs`        | after a file edit                | formats the file with biome and sorts its imports                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `session-start.mjs` | at the start, after a compaction | tells the agent where the card's work stands: branch, card, uncommitted files, whether `origin/main` moved, the PR and its CI, and the next step                                                                                                                                                                                                                                                                                                                               |
| `stop.mjs`          | at the end of a turn             | on a card's branch with an open PR, holds the turn one time per state while CI runs or is red, and one time when CI passed and the review, the merge or the card's close can be missing                                                                                                                                                                                                                                                                                        |

- `nte` and the desktop app use the installed data when no folder is given, so
  `nte log`, `pulls`, `sessions`, `inspect`, `capture`, `record-fights` and
  `bun run dev` are refused without `--data-dir` or `KANTEI_DATA_DIR`. The copy
  in `data/test/` is free to use.
- Data files are databases, captures, videos, logs and everything in `data/`
  and `exports/`. The small captures in `crates/**/fixtures/` may be committed.
- An edit or a write of a file named `CLAUDE.md` is not refused: the guard
  adds a note that names the skill `write-claude-md`, which holds the rules
  for these files. A `gh pr create` gets a note that names the next steps of
  `finish-ticket`: wait for CI, review, merge, card to done. A `gh pr merge`
  that the guard allows gets a note that names the last step: the card to
  done with the report.
- GitHub also protects `main`, with the ruleset `.github/rulesets/main.json`.
  A change to `main` needs a PR and green CI on an up-to-date branch. GitHub
  refuses a force push and a deletion of `main`. It does not read the
  review: the guard does that. Before `gh pr merge <n> --squash --delete-branch`
  it asks `gh pr view <n>` and allows the merge only when every check passed
  on the head and the newest comment with `<!-- kantei-review -->` is for
  that head (its `Head:` line is the head; without that line: it names the
  head, or was posted after it) and says `Verdict: ready`. Else it refuses
  and prints the reason. Every other form of a merge, `gh api` with `PUT` on
  `/merge`, the GraphQL mutations `mergePullRequest` and
  `enablePullRequestAutoMerge`, and the MCP merge tool go around this check:
  the guard refuses the first three, the fourth is never used (kantei#51).
  The guard does not know every way to merge: a new one is a hook change.
  `KANTEI_HOOK_PR_JSON` in the environment of the hook (not an assignment in
  the command) names a file that stands in for the answer of
  `gh pr view`, for the tests. `scripts\protect-main.ps1` applies the
  ruleset again at any time and shows the rules in effect; `-Show` only
  shows them.
- The ticket flow rules follow the branch of the checkout the command runs
  in, also after a `cd`, a `git -C` or a `git switch` earlier in the same
  command. After a rebase, `git push --force-with-lease` is allowed on the
  card's branch; `--force` is not.
- `stop.mjs` asks `gh pr view` once per turn on a card's branch, with a time
  limit of ten seconds. Without `gh`, or without a PR, it holds nothing. A
  state (commit and CI result) holds the turn one time only, so a session
  is never kept in a loop.
- **They catch mistakes, not every command.** The guard reads the command's
  text: a script file, or a path put together by a program, gets past it. When
  it is not sure, it lets the command through. A hook that fails by itself
  shows a notice and stops nothing.
- They only watch Claude. A commit from your own terminal is not checked.
- The lint looks at the files of the commit. Without `node_modules` (a new
  worktree before `bun install`) there is no lint and no formatting.
- A listing of the installed data or of a folder of the game data is fine, also
  sorted or counted. Piped into something that opens the files, it is refused.

The rules are in `.claude/hooks/rules.mjs` and `flow.mjs`, their tests in
`hooks.test.mjs` next to them (`bun run test:hooks`, part of `bun run check`).

## Testing with real data

The installed Kantei holds the real fights and is not for trying things out.
Two scripts make a safe place next to it; both work while it runs and records.

**`refresh-test-data.ps1`** copies its database to `data\test`, which git
ignores. SQLite makes the copy, so fights that are only in the "-wal" file are
in it. The source is opened with nothing written next to it, not even SQLite's
helper files. In the copy, every path into the installed app's folder is
changed to lead into `data\test`, and automatic capture and recording are off.
`-Captures 1` and `-Videos 1` also copy that many files, in place of the ones
copied before; without them, those stay. The copy holds account identifiers:
never commit or share it.

**`start-test-app.ps1`** builds the app and starts it as
`kantei.exe --test-data <folder>`. In this mode (`src-tauri/src/test_mode.rs`):

- it refuses the installed app's folder, also through a junction, a hard link
  to its database or a network name, and has its own lock and its own
  interface storage, both for each folder (`webview` in it);
- it never captures or records, has no overlay and no notification-area icon,
  and does not read keys or the screen (the header still says whether the game
  runs);
- it deletes no videos and leaves the sign-in task alone.

Without the flag, the same program is the ordinary app: always start a test
build through the script. An argument the app does not know is an error, so a
misspelt flag does not open the real data. While the game runs, the window
opens behind all others and does not take the keyboard. `-Port 9333` lets `scripts/test-data/look.ts` press, measure and take
pictures in it without the mouse.

**Made-up data** covers what the real data may not have, and is all that
automatic tests and committed files use. The sets are `SEEDS` in
`apps/desktop/src/lib/mockFights.ts`; `-Seed <name>` opens one in the test app
and `bun run web:dev` shows it at `/?seed=<name>`:

| Seed    | What it has                                                                |
| ------- | -------------------------------------------------------------------------- |
| `empty` | No database at all, a first start                                          |
| `old`   | The first build's database and fight logs (test app only)                  |
| `gaps`  | Missing values: no end, no names, no place, no critical hits or Break bars |
| `quiet` | Fights without damage                                                      |
| `short` | One fight of three seconds                                                 |
| `long`  | One of twenty minutes                                                      |
| `crowd` | One with more than fifty enemies                                           |
| `mixed` | One of each kind, and pulls                                                |

The seeds are written in the database shape of 28 December 2026
(`scripts/test-data/schema-6.sql`) and stay in it, so opening one also tests
the upgrade.

Checked on 28 December 2026, with the installed app recording the game
meanwhile: the copy had the fight that was still only in the "-wal" file, and
all files in the installed folder kept their size, date and content, except the
capture being recorded. Every command that captures, creates the sign-in task
or restarts as administrator was called in the test app and refused, and a
video dated 2020 was kept. The start behind the game was watched too: the
keyboard stayed where it was. `bun run test:scripts` tests the copy on made-up
folders. Not checked: the test app started as administrator,
and "Open video" and "Show in Explorer" in it.

## Pull history

The game only sends the history pages you open, five entries per page, newest
first. The app stores every page it sees and tells you which ones are still
missing: start a capture, open the history in game and page through it.

Each entry has a time, banner, pool, reward id, a quantity, and any bonus
items. The record layout was checked against the in-game history (page 1
matched row for row).

### Stored history

Pages are merged into `companion.sqlite` (tables `pull` and `pull_sync`), one
history per kind of board, so the history survives the capture files and grows
across captures:

- **During a capture** each page is stored within about a second of arriving,
  from the app or from `nte capture`. The Pulls page reads the store again
  every two seconds while it is open.
- **Older captures** are read once, the first time the history is asked for.
- **The game's page count.** When the history opens, the game asks the server
  how many pages it has, just before requesting page 1 (it is the "1 / 475"
  the game shows). The app reads that number, so it can say which in-game
  pages are still to open ("open pages 81 to 475") and recognise the last page
  even when it is full.
- **Gaps.** Where two stretches of pages cannot be proven to follow one
  another, the history keeps a mark between them ("entries may be missing
  here") and every count that crosses it is shown as a minimum. A mark goes
  away when the pages across it are seen in one capture.
- **Rescan.** `nte pulls --rescan` reads every recorded capture again, for
  use after an update that reads more from the same traffic. Nothing stored
  is lost by it.
- **Changed history.** Fresh pages win: stored entries that disagree with
  pages seen now are replaced.

The app never requests pages itself. It only listens (see Ground rules):
asking for a page would mean sending forged packets on the game's connection.
So "fetching what is missing" means the app tells you which pages to open, and
stores them as you do.

Merging is exact when two stretches share an entry at the start of a second
(all entries of one multi-roll share a timestamp). When they only meet inside
one such group, they are joined by their longest overlap, which could be wrong
if a multi-roll holds repeated identical runs; page through in one capture to
avoid relying on it. The merge logic and its tests are in
`crates/nte-engine/src/pull_cache.rs`.

### Names and ranks

The traffic names rewards by internal id (`1078`, `fork_Prokaryon`). Display
names and ranks come from a table built into the app
(`crates/nte-engine/data/names.json`). To add or correct entries without
rebuilding, create `names.json` in the data directory with the same format;
its entries win:

```json
{ "1074": { "name": "Display name", "rank": "S" } }
```

Ids are matched without regard to letter case, as the game does (the pull
history says `Fashion_Glide_1036`, the game's item table
`Fashion_glide_1036`).

The built-in table is generated from the game's own data files (see
[Game data](#game-data)): 2,269 ids as of game version 1.6.6. Characters, arcs and items take their name and rank
from the game's item tables; boards (`Lottery_YeErMu` is "Android Dreams")
take theirs from the interface text. A glider skin or outfit also says whose
it is ("Scarlet Sash (Zankou glider skin)"), which is read off its id.

Four ids come from the hand-kept `names.fallback.json` instead, because the
game data's English text is older than Nitsa: `1078` is named from asset paths
in our own capture (`/Game/Characters/Player/078_Nitsa/`); her board
(`Lottery_Nixia`, "Theory of Fluidity"), glider skin ("Flights of Fancy")
and outfit ("Indigo Moon") come from community sites
([ntebuild.com](https://www.ntebuild.com/characters/nitsa/skins),
icy-veins.com), so they are the least certain entries. Their ranks do come
from the game's tables, which already list them.

The 63 names kept by hand before the generator existed all came out the
same. Two things changed: cosmetics now carry the game's rank (glider skins
A, outfits and liveries S), and liveries use the game's own item name
("Nightplume - Livery", was "Nightplume (Yesteryear livery)").

`nte pulls` lists the ids it has no name for.

### Pity

The game's rule text for limited boards (version 1.6.6) says: the featured
S-rank character is guaranteed within 90 rolls, the board's rate goes up after
70 rolls without one, all limited boards share that counter, and every 10 rolls
grant a Points Gift. The engine therefore counts dice rolls between S-rank
characters across boards, the rolls since the latest one, and the rolls since
the latest Points Gift (`summarize` in `crates/nte-engine/src/pulls.rs`). Both
`nte pulls` and the app's Pulls page show those numbers. They are counts from
the history; the game's own counters, when a capture has seen a login, are
shown beside them (next section). Untested: how the game records a character granted by the
90-roll guarantee.

### The game's own counters

The server sends the board state once, in the login data, so a capture has to
be running when the game logs in to contain it (automatic capture does that).
`crates/nte-protocol/src/boards.rs` decodes it, the database keeps the latest
one per kind of board (`board_state`), and both `nte pulls` and the Pulls page
show it beside the counts made from the history, saying whether the two agree.
The numbers are as old as the login they came with: rolls made since are only
in the history. A database from before this is upgraded on first use, and
every recorded capture is read once more for it.

`FMonopolyMapData`, one entry per board kind, 21 bytes after the names:

| Field (little-endian) | `CardPool_Character` (limited) | `CardPool_NewRole` (permanent) |
| --------------------- | ------------------------------ | ------------------------------ |
| i32                   | 2                              | 40                             |
| i32                   | 3046                           | 529                            |
| i32                   | 6                              | 9                              |
| i32                   | 3046                           | 529                            |
| u8                    | 0                              | 1                              |
| i32                   | 281                            | 36                             |

Reading, from one capture:

- The first number is the rolls since the latest S-rank character. For the
  limited boards it is 2, which is what the engine counts from the history.
  The permanent board's 40 cannot be checked: its history was never captured.
- The second and fourth are the rolls ever made on that kind of board.
- The third is the Points Gift progress: 6, as counted from the history, and
  in both columns it equals the total modulo 10.
- The flag and the last number are unexplained.

A second login the same day, recorded by an automatic capture, carried the
same numbers for both boards and was stored as it arrived. No roll was made in
between, so it shows the block is read reliably but not which number is which.
A login after a known number of rolls would settle that; until then the labels
rest on the agreement above.

`FMonopolyLotteryGiftData` lists every board with its own roll count, written
before the board's name. All nine boards in the stored history agree exactly
with the dice rolls counted from it:

| Board              | Server | History |
| ------------------ | ------ | ------- |
| `Lottery_ZhenHong` | 372    | 372     |
| `Lottery_Yiluoyi`  | 427    | 427     |
| `Lottery_Canhong`  | 333    | 333     |
| `Lottery_LingKe`   | 70     | 70      |
| `Lottery_HeiYu`    | 420    | 420     |
| `Lottery_MingYin`  | 65     | 65      |
| `Lottery_YeErMu`   | 131    | 131     |
| `Lottery_Exe`      | 22     | 22      |
| `Lottery_Nixia`    | 292    | 292     |

Four older limited boards have counts and no history: `Lottery_Nanali` 124,
`Lottery_Xun` 374, `Lottery_AnHunQu` 406, `Lottery_Kaesi` 10. With them the
limited boards add up to 3046, the total above. So the in-game history does
not reach back to the first roll: 914 of 3046 limited rolls are older than its
oldest entry. These per-board counts were read by hand; the code does not
decode them (the list spans several packets).

The total has one consequence for the counts. When a history with nothing
missing holds fewer dice rolls than the game's total, the stretch up to its
oldest S-rank character began before the history does, so it is shown as a
minimum ("at least 29") and left out of the average.

`UpGuaranteeCnt` also appears in the login data, next to `SelectForkPoolID`,
so it most likely belongs to the arc ("fork") board. Its value was not read.

### Pulls page

The desktop app's **Pulls** tab shows the stored history: how many of the
game's entries are stored and which pages to open for the rest, the counters,
the rolls each S-rank character took, and the full list with filters and gap
marks. It refreshes on its own while a capture runs. The picker can also show
the pages of a single capture, as they were.

### Still unconfirmed

- What -1 means as the first number of a record. `nte pulls` shows it as
  `chase` ("Chase Reward"), following nte-exporter's notes; in the first
  capture every such row is Warp Piece x30. Not checked against the game.
  (0, shown as `points`, is settled by the data: in the first capture those
  rows come exactly every 10 dice rolls, 35 times out of 36, and are all A-rank
  arcs or characters, which is the game's Points Gift rule.)
- The time zone of the timestamps. They are printed exactly as sent.
- The page-count exchange also returned 533 for a second request whose board
  number is 0. What that board is, is unknown (perhaps every board together).
- When the game drops old entries. It does drop them: on 27 December 2026 the
  limited boards went back to 8 July 2026, and the server's roll counts show
  914 older rolls (see "The game's own counters"). The rule, whether by age or
  by number of entries, is unknown.
- One second in the stored history holds 13 entries where a ten-pull gives at
  most 12; probably two pulls in the same second, not checked.
- Only the limited character board has been captured. The permanent board
  probably uses the same layout; that is untested.

## Capturing

Live capture uses a Windows raw socket, which needs an **administrator**
terminal (or the "Restart as administrator" button in the app). No driver is
installed.

1. Start the app (or `nte capture`) elevated and press Start.
2. Launch the game from its launcher.
3. Packets appear once `HTGame.exe` opens its sockets. Traffic seen in the few
   seconds before a port is attributed to the game is held back and released
   afterwards, so connection handshakes are kept.

Known limits of this capture method:

- IPv4 only.
- Windows Firewall can hide some inbound packets from raw sockets. If a capture
  shows outbound traffic only, that is the likely cause; an Npcap backend is the
  planned fix.
- Loopback traffic is not seen.
- A capture listens on one network address. When that changes while the app
  runs (a VPN connects or drops), the app ends the capture and starts a new
  one on the address now in use, about 5 to 7 seconds after the game went
  quiet on the old one (`follow.rs`). A fight going on at that moment is
  stored in two parts. `nte capture` does not do this: start it again.
- When the game runs and nothing of it has arrived for 10 seconds, the
  header says "nothing from the game" and the overlay "No game traffic".

  Both come from 27 December 2026, when a VPN was disconnected during a
  capture: the app kept listening on the VPN's address for over ten minutes
  without a word. The rules are tested, moving a real
  capture is not.

Data is stored under `%APPDATA%\dev.kantei.desktop` (override with
`KANTEI_DATA_DIR` or `--data-dir`): capture files in `captures\`, the
session index, stored pull history and settings in `companion.sqlite`.

#### The old name

Until 28 December 2026 the app was called NTE Companion. Its first start as
Kantei copies the data of the old name: `%APPDATA%\dev.ntecompanion.desktop`
(captures, recordings, database) and the interface's storage under
`%LOCALAPPDATA%\dev.ntecompanion.desktop` (overlay layout and theme). The
database goes in last, after a check, with the captures' paths changed to the
new folder; until it is there, the app and `nte` go on using the old folder. A
new folder that has a database is never overwritten, and the old folders are
never changed or deleted. The two apps do not run at the same time. The code
is in `crates/nte-engine/src/old_name.rs`.

`.\scripts\move-to-kantei.ps1` replaces an installed NTE Companion: it asks for
administrator rights once, installs the build, creates the tasks under their
new names, and removes the old program, tasks and Start menu entry once the
data is in the new folder.

### Automatic capture

**Settings → Capture while the game runs** makes the app record without being
asked. The app itself does this; there is no separate service. While it is
running with administrator rights it looks for `HTGame.exe` every two seconds:

- The game starts: a capture starts. Starting with the game matters, because
  the login data (stats, board counters) is only sent once.
- The game exits: the capture it started is stopped. One session per game run,
  or more when the network connection changed (see "Capturing").
- You stop that capture yourself: it stays stopped until the game is started
  again or the switch is turned off and on.
- A capture ends on its own or cannot start: it is tried again after 15
  seconds, and the reason is shown in Settings.
- A capture you started yourself is never stopped by this.

Without administrator rights the switch can be set, and Settings says the app
cannot capture until it is restarted as administrator.

While the switch is on, closing the window leaves the app in the notification
area (click the icon to open it; its menu or Settings has Quit). Only one copy
runs at a time.

**Settings → Start with Windows** has the app create a scheduled task named
"Kantei" that starts it at sign-in, with administrator rights and no
prompt, hidden in the notification area (`--background`). The app creates and
removes the task through `schtasks.exe`; turning the switch on or off needs
administrator rights. The task points at the executable that was running when
the switch was turned on, so run the app from a place that stays put:

```powershell
bun run --cwd apps/desktop tauri build --no-bundle   # standalone executable
.\scripts\install.ps1                                # copy it to %LOCALAPPDATA%\Programs\Kantei
```

Trade-off to know about: the task runs that file with full rights, and the
file sits in a folder your own account can write to. Any program already
running as you could replace it and gain administrator rights at the next
sign-in. Moving it under `C:\Program Files` closes that gap.

#### Installing a new build without a prompt

The app runs with administrator rights, so replacing it while it runs needs
them too. To do that with no Windows prompt each time, create a second
scheduled task once (this asks for administrator rights), then install
through it:

```powershell
.\scripts\setup-update-task.ps1                     # once: creates the task "Kantei update"
.\scripts\update.ps1 -Source <built kantei.exe>   # every time after: no prompt
```

`update.ps1` copies the build to `staging\` next to the installed app and
starts the task. The task (`update-elevated.ps1`, copied next to the app)
closes the running app, puts the staged build in its place and starts it in
the notification area. A capture in progress ends there and shows as
interrupted. What the task did is in `update.log` next to the app. The app
writes its own log in every start mode: `app.log` in the data folder, 5 MB a
file, 3 files kept (`app.log`, `app.log.1`, `app.log.2`), identifiers masked.

This is a deliberate hole, the same kind as the one above but usable at any
moment: any program running under your Windows account can stage a file and
start the task, and so run with administrator rights without a prompt.
Remove the task when you no longer want that:

```powershell
schtasks /Delete /TN "Kantei update" /F
```

The rules are unit-tested (`crates/nte-engine/src/auto.rs`), and the window,
notification-area and single-copy behaviour were checked on a build without
administrator rights.

Run once in the installed app (27 December 2026), with the game already
running: the switch was turned on in a copy without administrator rights,
which said it could not capture; after "Restart as administrator" the new copy
started a capture within seconds, with nobody pressing Start, and the file
grew with the game's traffic (2,216 packets in the first half minute). When
the game closed four minutes later the capture ended by itself within a second
or two and was saved whole (254 seconds, 8,941 packets). When the game was
launched again a minute later, a new capture began within about two seconds of
the game's process appearing. Not yet run: creating the task and the start at
sign-in.

`nte sessions` shows a capture that is still being written as `recording`. One
with no end time that nobody holds open was cut off, and shows `interrupted`.

## What the first real capture showed

One session on 27 December 2026 (login, 80 pages of pull history, a character
screen, one fight). These are observations from readable names in the traffic;
apart from the pull history, no values have been decoded yet.

- Nearly all game data travels on a single UDP connection using standard
  Unreal networking. It was not encrypted: about half the packets carry
  readable names.
- **Login** delivers a large block (about 1 MB) in Unreal's self-describing
  property format (`IntProperty`, `StructProperty`, ...), including stat names
  such as `AtkAdd`, `AtkUp`, `MagBase`, `HPMaxAdd`, `DefAdd`,
  `UnbalIntensityBase`.
- **Pull history**: each page is one 45-byte request and one reply of about
  640 bytes holding `FMonopolyLotteryRecordData` records with pool and item
  names (`CardPool_Character`, `Lottery_*`, `Dice_ticket_*`). Opening the
  history first asks for the page count: 475 for the limited boards.

A second session the same day paged the limited boards from page 1 to the
last page with the live store running: 475 pages, the last one holding three
entries, 2,373 entries in all, stored as they arrived (about 0.4 s per page)
and joined onto the 400 already stored without a gap mark. That settled what
the count means: it was first read as 475 entries, which the 81st page
disproved. The reply to the count request arrived inside an 80-byte packet
shared with another message, not alone as in the first capture.

- **Combat** uses Unreal's Gameplay Ability System: `AbilitySystemComponent`,
  `FCharacterForNet`, `MaxHP`, `MaxHPTemp`, `UnbalCurrent`, `UnbalSpeed`,
  `ShieldComponent`, ability tags (`Ability.QTE`, `Ability.UltraSkill`), and
  skill and buff asset paths.
- Opening the character screen produced no distinctive traffic; its numbers
  probably come from the login block.
- Replies on TCP connections were not captured (the raw-socket limit described
  above). Most of those connections are HTTPS and unreadable in any case.

## Combat traffic

### Framing

The game channel is Unreal Engine's own network layer, unencrypted, and
`crates/nte-protocol/src/unreal.rs` splits it layer by layer: packet header
(sequence numbers, acknowledgements, timing), bunches addressed to channels,
split messages joined back together, content blocks, and the remote calls
inside them. The module's header documents every field. Of the 11,076 packets
on the game channel in the first capture, all but the 4 that open the
connection split to their last bit, and all 8,819 of a later capture do.

A call is identified by a number, not a name. The number is written in only as
many bits as the receiving class's count of calls and properties needs, and
its highest numbers take one bit fewer. That count is not sent, so `nte calls`
finds it per channel: the range of counts under which every block divides
exactly (882 to 1007 for the class that carries the fight state call). Call
numbers belong to one game build, and channel numbers to one session.

A block for a part of an actor is headed differently by each side: the server
adds whether the part has a stable name (and its class if not), the client
sends the part's id alone. Reading the client's the server's way left 962 of
13,208 client messages of one capture unsplit; all of them split now.

Blocks of replicated properties (3,036 in the first capture) are not decoded:
they carry no lengths, so reading them needs each class's property list.

### Drift: when the traffic no longer matches

Call numbers, field layouts and the name tables belong to one game build. A
game update that moves a call or adds a field would make the app read less, or
read wrong, in silence. `crates/nte-engine/src/drift.rs` checks the shape of
what each reader reads while a capture runs and writes a report entry when the
traffic does not match. The entries go to the `drift_report` table of the
database, one row per kind and key for one build of Kantei and one version of
the game data; a row seen again adds to its count. At most 200 rows are kept;
the ones seen longest ago go first.

Each entry holds Kantei's version, the game data's version (`1.6.6 (CN)`,
from `crates/nte-engine/data/source.json`), the game client's version when the
traffic shows it (not read yet: the column stays empty), what was expected,
what came, how often, when, and the smallest sample needed to adapt. A sample
is text: for a moved call, the small calls seen before the fight with their
numbers and bits (their data only for calls of 8 bits or less); for a layout
that did not decode, up to 48 bytes of the message from its known part on. The
undocumented start of a message, where an account identifier could sit, is
never in a sample. Reports stay on this machine.

The shapes checked, and what makes a report:

| Kind                        | Expected                                                     | Report when                                                             |
| --------------------------- | ------------------------------------------------------------ | ----------------------------------------------------------------------- |
| `fight_state_call`          | call 822 before the first hit report of a fight              | 3+ hit reports, no call before or after                                 |
| `skill_call`                | calls 74 and 84 on a character's part during a fight         | 5+ reports of the player's hits, none                                   |
| `hit_report_layout`         | a client message naming `FCharacterForNet` reads as a report | it does not                                                             |
| `hit_answer_without_report` | a report before each answer                                  | the 3rd answer without one, per capture                                 |
| `hit_count_mismatch`        | as many claims in the report as hits in the answer           | the counts differ and the answer has hits                               |
| `instance_name`             | an instance id in `instances.json`                           | the table lacks the id                                                  |
| `effect_name`               | an effect number in `effects.json`                           | the table lacks the number                                              |
| `reward_name`               | a reward or item id in `names.json`                          | the table lacks the id                                                  |
| `pull_page_layout`          | a history page that decodes                                  | the decoder failed                                                      |
| `board_state_layout`        | a board state that decodes                                   | the decoder failed                                                      |
| `framing`                   | the game channel parses as Unreal packets                    | 200+ payloads to one end, none parsed anywhere (filtered captures only) |

The header shows one line, "Traffic changed", while no fight is on; the
Settings page lists the reports; `nte drift` prints them from a data folder,
and `nte drift <file.pcap>` reads one capture anew. To see one made:
`nte sample out.pcap --move-call 822=823`, then `nte drift out.pcap`: one
entry, with the moved call in its sample. The attribute, stage entry and
summon calls, the fixed-size pull messages, the ability export tables and the
monster families have no check yet (kantei#63).

### In combat or not

The game client tells the server when the team enters and leaves a fight: a
call that carries one bit, 1 on entering and 0 on leaving (call 822 on channel
4 in game version 1.6.x). `crates/nte-protocol/src/combat.rs` recognizes it,
and `crates/nte-engine/src/combat.rs` turns it into fights:

- The call starts and ends a fight. This is the game's own state, not a guess.
- A hit report with no fight on starts one as well, marked as started by hits.
  It ends when the call says so, or after 8 seconds without a hit report.
  This covers a capture that began mid-fight and a game update that moved the
  call: hit reports are found by a type name, not a number.
- In the 6 seconds after the call ended a fight, a hit report starts
  nothing. An effect left on the field still ticks then. Leaving a boss
  stage right after a fight (18:19 UTC) showed it: one report of Zankou's
  lingering damage went out 1.8 s after the leave, got no answer, and
  opened an empty 8-second "fight" while the open world loaded. Over all
  captures such stray reports came 1.8 to 5.0 s after a leave, and the
  soonest real fight noticed by its hits came 9.4 s after one (the second
  half of a Beyond the Rails stage). A fight that starts with hits inside
  those 6 seconds would be noticed late; none was seen.

Checked on two sessions of 27 December: 11 fights, each bracketed by an
enter and a leave, with all 390 of their hit reports inside. In the second
session the enter comes with the first hit and the leave 1.9 to 2.0 s after
the last one; in the first session's fight the enter came 1.9 s before the
first hit and the leave 0.1 s after the last. Once the leave came 18.5 s
after a single hit report, which looks like an enemy hit once and left alone.

A few times, hit reports came with no fight state call at all. A recording
of one shows what they are: the character hitting a breakable object in the
world (damage numbers appear, 3,114 three times and 1,024, and pickups drop),
with no enemy. The game does not count that as a fight. These show as
8-second fights started by hits, and are recorded like any other.

Instances can differ. In one recorded "Anomalous Realm" challenge (six
enemies, ending in "Challenge Successful") the client sent **no enter call**:
none is in the capture in any packaging, only the leave, 0.08 s after the
last hit. The fight was still noticed, at its first hit report, and ended by
the leave. So far that is one sample; the first session's fight at a farming
spot did have an enter, 1.9 s before the first hit, and also a leave right
after the last hit. A leave that comes at once instead of 2 s later may turn
out to be a way to tell instance fights from open-world ones.

`nte fights <file.pcap>` lists a capture's fights with UTC times and where
each one was (see "Where you are"). During a
capture started by the app, the header shows "In combat" with a running
count of seconds, or the number of fights so far. The running app has seen a
real fight start and end as it happened (its log and the fight log agree with
the capture); the header indicator itself has not been looked at. Not done:
the call number has to be found again after a game update that changes that
class.

### Where you are

The game calls its instanced challenges (the "Anomalous Realm" screens)
_clones_. The server keeps the player's save data as named entries and sends
an entry when it changes, and all of them at login. The entry
`CurCloneSaveData` holds the instance the player is in:

```text
name    a 0 bit, the string "CurCloneSaveData", a 32-bit number (0)
size    32 bits: bytes of the value
value   the instance id as a name: a 0 bit, a string, a 32-bit number;
          or a 1 bit and a zero byte, which is the name "None"
        32 bits, signed: a level, -1 with "None"
        2 more bytes, not understood
```

An id that ends in `_` and a number without leading zeros is sent as the
text before it and that number plus one: `Abyss_16` arrives as the string
`Abyss` with the number 17, `DLC_equipment_001` whole with the number 0.

It arrives with an id on entering an instance, and with "None" on leaving
and in the login data. The app finds the entry by its name at any bit
position of a server message, so it does not depend on call numbers
(`crates/nte-protocol/src/instance.rs`).

What was checked, on the captures of 27 December 2026:

| Capture                                                        | What the app reads                                                                                                          |
| -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| First session (fight at a farming spot)                        | `DLC_equipment_001`, 6: entered 5 s before the fight                                                                        |
| Session with the "Anomalous Realm" recording                   | `DLC_equipment_001`, 6, entered 8 s before the fight; "None" 4 s after it                                                   |
| Session that starts with a login, 13 fights in the city        | "None" from the login data: every fight is "open world"                                                                     |
| Two sessions that start mid-game, 7 fights                     | nothing: "not known"                                                                                                        |
| Live, in the running app: "Sculpture Gallery" entered and left | `DLC_equipment_002`, 6, logged as it happened; "open world" 10 s later, with the game's own exit message                    |
| Live: a "Beyond the Rails" stage, two fights of 81 s and 64 s  | missed by the app that was running (it did not accept a numbered id); the fixed reader gives `Abyss_16`, 12 for both fights |

So three ids have been seen: two equipment instances and one "Beyond the
Rails" stage. EXP, gold, talent and boss instances have not been recorded
yet; an id the app has no name for is shown as it is.

"Beyond the Rails" is called "Abyss" inside the game. A stage is
`Abyss_<circle>`, named in the text table `ST_AbyssBattle` (`Abyss_16` is
"Heart Circle"). Its number is shown as a level, not a difficulty: the
game names the two halves of that run `Abyss_16_12_0` and `Abyss_16_12_1`.
Neither of its fights began with the fight state call, and the second did
not end with one either.

**A world boss's arena is not a clone.** It is part of the open world's map,
and `CurCloneSaveData` does not change on entering it. The server marks it
with another entry of the same kind, `CurrentGameplayID`: a name such as
`WorldBoss_Boss33` on entering, and no name on leaving
([`instance.rs`](crates/nte-protocol/src/instance.rs)).

```text
name     "CurrentGameplayID"
i32      size of the value in bytes
value    a name: 0 bit, text, i32 number (0)  |  1 bit and a zero byte: none
...      zero bits to a whole byte, then 32 zero bits
```

The id is a row of the game's `DT_GameplayEntrance` table. For a world boss
the app shows the boss's name and what the game calls the fight: "Nestbound
Bird · Anomaly Hunt". Both recorded visits read this way, and both fights in
them are now listed in the arena.

- **Seen for one boss**, two visits. The table has 36 entries; the six
  `WorldBoss_Boss<n>` ones get a name, any other shows its id.
- **Left about 5 s late.** The server clears the entry 5.2 s after the exit
  teleport, so the overlay says the arena that long after you are out.
- **Not in the login data**, so a capture that starts inside an arena says
  "open world" until you leave and come back. A restart of the app keeps it,
  like an instance.

- **Names and kinds** are generated from the game's instance table in
  the game data (see [Game data](#game-data)) into
  `crates/nte-engine/data/instances.json`: `DLC_equipment_001` is
  "Clock Tricks", of the kind "Console". The kind is the game's own name
  for the group it lists the instance under: "EXP & Beetle Coins",
  "Ability Upgrade", "Arc Ascension", "Console", "Anomaly Pilgrimage",
  "Beyond the Rails". 37 of the 82 instances are listed under no group
  (bosses and event modes among them) and show a name only.
- **Difficulty.** For the other instances the number after the id is shown
  as the difficulty. The runs had level-60 enemies and the value 6, and the
  instance table gives `DLC_equipment_001` six stages with
  `DifficultyLevel` 1 to 6, so the reading fits; what the game does with
  the number is still not confirmed.
- **Not known yet.** A capture that starts in the middle of a game session
  has seen neither the login nor a change, so the location is unknown until
  you enter or leave an instance. To cover restarts of the app, the last
  location is kept with the game's process id and taken up again by the next
  capture of that same process.
- **Finer location** (which district, which interior) is not read. The game
  does report the map pieces it loads; that may be a source later.

The location is in the capture status (overlay, main window header), in each
line of the fight log (`place`), and in the last column of `nte fights`.

### Overlay

Three small widgets drawn over the game, so that a fight recording shows
what the app read from the network next to what happened on screen:

- **Status**: one line. A dot, "In combat 0:12" or "Out of combat", where
  you are, and "REC" while the fight is being recorded.
- **Combat**: a damage meter for the newest fight: its number, duration,
  total damage and damage per second (see "Damage per second" below); one
  thin bar per character with its
  damage and share, and next to the name how many of its hits were critical
  ("64% crit", of the hits that rolled: Break damage does not); the Break
  bar of the enemy hit last, with what is left of it ("62.5 / 70") or
  "Broken" once it was emptied, until a hit takes from a bar again; then the
  latest actions, one line each (character, what
  dealt the damage, total damage). An action is the hits of one character
  that the game files under one name ("Flickering Shadow") and that landed
  within 3 seconds of each other. When an action damaged two or more
  enemies, each gets a line under it with what it took (up to four, then
  "+N more"). Hit counts are not drawn; they are on the Fights page and in
  `nte hits`. Actions take six lines at most. The fight before stays as
  one dim line. A finished fight stays until the next one starts, and each
  fight is its own section: leaving combat closes it. Nothing is drawn
  before the first fight of a capture.
- **Keys**: the watched keys, lit while down. Nothing else. One row of
  pills, or drawn as a keyboard (see "Key layout" below).

Everything else the app knows about a fight (every key press with its hold
time, every skill call, every hit) is not drawn: it is stored, and shown on
the Fights page (see "Fights page"). A fight's record
also takes the key presses and skill calls of the 2 seconds before the
fight started, since the first hit follows the input that caused it, and
hits up to 2 seconds after its end. Totals count hits dealt by your
characters only.

#### Damage per second

The rate is the fight's damage over its active time: from the first hit one
of your characters deals to something else, to their last hit once the fight
is over, and only while the game shows its interface. While the game hides it
during a fight (an ultimate's cinematic, mostly; a full-screen menu too) the
clock of the rate stands still. Before the first hit there is no rate, and
the meter draws a dash. While the fight is on, the clock runs to now. The
fight's timer still counts everything from the game's fight call to its
"leave" call, so it matches the video.

- **Why from the first hit.** The game can declare a fight long before the
  first blow. In the Coinicles fight of 19:36 UTC the call came 19.7 s before
  it: with the hidden time taken off, 12.7 s still counted, and the meter
  read 9,740 per second for hits that all landed within 2 s. From the first
  hit it is 46,549. An enemy's hit does not start the clock: in the fight of
  19:59 UTC one landed 3.5 s before the player's first.
- **Why without the hidden time.** Nothing is dealt during an ultimate's
  cinematic. In the fight recorded at 15:13 UTC, Zankou's two ultimates were called at 21.19 s and
  26.94 s; the next hits came 2.97 s and 3.15 s later, and not even his
  lingering damage ticked in between. That is two ultimates of one
  character.
- **How.** The interface check below says when the HUD goes and comes
  back. A hide is noticed about 0.17 s late and is dated back by that
  much. The HUD was hidden for about 2 s of each of those 3-second gaps,
  so the rate still counts the rest of the wind-up.
- **Why to the last hit.** The game's "leave" call ends the fight some time
  after the last hit: about 2.0 s after it in the open world, 0.2 to 0.7 s
  in instances, 6.7 and 7.0 s in two of the boss fights, 8 s when a fight
  ends for want of hits, and once (Black Tome, 14:05 UTC) 165 s. That wait
  weighed on short fights: the one of 14:43 UTC read 28,962 per second with
  the clock running to the call, and reads 65,188 with the clock stopped at
  the last hit. While the fight is on, the clock runs to now: a wait is not
  known to be the last one until the call comes.
- **In the log.** Each fight's record has `pausedUs`, an `interface`
  entry at every hide and return, `firstHitUs` and `lastHitUs`, and
  `pausedBeforeHitUs` and `pausedAfterHitUs`: the parts of `pausedUs` from
  before the first hit and from after the last, which are not taken off the
  rate. A stored fight gets the four from its timeline whenever it is stored,
  imported or read again, and the app fills them in once for the fights
  stored before they were kept, so `perSecond` in
  `apps/desktop/src/lib/combatLog.ts` rates any fight, old ones included.
- **`nte hits`** knows nothing of the interface: its "per second" runs from
  the first hit your characters dealt to the last hit, hidden time included.
- **Not checked live**: the figures above come from the recorded fights'
  logs and videos.

#### Keys

| Key                            | Meaning (default bindings)                                       | Shown |
| ------------------------------ | ---------------------------------------------------------------- | ----- |
| Left mouse button              | Basic attack; held from 0.3 s it is the branch attack in the log | yes   |
| Right mouse button, Left Shift | Dodge                                                            | yes   |
| E                              | Skill (the game's Redirect Skill)                                | yes   |
| Q                              | Ultimate                                                         | yes   |
| 1 to 4                         | Switch character                                                 | yes   |
| Space, T, G                    | on the game's own interface, action not recorded here            | board |
| W, A, S, D                     | Move; read for the keyboard layouts, never logged                | board |

"Board" means only the left-hand keyboard layout draws them.

- A press is logged whatever the game does with it: the log shows the key,
  and the skill call that follows shows what the game made of it. The same
  key starts different sections depending on the character and its form.
- Hold times are measured by asking for the key state every 4 ms, so they
  are good to a few milliseconds, on the capture's clock.
- The 0.3 s that separates a press from a hold is this app's choice, not a
  value read from the game.
- Keys are read only while the game's window is in front. With Alt held the
  game shows its cursor, so mouse buttons are not logged as attacks then.
  Reading keys next to the elevated game needs the app elevated too, as
  capture does.

#### Key layout

Chosen in Settings → Overlay → Keys, independently of the look; the left-hand
keyboard is the default.

| Layout                 | What it draws                                                                                                       |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Row                    | the nine keys with an action, one after the other                                                                   |
| Keyboard: used keys    | those keys where a QWERTY keyboard has them (1 2 3 4 / Q · E / Shift), and a two-button mouse beside them           |
| Keyboard: left hand    | the left-hand block: 1 to 4, Q W E R T, A S D F G, Shift and Space, movement keys included; keys not read are faint |
| Keyboard: with actions | the used keys in place with what each does under it (Switch, Ult, Skill, Dodge, Attack)                             |

The default places are the same column for every layout (see "Where it
shows"); a keyboard only makes it taller.

#### Look

Five looks, chosen in Settings → Overlay → Look; Banner is the default. The
overlay follows the choice within a second, so they can be compared on the
game itself.

| Look     | What it is                                                                         |
| -------- | ---------------------------------------------------------------------------------- |
| Floating | white outlined text and thin bars straight on the picture, like the game's own HUD |
| Glass    | the same on rounded dark translucent plates                                        |
| Tracker  | like the game's objectives list: a gold line on the left, a shade fading out       |
| Banner   | like the boss banner: slanted dark plates with a red-orange edge                   |
| Minimal  | rate and total, a hairline per character, small key chips; no action lines         |

- The font is Bahnschrift, a condensed face that ships with Windows, with
  italic figures. It resembles the game's HUD type; the game's own fonts
  are the publisher's files and are not used.
- Sizes follow the height of the game's picture, as the game's interface
  does: 1440 pixels is the reference, and nothing shrinks below 0.6 of it.

#### Where it shows

- **Right above the game, not above everything.** The overlay is one
  transparent window laid exactly over the game window's picture and kept
  directly above the game's window in the stacking order. A window in
  front of the game covers the overlay as it covers the game; working in a
  window beside the game, on another monitor or not, leaves the overlay
  where it is. It hides when the game is minimised or gone, and when
  "Hide overlay" in the main window switches it off.
- **It hides with the game's interface.** During an ultimate's cinematic, a
  cutscene or a full-screen menu the game hides its HUD, and the overlay
  goes with it. The app tells by looking at the screen where the game's
  white chat bubble is, in the bottom-left corner: three looks in a row
  without it (about a quarter of a second) hide the overlay, and one look
  with it brings the overlay back.
- **Not on the login menu or loading screens.** Those have no chat bubble,
  so the overlay first shows when the bubble is first found at the current
  window size, and not before. Holding Alt shows it anyway.
- **Default places.** One column in the bottom-left corner, left edges in
  line, stacked upward from just above the game's chat pill: the status
  line, then the keys, then the meter on the keys, which grows upward. The
  two that are always drawn never move when a fight starts. At 16:9 this
  is the one area the game's own interface leaves free in the open world,
  the console instances and Beyond the Rails alike (the loot list ends
  above it at 0.65 of the height, the objectives list at 0.52). With the
  left-hand keyboard and a full meter (four characters, four actions, an
  earlier fight) the column reaches to about 0.62, so its top then lies
  over the last lines of a long loot list.
- **What it is.** A window of this app that never takes a click or the
  keyboard. Nothing is drawn inside the game, so it shows over borderless
  or windowed mode, not exclusive full screen.

#### Moving the widgets

Hold Alt and drag a widget with the left button. While Alt is down the
widgets get a dashed outline (and the meter a stand-in if there is no fight
yet). They stay whole inside the game window with a 10-pixel margin to each
edge, also when the window is resized, and a moved widget is remembered
relative to its nearest edges.

A moved widget stays where it was left when the keys' layout changes, so it
can end up under a keyboard that is taller than the row was. Settings →
Overlay → Places says how many widgets were moved, and "Reset places" puts
all of them back; the overlay follows within a second. Places stored before
the keyboard layouts existed are not read: the status line, nudged under
the row layout, was left sitting on the keyboard.

The overlay window does not take the mouse for this: the click always goes
through. The app follows the drag from the outside, by asking Windows where
the cursor is and whether the left button is down, and tells the page how
far the widget moved. So the game also receives the click; with Alt held it
shows its cursor, and a click on the picture there does nothing in play.
Alt also shows the overlay while the game hides its interface.

#### How the interface check behaves on recordings

The chat-bubble test was run over five recorded fights, ten frames a
second (a port of the test in `crates/nte-engine/src/hud.rs`):

| Recording                              | Bubble not found                                                                        |
| -------------------------------------- | --------------------------------------------------------------------------------------- |
| Beyond the Rails, first team (85 s)    | nine stretches of 2.4 to 3.4 s, each an ultimate or skill cinematic; four single frames |
| Beyond the Rails, second team (69 s)   | five stretches of 2.4 to 3.2 s, and the 11 s after the stage ended                      |
| Open world, Zankou (24 s)              | one single frame                                                                        |
| Open world (22 s)                      | never                                                                                   |
| Console instance with a dialog (306 s) | while "Exit Anomalous Realm?" filled the screen and while Paint covered the game        |

The single frames are why one or two misses do not hide the overlay.

Limits of this check:

- It reads a rectangle of the screen about twelve times a second (80 by 56
  pixels at 1440p). Each read waits for the next screen refresh, about
  17 ms here; what that costs the game in frame rate was not measured.
- The bubble's place was measured at 2560×1440 and is scaled by the
  picture's height. Where the interface is laid out differently (another
  aspect ratio, a HUD scale setting) the bubble is never found, and the
  overlay then only shows while Alt is held.
- If a widget is moved over the chat bubble, or another window covers that
  corner, the check is skipped and the overlay stays as it was: shown if
  the bubble had been seen, hidden if the app started that way.
- A game mode that draws its interface without the chat bubble would hide
  the overlay wrongly. None was seen; holding Alt shows it regardless.

#### Checks

Checked on 27 December 2026 with the installed app and the game running:

- **Stacking.** Windows lists the overlay's window directly above the
  game's: visible, click-through, not always-on-top, the size of the game's
  picture. A full-screen browser was above both at the time; the app had
  logged "overlay shown over the game", and a screen grab shows the browser
  with no widget drawn over it.
- **Another window in front.** With the browser as the window in front and
  the game visible, a screen grab shows the status line ("Out of combat",
  "Open world") and the key row in the bottom-left corner of the game, in
  the Floating look.
- **Before the bubble was seen.** In that grab the game was in its phone
  menu, which has no chat bubble, and the overlay stayed: the app had been
  started while the game was covered, so the bubble had not been seen yet.
  That is the rule above at work, and it means the overlay does not hide
  for a menu opened before the first look at the HUD.
- **A real fight, with two ultimates.** The recording of a 44-second boss
  fight (15:13 UTC, Zankou and Nitsa, 76 hits for 1,839,336) shows the
  meter filling live in the Floating look: "Fight 1 0:05", 684,452 and
  133,197/s, Zankou's bar, and the four latest actions (`MagicMelee1` to
  `MagicMelee4` with their hit counts). Q was pressed at 8.4 s and
  14.2 s (`UltraskillMagic`, `UltraSkillForce`). In frames half a
  second apart the game's HUD is gone from 8.7 to 10.7 s and from 14.7 to
  16.7 s, and the overlay is gone in those frames too. Both times it is
  still missing in the first frame with the HUD back and there in the
  next, so it returns up to half a second late.
- **Other hides.** The app also logged "overlay hidden: the game hides its
  interface" a dozen times outside fights in that session, some for over a
  minute. What was on screen then was not observed.
- **Screen read.** A read of the bubble's place from outside the app
  returned its white (253, 250, 251).

Checked in a browser on simulated data: the five looks, drawn over three
recorded frames of the game (a dark street with the loot list, a bright
console instance, a Beyond the Rails boss stage); dragging with a simulated
Alt (a widget dragged into a corner stops 10 px from both edges), positions
surviving a reload, and the sizes at 1280×720.

Checked on recordings only: the first fight under the earlier overlay (27
December, 20 s, open world, Zankou alone) wrote 53 key presses, 27 skill
calls and 105 hits to its `.log.json`, 99 of them dealt by the player
for 737,697 damage.

Not checked on the real game: dragging a widget with Alt, switching looks
from Settings, the Banner look (the fight above was drawn in Floating, the
default at the time), what the overlay and the screen reads cost in frame
rate, and whether the game's anti-cheat minds the key-state and screen
reads. That fight's place read "Open world" although the game showed an
exit button as in an instance: its stage was not recognised.

What that log shows when read with Zankou's kit (`nte kit Zankou`):

| Time    | Input           | Call                                | Hits                                               | Kit                                                                                                                                                                                           |
| ------- | --------------- | ----------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| −0.14 s | LMB held 0.96 s | `Melee1`, then `Branch1` at +0.34 s | 2 under `Melee1`, then 2,207, 2,279, 2,279         | "Hold Basic Attack during the 1st or 2nd stage of Wildfire … to trigger Flickering Shadow", ratio `{0}% *3 + {1}%`: three near-equal hits. The fourth part did not land before the next input |
| +0.83 s | E, 0.13 s       | `PowerSkill1`                       | 3,864, 3,985, 3,985, 3,985, then 2,385 and 175,784 | Sanguine Dash, ratio `{0}% *4 + {1}%`: four near-equal hits. The 175,784 is not in the ratio text; see below                                                                                  |
| +2.51 s | LMB held 1.43 s | `MagicMeleePre`, then `branch2`     | 7 under `branch2`                                  | Illusion Form after the skill; held basic attack is Moonfall there. Two of the seven (505 and 831) look like Heartwrench ticks filed under the running section                                |

Break damage is the likely source of the 175,784: the player's explanation
is that when an enemy's Break bar is brought to 0, the hit that empties it
applies Break damage on top. Later captures confirm it: the bar is read now,
and each time it is emptied by a character a hit of Break damage follows
(see "Break bar").

So a held left click reads as one long key press followed by a `Branch`
call, and the skill key as a `PowerSkill` call 0.03 s after the press. The
wire's `branch2` is spelled `MagicBranch` in the kit's effect names: the
match between the two is by reading, not exact.

### Recording fights

A debug setting, off by default: Settings → Debugging → "Record fights", or
`nte record-fights on`. While it is on and a capture is running:

- when a fight starts, `ffmpeg` starts recording the monitor the game's
  window is on (the whole monitor, 20 frames per second, no sound, no mouse
  pointer);
- the recording stops 3 seconds after the fight ends, so the last damage
  numbers are on it. A fight that starts within those 3 seconds joins the
  same video. No video is longer than 10 minutes;
- each fight adds one line to `fights.jsonl`: when it started and ended (UTC,
  in microseconds), what started and ended it, how many hit reports it had,
  and the name of its video.

The setting decides about videos only. What happened in a fight is stored
either way (see "Fights page"), with the name of its video when it has one.
To compare a video with its fight, `nte log <number> --json <file>` writes
the whole record to a file, with times in microseconds on the capture's
clock.

Videos (`fight-<UTC date>-<time>.mp4`) and the log go to `recordings` in the
data folder; a minute of 2560×1440 takes roughly 80 MB.

#### MP4, and a small copy to send

- **While it records**, ffmpeg writes a Matroska file (`.mkv`), which stays
  readable when the app is ended in the middle of a fight. As soon as the
  recording is finished it becomes the `.mp4` of the same name and the
  `.mkv` is removed. The pictures are copied as they are, so this takes a
  second and loses nothing.
- **A recording that stayed `.mkv`** (made by an older build, cut off, or
  ended by the 10-minute limit) is still found and opened. It becomes an
  MP4 the first time "Show in Explorer" is used on its fight.
- **"Show in Explorer"** first makes `fight-…-small.mp4` next to the video
  when it is not there yet, then opens the folder with that copy selected.
  The copy is the video encoded again (H.264, two passes) to fit in about
  9 MB, for chat programs that take 10 MB. Making it takes up to as long as
  the video plays; ffmpeg runs at low priority, behind the game.
- **The longer the video, the lower the copy's resolution**: 1080p up to
  about 33 seconds, 720p up to about 73 seconds, 480p beyond. Past three and
  a half minutes it no longer fits and is larger than 9 MB.
- Both files carry the date of the recording, so the clean-up below treats
  them as one.
- `nte share <video>` does the same to any recording.

Measured on one 28-second boss fight at 2560×1440: the recording 54 MB, its
small copy 8.8 MB at 1080p, made in 9 seconds. In the copy the scenery is
visibly softer and damage numbers stay readable.

#### Old videos are deleted

Videos are kept for 7 days, then deleted for good (not to the Recycle Bin).
Settings → Debugging → "Delete old videos" changes that: after 1, 3, 7, 14 or
30 days, or never; the line under it says how many videos there are and their
size.

- The app looks when it starts and then once an hour, so a new choice applies
  within the hour. The command line never deletes videos.
- A video's age is counted from when its file was last written, which is the
  end of the fight.
- **Lock** on a fight's page keeps that fight's video for as long as the lock
  is on; the list marks locked fights with a padlock. Next to the button the
  page says what will happen to the video ("deleted in 6 days", "kept").
- Only files named `fight-….mp4` or `fight-….mkv` are counted and deleted,
  small copies included; a lock holds a fight's video and its small copy. A video from
  before fights were stored belongs to no fight, so it cannot be locked: it
  goes by its age like the others.
- Only the video goes. The fight stays on the Fights page with its numbers
  and timeline, and says its video was deleted.

Every frame carries the UTC time of day, to the millisecond, and the video time in a black box in
the bottom-left corner. That is the clock packets are stamped with, so a
damage number on screen can be matched to the message that caused it. The box
also covers the account id the game prints in that corner; the rest of the
monitor is recorded as it is, so look through a video before sharing it.

How it works and what it needs:

- `ffmpeg` must be on `PATH` (a Scoop install is found through its shim).
  Without it the setting says so and there are no videos.
- The picture is grabbed with `gdigrab`. On an HDR display the other common
  method (`ddagrab`) gave washed-out colours.
- It is encoded with the NVIDIA hardware encoder when ffmpeg has it, and with
  `libx264 ultrafast` otherwise, or after the hardware encoder failed once.
- The game's window is only looked up, by process id, to learn which monitor
  it is on. With the game in exclusive full screen the picture may be black;
  that is untested.
- A change of the setting made in the app applies from the next fight. One
  made with `nte record-fights` applies when the app is next started.
- If the app is killed during a fight, ffmpeg keeps recording until its
  10-minute limit.

`nte record <out.mkv>` makes a 4-second test video the same way (it comes out as
`<out>.mp4`, like a fight's), without a
fight.

First live run (27 December 2026, one fight): the app logged the fight's
start as the game declared it, started ffmpeg 65 ms later, logged the end
12.5 s later with 41 hit reports, and stopped the recording 3.0 s after
that. The video is 15.5 s at 20 frames per second, with the game's picture
in correct colours. Over the first four fights the app's fight log and
`nte fights` on the capture file agree to the microsecond.

The first frame is taken about 0.4 s after the fight starts: that is how
long ffmpeg needs to start. Catching the very first hit on video would need
a recording that runs all the time and keeps only the last seconds.

Six damage numbers read off that video (2,179, 3,906, 2,210, 4,509, 14,004
and 128,678) are each in a server packet of the same second, as a negative
32-bit integer at the same position of the hit answer. So **the number the
game shows is the health change the server sends**. This is the first check
of decoded values against the screen; it was done by searching the packets
for the numbers, not yet by a decoder in the app.

### Fights page

The desktop app's **Fights** tab is the damage history: every fight a
capture saw, newest first, whether or not "Record fights" is on. A fight
appears about 2 seconds after it ends, once late answers are in, and opens
by itself unless you are looking at an older one.

**Finding a fight.** The field at the top opens a list of every stored fight:
team, name, place, time, total damage, damage per second and length. A fight
is named by its one enemy, or by its place when there were several. The
arrows next to the field step through what was found.

- Words match the start of any word in the names of the characters who dealt
  damage, the enemies and the place: `zan` finds Zankou's fights, newest
  first. Every word has to match.
- Amounts are the fight's total damage: `1M`, `1M+` or `1,000,000` for that
  much or more, `<500K` for less, `1M-2M` for between. A small number without
  K or M is taken as not finished yet and leaves nothing out.
- Filters: characters (all that are chosen dealt damage), enemy, place, total
  damage, result, time, and whether it has a video or is locked. They narrow
  the search further.
- The list can also be in order of damage per second or total damage.
- Keys: Up and Down choose, Enter opens (the first one when none is chosen),
  Escape closes.

The search runs in the page (`lib/fightSearch.ts`), over the summaries of all
fights, without their timelines.

One fight shows, from top to bottom:

- **The result**: how it went, how its damage per second compares with your
  other fights like it, damage per second, total damage, and who did the
  most. Fights are "like it" when they were against the same one enemy, or,
  with several enemies, in the same place at the same level (in the open
  world: against the same enemies).
- **Who did what, when** (the map): time runs from left to right with one
  line per character, thick while that character is on the field. See "The
  map" below.
- **Attacks and reactions**: damage, share, hits, biggest hit, critical hits
  and what was taken from Break bars. **Enemies** shows the same for each
  enemy, with whether a hit defeated it and how often it was Broken. Attacks
  go by the name the hit's damage effect has (see "What dealt a hit").
- **Past fights**: this fight next to the best others like it (a click opens
  one), the longest wait between two hits and the damage your team took.
- **Timeline**: key presses with hold times, skill calls, hits (those your
  characters took too, dimmed), and when a cutscene hid the interface. A
  click on the map opens it at that moment. A tooltip has the game's own
  section and ability names.

A fight nobody hit anything in shows only its headline and its timeline.

Critical hits and Break (see "Critical hits" and "Break bar"):

- "Critical" is the critical hits among those that rolled: as `5 of 6` for
  fewer than 20, else as a share. Break damage and the few hits without a
  calculation do not roll, so an attack of those alone has a dash.
- "Off Break bar" is what the attack's hits took from Break bars, in the
  bar's own units (the Nestbound Bird's is 70). What several hits took
  together is counted once, for the last of them. A narrow window leaves the
  column out.
- A fight stored before these were read has dashes until it is read again
  from its capture.

The main window has no Windows frame. It is transparent, and the page paints
it with round corners (none while it is maximized). The header moves it, a
double click there maximizes it, its edges resize it, and its own three
buttons are at the top right
([`WindowControls.tsx`](apps/desktop/src/components/WindowControls.tsx)).

The slanted bands behind every page slide without end, as in the game's own
menus, under a dark tint that keeps them behind the text. They stand still
while another window is in use, so that they cost the game no frames, and
always when Windows is set to show no animations.

"Keep all traffic" (Settings, Debugging) makes captures started by hand keep
every program's traffic, not only the game's. It is off again when the app
starts, and the header says so while it is on.

#### The map

Worked out in `lib/fightMap.ts` from the fight's record alone:

- **Circles** are casts: hits of one attack no more than 1.2 s apart (4 s in
  all). The icon is the ability's, the size its damage. Circles that would
  cover each other are joined into one, which lists them all.
- **Who is on the field** follows the skill calls: a character who starts
  something is on it, but not from help given off the field (the game's
  "XieTong" abilities) or in the second after somebody else came in.
- **Esper reactions** are drawn where the switch happened, with an arrow from
  the character who left to the one who came in, and as a bar on the enemy
  for as long as they lasted. Which reaction it is follows from the two
  elements. The bar ends with its last hit where the reaction's damage was
  seen (Scorch, Nova, Blossom). Without damage, its length is the one in the
  game's text and the bar is faint with a dashed edge: that one is worked
  out, not seen. A character who came in without a Support Skill gets a
  reaction only when its damage was seen, and the card says so.
- **A switch that set nothing off** has a small circle on its arrow, and its
  card says why: the same element twice, two elements that do not react, or
  two that do (a larger, struck circle) without a Support Skill or damage of
  the reaction. For the last one the likely cause is a Cycle gauge that was
  not full; the gauge itself is not read from the traffic.
- **Colours** are the elements', after the game's own signs. Chaos and Psyche
  are moved a little apart, because colour-blind eyes cannot tell the game's
  violet and blue apart. Characters who share an element get shades of its
  colour, and every face carries its element's sign. A reaction's bar goes
  from the colour of the element that left to that of the one that came in.
- **Broken** marks when a Break bar was emptied, with the Break damage that
  followed. It belongs to no attack, but it can be a large part of the total.
- **Grey** is a time the game hid its interface, which the rate leaves out.

The map keeps a scale of 12 pixels for a second, so a long fight is wider
than the page. It then scrolls sideways (the bar under it, Shift and the
mouse wheel, or dragging it) while the characters stay in place. A fight
that is too long by a quarter or less is squeezed in instead, and a short
one fills the width.

Circles, reactions, Broken marks and Break damage add up to the fight's total
damage; a test holds that. Buffs are not on the map: they are not read from
the traffic yet.

Not proven: that the order of the switch decides Scorch's damage type. The
map shows the type the hits had and the order next to it. To find out, switch
once each way, while capturing, between an Incantation and a Chaos character
in a team without Zankou (her own Scorch is always Incantation).

The icons need the ability and the element of each hit, which the record has
since this page was made. An older fight falls back on the name of the hit's
effect; "Read again" fills them in. The page says so under the fight's result:
which of critical hits, Break data, abilities and elements the record lacks,
and whether its capture is still there to read them from.

Damage per second is the overlay's, from the same functions
(`lib/combatLog.ts`). A character's is their damage over that same time.

"Open video" opens the fight's video while the file is in `recordings`. The
app asks Explorer to open it, so the player does not run as administrator.
The arrow next to it has "Show in Explorer": the recordings folder with the
video's small copy selected, to send it from there. The copy is made first
when it is not there yet, and the page says so while that runs (see "MP4,
and a small copy to send").

#### Where fights are stored

In the database (`companion.sqlite`, table `fight`), not in files:

- the list needs totals of hundreds of fights without reading every hit of
  every fight, so a fight is stored as a summary and a timeline;
- the captures are listed in the same database, and reading a fight again
  needs to know its capture;
- a fight is written whole or not at all, and clearing out `recordings` to
  win back disk space does not take the history along.

Both parts are JSON: they are the overlay's own record of the fight, and a
field added to that needs no change to the table. The `.log.json` files
earlier builds wrote are taken in the first time the app or `nte log` reads
the list; the files stay where they are and no new ones are written.
Nothing deletes stored fights; only their videos have a limit (see "Old
videos are deleted"). Whether a fight is locked is a column of its own
(`locked`), so reading the fight again keeps it. A fight that is still on when the app is
killed is lost, though its capture has it, and fights from before there were
logs are not looked for in old captures.

#### Reading a fight again

When the decoder learns something (a name, whom a hit counts for), fights
already stored can be read again from the captures they were seen in: "Read
again" for one, "Read all again from captures" under the list,
or `nte log --reread`. Hits, skill calls, names and totals are worked out
anew. Key presses and the times the game hid its interface are kept: only
the live run knew those. A hit keeps its stored Critical, Break bar, element
and effect data when the new reading does not give them, and the result says
how many hits did. A fight stays as it was when its capture is gone, when the
new reading finds fewer hits than are stored, or when it has no hit for a
stored one with such data.

#### Checked

- 13 logs of earlier builds were taken in, and 11 of those fights read again
  from their captures (3.5 s in all). Every key press and hidden time came
  through unchanged. The two latest fights came out the same but for names
  and one attack now counted for the character it belongs to; three older
  ones gained hits the decoder of the time had dropped (76 → 96, 77 → 88,
  48 → 57).
- The map's rules were run on the fights in 33 stored captures: circles,
  reactions and Break damage add up to all of the damage in each of them.
- The page was looked at in a browser at 1440x900 and 1180x700, with made-up
  fights: a boss, six enemies at once, a 3.6-second one, a four-minute one
  with four characters, and one with no hits.
- Not checked: the installed app. That is, a new fight arriving in the list
  while the game runs, and a video opening from the app.

### Hits

Every hit is one exchange on the game channel. The client reports it, in a
call whose arguments name the type `FCharacterForNet`; the server answers
with the same request number. The decoder is
[`hits.rs`](crates/nte-protocol/src/hits.rs), the pairing of the two is
[`hits.rs`](crates/nte-engine/src/hits.rs) in the engine, and
`nte hits <file.pcap>` lists a capture's hits fight by fight, with totals per
attacker and per target.

**The server's answer is decoded in full**:

```text
1 bit    always 1
u32      request number, the same as in the client's report
u32      0
unit     the attacker
u16      count of hits, then for each:
  unit   the target
  f32    the target's health after the hit (1 when the hit defeats it)
  u32    0
  u32    state: 0 alive, 1 defeated by this hit, 2 removed
  u32    0
  u32    a flag, 0 or 1
  u16    count of changes
  u16    0
  then for each change: i32 key, u8 0, i32 value
u16      0
u16      count of effects, then for each: unit, f32 amount
f64      the server's clock, in seconds
4 bits   flags, then a name
```

A unit is 3 bits of kind, then a name holding the character's id (kind 1, one
of the player's characters), four `u32` and three `i32` (kind 0, a monster
or an object) or four `u32` and four `i32` (kind 2, something that belongs
to a kind 0 unit and has health of its own; see below). Every standard hit
has three changes: key `1030` is
the change to the target's health, negative for damage, and the number the
game shows; then two keyed `1055`.

**The client's report is decoded in part**: its request number, and for each
hit three numbers keyed `1036`: the damage the client worked out, the
target's health as the client last saw it, and the target's maximum health;
the effect that dealt it (see What dealt a hit); and the calculation of the
damage, of which the critical factor is kept (see Critical hits).

What was checked, on six captures of game version 1.6.x:

| Check                                                         | Result                                                            |
| ------------------------------------------------------------- | ----------------------------------------------------------------- |
| Answers that read to their last bit                           | 1,251 of 1,251, giving 1,457 hits                                 |
| Answers paired with a report by request number                | all                                                               |
| A target's health equals its previous health minus the damage | 1,306 of 1,322 hits on a target seen before; see below for the 16 |
| Six numbers read off the first fight video                    | each is a decoded hit of that fight, by the right character       |
| Report and answer list the same number of hits                | 1,224 of 1,251; the others get no maximum health                  |

**Kind 2 units were missed at first.** The table above counts the answers
the decoder recognised, so it could not show what it skipped. In a later
capture with two Nestbound Bird fights, 26 of 155 answers named a unit of
kind 2 and were dropped: the hits on the level 70 cage of red threads the
boss wraps itself in, which has its own health bar (195,353) while the boss
takes no damage. With kind 2 read, all 155 answers of that capture decode,
the cage's health adds up hit by hit, and the numbers on the video
(12,078 three times, 2,903, 17,818, 7,749) are decoded hits. The cage is
listed as an enemy of its own. Its last number was 0 in the first fight and
1 in the second. When the second fight ended with the cage still up, it hit
itself for twice the health it had left; like other such hits this is
listed under "(the game)" and not counted. Fight logs written before this
fix lack those hits; `nte hits` on the capture has them.

What the decoded hits show:

- **The server usually applies the client's damage as it is**, but not always.
  Where it applies 5 or 10 times as much, the effect has 5 or 10 stacks: the
  report gives the stacks next to the effect, the client's number is for one,
  and the server multiplies (Zankou's Heartwrench, 48.4 a stack, lands as 242
  or 484). Smaller differences, mostly 1.03 to 1.4 times, come right after a
  buff changed: in several cases the ratio is exactly the one by which the
  client's own next calculation grew, so the server had the buff first. That
  it is always so is a guess. The two never differ by the critical factor:
  the client rolls, and the server keeps the roll. The server's number is
  the one listed.
- **The client's "health before" lags** while earlier hits are unanswered, so
  it is not used.
- **No damage is missing between hits.** An earlier version found a "Beyond
  the Rails" boss losing 2,000 to 10,000 more than the hits on it add up to.
  Those were hits it had skipped: the server puts a table of names in front
  of some messages, and the answers behind one were not read (9 in the
  captures at hand, one of 36,259). They are now. Over nine captures (1,874
  hits) the health is what the previous hit left in 1,775 of 1,787 cases; the
  other 12 are 10 characters who had regained health and 2 bosses starting
  anew.
- **Removal.** After a defeat the server sends a record with state 2, no
  changes and the target as its own attacker; these are counted, not listed.
  Once, three monsters of one encounter were each hit by themselves for their
  whole health in the same instant, with 18,001 health left on one of them:
  the game ending the encounter. Such hits are listed as "(the game)" and not
  counted as damage.
- **Monsters hitting the player** use the same exchange, with the monster as
  attacker and the character as target.
- **Breakable objects** are hits on a target with a maximum health of 1.

Not decoded, and so not shown:

- The rest of the client's calculation: the damage before the factors, the
  factors for damage bonuses, the target's defence and its resistance, and the
  element's number are found (the layout is in
  [`hits.rs`](crates/nte-protocol/src/hits.rs)) but not given out. Their
  names are read off their values, not checked against the game.
- The flag (it is 1 for critical and other hits alike), the two `1055` changes (the first is 0 in most hits, up to 31 in
  "Beyond the Rails"), the effect list (seen once, with a character and
  22,360) and the name some answers end with (a character id).
- A monster's level, and which monster a target is when nothing names its
  spawner (see Which monster).

The running app reads hits live: the overlay's meter shows them and the fight
log lists each one.

#### Critical hits

The client rolls for critical hits itself and says so in its report. After
each hit's effect comes the calculation of its damage: the damage again, the
element, the damage before the factors, and the factors. The first factor is
1 for a normal hit and the attacker's critical damage for a critical one (3.64
for Blackbird, 4.04 to 5.65 for Zankou, 3.04 to 3.62 for Nitsa, as buffs come
and go). A hit is critical when it is above 1.

- **Checked against the video** of a Nestbound Bird fight: the game draws a
  critical number large with a burst of spikes, a normal one small and plain.
  29 hits with a factor above 1 have the burst and 9 with a factor of 1 do
  not, among Zankou's, Blackbird's, Nitsa's and the boss's. None disagreed.
  Size does not tell: 72,212 was plain and Zankou's 1 was critical.
- **Break damage is never critical.** The client rolls for it too, but the
  damage does not use the roll, and the game draws it plain (589,610 with an
  unused factor of 4.715).
- **Not every hit has a calculation**: 12 of 1,874 in nine captures do not, or
  their report could not be matched. They are listed as neither. The boss's
  own `reduceHP` is one kind.

`nte hits` marks critical hits in the listing and has them in the CSV
(`critical`: true, false or empty); the fight log has `critical` on each hit.

#### Break bar

The server tells the client the attributes of each unit by name, in call #501
of channel 4 ([`attributes.rs`](crates/nte-protocol/src/attributes.rs)): all
of them when the unit appears, then each one that changes. The game's word for
Break there is "Unbal":

| Attribute       | What it is                                                                              |
| --------------- | --------------------------------------------------------------------------------------- |
| `UnbalMax`      | The full bar: 70 for the Nestbound Bird, 8 to 50 for others                             |
| `UnbalMaxTemp`  | The same with what lowers it for a time (50 to 45 to 40 in a "Beyond the Rails" fight)  |
| `UnbalCurrent`  | What is left                                                                            |
| `UnbalSpeed`    | How much comes back per second while Broken                                             |
| `BalancedState` | 1 from the moment the bar is empty (the enemy is Broken) until it is full again, then 0 |

The message names no hit. It comes with the hit's answer or up to a tenth of a
second later, one value for all hits since the last, so the engine
([`break_bar.rs`](crates/nte-engine/src/break_bar.rs)) gives what the bar lost
to the last hit before it and says how many hits share it. In nine captures
the bar went down 1,104 times, never without a hit; 919 times there was one
hit only.

- **Each attack takes a fixed amount.** 72 effects took something more than
  once as the only hit, and each took the same every time, whoever the enemy
  was and critical or not: 0.160 for Zankou's Flickering Shadow, 0.900 for
  each strike of Sanguine Dash, 1.300 for Nitsa's
  `GE_Player_Nitsa_Sup_Skill_3_Damage`. No other table was used, so this is
  the strongest sign that the pairing is right.
- **Checked against the video**: the bar on screen measured 89.4% where the
  decoder has 62.467 of 70 (89.2%). One frame was measured.
- **The Break.** Zankou's Sanguine Dash in its last form
  (`GE_Player_Zankou_SkillForce_Damage`, a hit for 1) empties what is left at
  once, 65.485 of 70 in one fight; so does the Nestbound Bird's own
  `act15_reduceHP`. Break damage followed each of the 45 emptied bars, 0.1 to
  0.2 s later. On the video the bar shatters there.
- **While Broken** the bar fills up again, ten updates a second, and hits take
  nothing. Zankou's damage over time never takes anything and is left out.
- **Not known**: what a hit took when several share a value, and the bar of an
  enemy that appeared before the capture began, until it is hit twice.

`nte hits` lists it ("Break -0.900 to 68.18 of 70", ", Broken" when the bar was
emptied) and writes `break_taken`, `break_hits`, `break_left`, `break_max` and
`break_emptied`; the fight log has `breakBar` with the same on each hit that
took something. The overlay's meter and the Fights page show both (see
"Overlay" and "Fights page"); neither was seen on a live fight yet.

### What dealt a hit

**One hit is one target damaged once**: one damage number on screen. An
attack that strikes three enemies is three hits, each naming its target, so
damage can be told apart per enemy.

The client's report names **the gameplay effect that dealt each hit**, by a
number ([`hits.rs`](crates/nte-protocol/src/hits.rs)). For each hit the
report has:

```text
unit     the attacker (a character)
unit     the target
4 bits   flags; with the second set, 16 more bits follow: the effect's stacks
u32      the effect's number
...      u16 11 and a u16 count with the fourth flag set, else a u32 count
```

The number is the effect's `UniqueIndex` in the game's
`DT_GameplayEffectMappingData` table: 5253 is
`GE_Player_Zankou_Branch1_Damage`. `nte tables` writes that table to
`effects.json` with, for the effects that deal damage, the ability
(`GA_Zankou_Melee`), the element and the kind of damage. The kind is a
letter in the data; which abilities' effects carry which letter gives its
meaning (A basic attack, X plunge, E skill, Q ultimate, H support skill, Z
critical riposte, R Esper Cycle), a reading that holds for the eleven
characters checked but that no table spells out.

What a hit is called ([`effects.rs`](crates/nte-engine/src/effects.rs)):

1. the label of the kit's damage ratio that lists the effect, cut to the
   attack it names: `GE_Player_Zankou_Branch1_Damage` is "Flickering
   Shadow", "Lockdown: 3rd Instance DMG Ratio (Mental) & Scattered Thoughts
   Gained" is "Lockdown". The "extra" damage of an attack
   (`..._Evolve_Skill_Extra_Damage`) goes by the attack's label;
2. else the name of the effect's ability with the effect's own name cut
   short: "Wildfire (Branch2)". A ratio labelled only "DMG Ratio" or "1st
   Instance Ratio" names nothing and ends up here too;
3. else, for a monster's own effect, the monster's name: "Nestbound Bird
   (act15_reduceHP)";
4. else the effect's own name, cut short;
5. without a report, the section its attacker started last (see Skill use).

| Capture                             | Hits by characters | With an effect number | Named by the game data |
| ----------------------------------- | ------------------ | --------------------- | ---------------------- |
| Two Nestbound Bird fights           | 145                | 145                   | 145                    |
| A session from its login, 16 fights | 437                | 437                   | 437                    |
| Sculpture Gallery, six monsters     | 46                 | 46                    | 46                     |
| Open world, two characters          | 156                | 156                   | 156                    |
| A boss fight                        | 59                 | 59                    | 59                     |

Hits by monsters carry no effect number that is read.

- **It is read, not guessed.** Naming a hit by the section started last put
  12 of Zankou's lingering ticks under the wrong attack in one fight; the
  effect says "Heartwrench" for each.
- **Break damage.** The effect `Buff_Tenacity_damage`, shared by all
  characters, is listed as "Break damage". In the recorded Nestbound Bird
  fight its hit of 589,610 (38% of the boss's health) lands in the frame the
  bar under the boss's health empties and the screen shatters. Each
  character dealt one such hit in that fight (see Break bar).
- **Nitsa's names come from the fallback texts** ("Dread Manifest",
  "Lockdown"): the game data has her kit in Chinese only (see
  Character kits).
- **The boss's own effect** (`GE_boss_33_act15_reduceHP`) is listed as a hit
  by the character on the field (30,544 once): the boss losing health
  through its own mechanic.
- **A hit counts for the character whose kit its effect belongs to.** The
  game reports what a character off the field does under the one on the
  field: Blackbird's "Forsaken Bird: Coordinated Attack"
  (`GE_Player_BlackBird_SkillAssist_Damage`) came with Nitsa, Zankou or
  Daffodill as its attacker, 8 hits for 320,219 in two captures. The
  effect's name says whose it is, so those hits are Blackbird's in the
  meter, the fight log and `nte hits`; the reported attacker is kept
  (`reportedBy` in the log, `reported_by` in the CSV). That effect is the
  only one the captures have this way: Zankou's lingering "Heartwrench" is
  already reported as his. A character that borrows another's ability
  would be credited to the lender; none was seen.
- **Seen live once**: a Nestbound Bird fight on 27 December (21:26 UTC),
  108 hits, every one named; the overlay drew them as they landed.
- **One effect per report is assumed** when a report lists fewer effects
  than hits.

### Which monster

A hit names its target by the spawner that made it (the unit's four
numbers), a group and a member, not by what it is. Three things turn that
into the name the game shows ([`monsters.rs`](crates/nte-engine/src/monsters.rs),
with the wire side in [`monsters.rs`](crates/nte-protocol/src/monsters.rs)
and the table `monsters.json` from `nte tables`):

1. **Its spawner**, in the open world. The game's handbook lists the
   spawners of each monster, and many spawners are named after theirs
   (`Monster_mon_015_004_001_Event`): 363 spawners of 28 monsters.
2. **The stage the server announces**, in an instance: a call with the
   stage's spawner and its row in the game data (`EquipmentCloneMonster_001`,
   `Abyss_16_12_0`). For a Console instance the row lists what each group
   of monsters is; for "Beyond the Rails" the stage's monsters, used when
   there is only one kind. The two halves of a run share one spawner, and
   the second entry is what makes the same target "Serenetti" after
   "Mammon".
3. **The arena**, for a world boss, whose spawner is in no table: in the
   arena of `WorldBoss_Boss33` a monster nothing else names is taken to be
   the Nestbound Bird. An assumption, right in the three fights recorded.

What a monster summons (the Nestbound Bird's cage, which has health of its
own) is named for its class: the client tells the server the class of each
summon and its number (`Boss_33_Summon`), shown as "Nestbound Bird summon".
The game has no name of its own for it.

Enemies of one name are numbered from the second: "Haunted Record Player",
"Haunted Record Player 2". One that nothing names stays "enemy 1".

| Capture                             | Targets named | Hits on them |
| ----------------------------------- | ------------- | ------------ |
| Two Nestbound Bird fights           | 3 of 3        | 146 of 146   |
| A Nestbound Bird fight              | 1 of 1        | 59 of 59     |
| Open world, four kinds of monsters  | 14 of 14      | 159 of 159   |
| Sculpture Gallery                   | 6 of 6        | 46 of 46     |
| "Beyond the Rails", both halves     | 1 of 1        | 602 of 602   |
| A session from its login, 16 fights | 8 of 27       | 117 of 437   |
| A session with the Black Tome       | 2 of 12       | 36 of 151    |

- **A spawner is named, not a monster.** Everything one spawner makes gets
  one name. In one open-world group six targets share a spawner, five with
  71,347 health and one with 329,069: all six read "The Vishnus", and one
  of them probably is something else.
- **Open-world coverage is partial**: the last two rows are monsters whose
  spawner is in neither table.
- **The group is taken to be the stage's spawn entry** from one Sculpture
  Gallery run (three, one and two monsters, as the row lists them).
- **A stage with several kinds** of monsters in "Beyond the Rails" names
  none; matching by maximum health could.
- **A capture that starts inside an instance** has missed the stage call.
- No names were checked against the game's own on screen except the
  Nestbound Bird's.

### Skill use

Each character of the team has a channel of its own, and on it the client
tells the server every animation section the character starts
([`skills.rs`](crates/nte-protocol/src/skills.rs)):

```text
u32      the ability: its handle in this session, times two, plus one
10 bits  the value 2
name     the section: Melee1, Skill2, PowerSkill1, FrontEvade, ...; or none
...      about 600 more bits, not decoded
```

A name is written as text, or as a number for the names every Unreal game
has built in. An animation with one section only uses the built-in name
`Default` (204): Nitsa's ultimate is such a call, and was dropped while the
number was read as a single byte.

**Which ability a call is for** comes from the server
([`abilities.rs`](crates/nte-protocol/src/abilities.rs)). It names each
ability class once (`.../GA_Nitsa_UltraSkill.Default__GA_Nitsa_UltraSkill_C`,
in the export table a message starts with) and lists a character's abilities
on that character's channel as a handle and the class's id. In a capture
that starts with a login, 415 of 437 hits follow a call whose ability is
known this way, with none wrong among the 14 abilities checked by hand; the
rest are calls of abilities all characters share. A capture that starts
mid-session only learns the abilities granted while it runs, and a call
without a section then shows as `Default` or `ability <number>`.

Two calls on the part of the character that runs its abilities have this
shape: #74 starts an animation, #84 moves it on to another section (the next
attack of a chain). Numbers are as in game version 1.6.x.

`nte hits` gives each hit **the section its attacker started last**, up to
15 seconds before the client reported the hit, in the "after" column, with a
table of damage per character and section for each fight. In the first
recorded fight the 215,560 hit lands under Zankou's `PowerSkill1`, and
128,678 under Nitsa's `Skill3`.

**Whose skill call it is** is not in the call. It is found in one of two ways
([`hits.rs`](crates/nte-engine/src/hits.rs)):

- **By name.** The first time in a session the server mentions a character's
  blueprint (when the character appears) or one of its animations, it sends
  the asset's path on that character's channel:
  `/Game/Blueprints/Character/Player/player_076_shinku`. The number in it is
  the character's id less 1000. This is certain.
- **By its hits.** A capture that starts mid-session can lack those paths.
  Then each hit reported within 1.5 seconds of a skill call counts as a vote
  that the call was its attacker's. This worked for two characters taking
  turns; with a full team's effects landing at once it gave wrong answers
  until the names were used.

| Capture                                    | Characters found by                                     | Player hits with a section |
| ------------------------------------------ | ------------------------------------------------------- | -------------------------- |
| First session, one fight                   | name                                                    | 72 of 72                   |
| Four other open-world and Console captures | name; hits for Zankou in the two that start mid-session | 760 of 760                 |
| "Beyond the Rails", two teams of four      | name, all eight                                         | 541 of 602                 |

The 61 without one are hits by a character that had started nothing for 15
seconds: effects left on the field by characters who had been switched out.

What this is and is not:

- **A link by time, not by cause.** Damage from an effect that lingers is
  listed under whatever its owner did last. A character's ticking damage
  after it leaves the field shows up under `DissolveMontage`, the animation
  of leaving.
- **Hits no longer depend on it.** A hit by a character is named by the
  effect in its report (see What dealt a hit); the section is kept beside it
  in the fight log and the CSV, and names a hit only when no report was
  seen.
- **The game's section names, not display names.** `Melee1` to `Melee5` are
  the basic attack chain, `Skill` and `Skill1` to `Skill3` the skill,
  `UltraSkill` the ultimate, `Appear` and `AppearMelee` switching in, `QTE`
  the assist; these readings are from the names alone. No table of the game
  data lists sections.
- **A call without a section** goes by its ability (`UltraSkill` for
  `GA_Nitsa_UltraSkill`) when the capture has it, else by `ability <number>`,
  a number that means nothing outside the session.
- **A hit right after a section starts may belong to the one before.** 124
  of the 1,373 linked hits (9%) were reported less than 0.1 seconds after
  their attacker started a new section. An attack that had not finished could
  have dealt those; the traffic read so far does not say.
- Another call on the same part carries tags such as
  `Event.Montage.Player.Skill.3`, which look like the moments inside an
  animation that deal damage. It is not decoded.

#### Checked against a video

The first recorded fight (12 seconds, Zankou then Nitsa against one monster,
41 hits) was compared frame by frame with its video, whose frames carry the
recorder's clock.

| What was compared                                   | Result                                                                                                                                        |
| --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| When damage numbers appear (20 of them)             | Each 0.2 to 0.3 s after its decoded hit report, in the decoded order                                                                          |
| Who dealt a hit                                     | The game draws Zankou's numbers pink and Nitsa's blue; every number seen has its decoded attacker's colour, Zankou's off-field ticks included |
| Zankou `PowerSkill1`                                | The 5-second cooldown of his skill button starts in the frame after the call                                                                  |
| Nitsa `AppearMelee`                                 | The interface switches to her 0.15 s before the call                                                                                          |
| Nitsa `Skill1`, `Skill2`, `Skill3`                  | Her skill button flashes within 0.1 s of each call: three presses of one button                                                               |
| The 128,678 hit under `Skill3`                      | It ends the cinematic the third press starts; nothing else happens in between                                                                 |
| Nitsa's section-less animation (`animation 299507`) | Her skill button pulses and a cinematic starts as it is called: a cast of her skill that has no section name                                  |
| Zankou `Melee1`, `Branch1`, `MagicMelee1` and `2`   | Agree with what is on screen (red slashes, then purple ones after the skill); nothing on screen names them                                    |

So the calls are what the names suggest, and they arrive when the player
acts. What a video cannot show is which section dealt a hit that lands as the
next section starts: five hits of this fight (9% of its damage) come under
0.1 s after a section change, the 43,933 under `Skill2` only 0.03 s after.
One fight with two characters was checked; a full team was not.

### What the recorded fight shows

One fight of about 15 seconds with Zankou (`1036`) against three monsters, in
the first capture. Call numbers are as seen in that session.

| Who    | Channel, call             | Count | What it carries                                                                                                          |
| ------ | ------------------------- | ----- | ------------------------------------------------------------------------------------------------------------------------ |
| Client | 5, part calls #74 and #84 | 13    | Skill use, by animation section name: `MeleePre`, `Branch1`, `PowerSkill1`, `MagicMelee2`, `FrontEvade` (see Skill use)  |
| Server | 5 (properties)            |       | The same skills echoed back (`Zankou_PowerSkill1`), cooldown tags (`CoolDown.Player.Skill.ShortPress`)                   |
| Client | 3, #101                   | 48    | Hit reports: one to three hits per call, each about 2,780 bits, naming `FCharacterForNet` and the attacker's id          |
| Server | 3, #150                   | 48    | One answer per hit report: the health change and the target's health afterwards (see Hits)                               |
| Server | 4, #501                   | 32    | Attribute changes by name: `UnbalCurrent` on every hit; `MaxHP`, `Atk`, `UnbalMax`, shield values when a monster appears |

The client reports its own hits and the server answers, so both damage dealt
and the target's remaining health are on the wire. In the answers, the change
is a whole number (−567, −3,465, −4,939, −757 on four consecutive hits) and the
health left is a 32-bit float; over those four hits each health value equals
the previous one plus the change (44,749 → 44,182 → 40,717 → 35,778 → 35,021).

Hit reports, their answers, skill use and attribute changes are decoded since
(see Hits, Break bar and Skill use); of the attributes only the Break bar is
used.

## Roadmap

1. **Real captures.** Done once; repeat per patch and per new character.
2. **Protocol decoding.** Channel and call framing is built, and the
   instance the player is in is read. Next: more instance kinds (EXP runs,
   "Beyond the Rails") to learn their ids. Hits are decoded from capture
   files: damage, health left and maximum health per target, and the
   animation section the attacker started last, checked against one fight's
   video. Next: display names for sections from the game data, the damage
   events inside an animation, then attribute changes.
3. **Combat log.** The running app keeps a log per fight (key presses, skill
   calls, hits), shows it on the overlay, and stores it for the Fights page.
   Next: comparing fights with each other, kit texts on the HUD.
4. **Pull tracker.** History, pity counters and the stored, merged history are
   built, capture can start with the game, and the game's own counters from
   the login data are shown beside the counted ones. Next: a login after a
   known number of rolls to confirm those counters, the per-board roll counts,
   recording rolls as they
   happen (needs a capture that contains a roll), planning.
5. **Simulation.** A stats/damage model checked against captured numbers, used
   to compare builds.

## Game data

The network data names everything by internal id. Display names, and later
stats and skill tables, come from the game's own files, which the community
project [Waifus-Grace/NTE_Assets](https://github.com/Waifus-Grace/NTE_Assets)
extracts after each patch. It is not in this repository. One clone of it
sits outside the project and serves the main checkout and every worktree:

- **Where.** The folder `KANTEI_ASSETS` names (a full path), else `Projects\nte-assets` in
  your home folder. `nte tables` reads it by default; `--assets <folder>`
  names another. `scripts\update-assets.ps1` clones it when it is missing
  (about 7.5 GB to fetch, 12 GB on disk with its history).
- **Backup.** A private mirror, `thisfrontenddev/nte-assets-mirror` on
  GitHub; its address is the script's `-Mirror` default. The same script
  pushes to it after each fetch. Should upstream disappear, the script
  clones the mirror instead, and an existing clone goes on as it is.
- **Claude's sessions** may read the folder without being asked
  (`Read(~/Projects/nte-assets/**)` in `.claude/settings.json`). That rule
  names the usual place only: a folder named with `KANTEI_ASSETS` asks.
  The rule is for the Read, Grep and Glob tools; a shell command can still
  ask. The guard still refuses a search or a listing of the whole folder,
  and the common ways to change it (the edit tools, `rm`, `mv`, a redirect,
  `git reset` and the like).
- **Which version.** `crates/nte-engine/data/source.json` holds the commit
  of the game data the committed tables were made from.
- **Builds and CI do not need it.** The tables and pictures made from it are
  committed. Only `nte tables` and the update script read the folder.

| Folder                              | Holds                                       | Size on 27 Dec 2026 |
| ----------------------------------- | ------------------------------------------- | ------------------- |
| `Localization/<language>/game.json` | every text the game shows, by table and key | 152 MB              |
| `DataTable`, `DataTable_4N`         | the game's data tables as JSON              | 307 MB              |
| `Text`                              | dialogue and interface text                 | 12 MB               |
| `UI_Icon`                           | item, skill and character icons             | 565 MB              |
| `UI`                                | interface images                            | 3.1 GB              |

### Tables generated from it

`nte tables` (crate `nte-gamedata`) reads the folder and writes the tables
the app embeds, in `crates/nte-engine/data`:

| File             | Holds                                                                                                                             | From                                                                                                                                                                                                                   |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `names.json`     | name and rank of characters, arcs, items and boards                                                                               | `Character/DT_Character`, `Fork/DT_ForkItemData`, `Inventory/DT_ItemConfig`, `Inventory/DT_ItemQuality`, `Monopoly/DT_MonopolyCellDataTable`                                                                           |
| `instances.json` | name and kind of instances and of world boss arenas                                                                               | `CloneSystem/CloneSystemDataTable`, `CloneSystem/DT_CloneOverviewRow`, `DT_GameplayEntrance`, text tables `ST_AbyssBattle`, `ST_ActorName`, `ST_Output`                                                                |
| `effects.json`   | each gameplay effect by its number, with the ability it belongs to, the kind of damage and the element for those that deal damage | `Skill/DT_GameplayEffectMappingData`, `Skill/DT_SkillDamageData`                                                                                                                                                       |
| `monsters.json`  | what names a hit's target: monster names, the spawners and instance stages of each monster                                        | `DT_MonsterManualConfig`, `DT_AISpawnerRefreshConfigCollect`, `CloneSystem/DT_CloneMonsterConfig`, `PackData/DT_MonsterPackData`, text table `ST_ActorName`                                                            |
| `source.json`    | commit of the game data, game version and language the two were made from                                                         | the clone's `.git`, the folder's README                                                                                                                                                                                |
| `kits.json`      | what each character's abilities do, their damage ratios, the glossary terms they use, and the Esper Cycle reactions               | `Character/DT_CharacterAbilityConfig`, `Skill/DT_GameplayAbilityTipsData`, `NounsExplanation/DT_NounsExplanation`, `Character/DT_Character`, `Reaction/DT_ReactionElementTypeData`, `Reaction/DT_ReactionDetailUIData` |

`nte tables --icons apps/desktop/src/assets/game` copies the pictures the app
shows into the app: characters' faces, their ability icons and the reaction
icons, with `characters.json` (each character's element, for the reactions).

Every name is resolved through `Localization/en/game.json`
(`--language` picks another). The files are written one id per line in a
fixed order, so a patch shows up as a readable diff.

Two files in the same folder are kept by hand. `texts.fallback.json` holds
English for text keys the game data has in Chinese only (see Character
kits). `names.fallback.json`
names ids the data tables list but the text does not name yet. The command
says which ids are still unnamed (as of 1.6.6: `1044`, `1999`,
`Lottery_Huili`, `fork_ellie`, `fork_nitsa`, and 148 minor items), and
which fallbacks the game data has caught up with and can be deleted.

### Character kits

A capture names an attack by its animation section (`Skill2`, `Branch1`).
What that attack is meant to do is in the character's kit, so the kit is
read first:

```powershell
cargo run -p nte-cli -- kit                   # the characters that have one
cargo run -p nte-cli -- kit Zankou --active   # without passives and traits
```

It prints, in the game's own words with the markup removed:

- each ability's parts with their titles ("Redirect Skill: Sanguine Dash",
  "Redirect Skill: Soulcross": two forms of the same key);
- its damage ratios, with how the figures add up (`{0}% *4 + {1}%`) and the
  gameplay effects that carry them. Those effect names contain the section
  names of the wire: `GE_Player_Zankou_Branch1_Damage` belongs to "Flickering
  Shadow", the held basic attack, which a capture shows as `Branch1`;
- the glossary terms the texts use (Heartwrench: "Deals 1 instance of
  Incantation DMG to the target per second for 30s, up to 10 stacks");
- the character's element and the Esper Cycle reactions it takes part in.

On Esper Cycle: switching to a character whose element reacts with the
outgoing one's while the Cycle gauge is full triggers the reaction, and the
incoming character casts its Support Skill (ability `GA_<name>_QTE`). The
eight reactions and their element pairs are in the file.

Limits:

- The ratios' figures per level are not in the file, only how they combine
  and which effects carry them.
- The match between effect names and wire sections is by name and has been
  looked at for one character, not checked hit by hit.
- A character newer than the extraction's English text (`1044`) has its
  abilities listed without text; `nte tables` says which.
- **Nitsa's kit is from `texts.fallback.json`.** The game data (the
  Chinese client's 1.6.6) has her texts in Chinese only, though the game
  shows them in English. The file gives English for each text key the data
  names (82 for her), and the generator uses it only where the language's
  own file has nothing:
  - names and row labels ("Lockdown", "Dread Manifest: 1st Instance DMG
    Ratio") are the English client's, as two sites that reproduce its skill
    text give them, word for word alike; none was checked on the game;
  - descriptions are our own translation of the data's Chinese, not the
    client's wording;
  - formulas (`{0}%*2+{1}%`) are the data's own source text.

  `nte kit` says so above such a kit, and `nte tables` lists a key as
  unused once the game data has it, so the entry can be deleted.
- Kits are printed by the command-line tool. The overlay does not show them.

### Looking around the game data

To find where a value lives without opening the folder by hand:

```powershell
cargo run -p nte-cli -- tables --find reaction            # data tables by name
cargo run -p nte-cli -- tables --describe Reaction/DT_ReactionData
cargo run -p nte-cli -- tables --describe Skill/DT_GameplayAbilityTipsData --row GA_Zankou_Skill
cargo run -p nte-cli -- tables --text "support skill"     # the game's texts
```

`--describe` lists a table's columns with a sample of each; with `--row` it
prints one row with its text fields resolved.

### When a game update drops

```powershell
.\scripts\update-assets.ps1
```

The script:

1. fetches upstream's `main` and moves the shared clone forward to it (or
   clones it, the first time). A clone with changes of its own, or an
   upstream whose history was rewritten, stops it with nothing changed. An
   upstream that cannot be reached is a warning: the first time the mirror
   is cloned instead, later the folder stays as it is;
2. pushes the branch to the private mirror. A push that fails is a warning:
   the next run pushes again;
3. runs `nte tables`, which rewrites the generated files, and
   `nte tables --icons`, which copies the pictures;
4. writes `.claude/skills/game-data/map.md`, a map of the folders
   (`-MapOnly` does only this);
5. lists what changed in them.

If step 3 stops, the game data is already updated but the app's tables are
not: teach the generator and run the script again with `-SkipFetch`.

The clone is shared: once it moves forward, `nte tables --check` in any
other checkout says its tables are out of date until that checkout has the
new ones.

An update can also change the tables themselves. `nte tables` guards
against that in two ways, for the generated files and the pictures alike:

- **A changed shape stops it.** Before it writes anything, it checks every
  table, field and text key it reads (listed in
  `crates/nte-gamedata/src/shape.rs`). It names all that does not fit at
  once, and writes no file:

  ```
  - Character/DT_Character, field ItemName: expected a game text (an object with a Key and a TableId), found no such field (similar names there: ItemDisplayName), in 32 of 32 rows (first: 1003)
  ```

- **A large drop is reported.** When more than a tenth of the ids of one
  kind that are in the files on disk are gone (or all of them), it says so
  and still writes the files:
  `LARGE DROP     : names.json: boards: 12 of 13 are gone, 1 now (Lottery_A, ...)`.
  A second run compares with the new files, so it no longer says so.
  Pictures are different: a picture the game no longer has stays in the
  folder, and the drop is told on every run until you delete it there.

It cannot see a value that changed its meaning but not its kind: that is what
the diff is for. The steps for Claude are in the skill `update-game-data`.

Then look at the diff, rebuild and install the app
(`scripts\update.ps1`), and commit the tables and the map. To regenerate without
fetching, or to check that the tables match the folder:

```powershell
cargo run -p nte-cli -- tables
```

```powershell
cargo run -p nte-cli -- tables --check
```

Things to know:

- **It waits on upstream.** New names appear once NTE_Assets has extracted
  the new version, and its English text can trail its data tables. Until
  then a new id is shown as it is; a Beyond the Rails stage is still
  recognised as one by its id (`Abyss_17`).
- **The update is tested with made-up versions only**: no new upstream
  version has appeared since the folder was added.
- **It is about 4.1 GB of files**, and the clone keeps upstream's history
  (7.3 GB packed), so the folder takes about 12 GB.
- **It was in this repository once**, as a git subtree at `repos/NTE_Assets`.
  The old commits still hold it, which is why a clone of this repository is
  large.
- **No licence.** Upstream has no licence file and the content is the game
  publisher's. Keep this folder out of anything you publish, and keep the
  mirror private. The generated
  tables are excerpts of it.
- **Long paths.** Some image paths are over 100 characters. The script
  clones with `core.longpaths`; keep the folder at a short path.
- **A new machine.** Run the script: it clones the folder, and nothing else
  is to set up. Git must be signed in to GitHub for the private mirror.
- **It is no part of the code.** `nte tables` reads it and
  `scripts/update-assets.ps1` updates it.
  `.claude/skills/game-data/map.md` is a short map of its folders for
  Claude, for the rare time one file has to be opened by hand.

## Credits

Protocol starting points (message sizes and markers for pull history) come from
reading the community project
[Golumpa/nte-exporter](https://github.com/Golumpa/nte-exporter). No code was
copied from it.

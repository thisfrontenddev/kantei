# Decisions

One entry per decision: what Kantei does, why, and what it costs. A rule the
code holds is linked, not repeated. What the traffic means is in
[protocol.md](protocol.md). The game data is in [game-data.md](game-data.md).

## Capture

**A Windows raw socket, as administrator, no driver.** Live capture needs an
administrator terminal, or the "Restart as administrator" button in the app.
Nothing is installed on the machine, and nothing touches the game's process.
The costs of this method:

- IPv4 only. Loopback traffic is not seen.
- Windows Firewall can hide some inbound packets from raw sockets. A capture
  that shows outbound traffic only has this as its likely cause.
- A capture listens on one network address. When the address changes while
  the app runs (a VPN connects or drops), the app ends the capture. It starts
  a new one on the address in use, 5 to 7 seconds after the game went quiet
  on the old one ([`follow.rs`](../crates/nte-engine/src/follow.rs)). A fight
  going on at that moment is stored in two parts. `nte capture` does not
  follow: start it again. The reason: a VPN was disconnected during a
  capture, and the app kept listening on the dead address for over ten
  minutes without a word.
- When the game runs and nothing of it arrived for 10 seconds, the header
  says "nothing from the game". The overlay says "No game traffic".

Traffic seen in the seconds before a port is attributed to the game is held
back and released afterwards, so connection handshakes are kept. The game's
ports are found by the process that owns them, with no handle to the game.

**Where the data is.** Capture files in `captures\`, and the session index,
pull history, fights, drift reports and settings in `companion.sqlite`, all in
the data folder (README, "Commands"). The app writes `app.log` there, with
account identifiers masked, 5 MB a file and three files kept. "Keep all
traffic" (Settings, Debugging) makes a capture started by hand keep every
program's traffic, and is off again when the app starts.

**Automatic capture starts with the game.** The login data is sent once. The
board counters, each character's abilities and the player's location are
only in a capture that was running at login. So "Capture while the game
runs" looks for the game's process every two seconds and starts a capture
when it appears. The app itself does this, with no separate service. The
rules are in [`auto.rs`](../crates/nte-engine/src/auto.rs). While the switch
is on, closing the window leaves the app in the notification area, and only
one copy runs at a time.

**Start with Windows is a scheduled task.** "Start with Windows" creates a
task named "Kantei" through `schtasks.exe`. It starts the app at sign-in with
administrator rights and no prompt, hidden in the notification area
(`--background`). The task points at the executable that was running when
the switch was turned on. So the app must run from a place that stays put:
`scripts\install.ps1` copies it to `%LOCALAPPDATA%\Programs\Kantei`. The
cost: the task runs that file with full rights, and the file sits in a folder
the user's own account can write to. Any program already running as the user
could replace the file and gain administrator rights at the next sign-in. A
copy under `C:\Program Files` would close that gap at the price of a prompt
for each install.

**A second task installs a new build with no prompt.** The app runs with
administrator rights, so replacing it needs them too. The task "Kantei
update" (`scripts\setup-update-task.ps1`, once) runs
`scripts\update-elevated.ps1` next to the installed app. That script closes
the running app, puts the staged build in its place and starts it in the
notification area. `scripts\update.ps1` stages a build and starts the task.
A capture in progress ends there and shows as interrupted. This is a
deliberate hole of the same kind as above, usable at any moment. Any program
under the user's account can stage a file and start the task. Delete it when
it is no longer wanted:

```powershell
schtasks /Delete /TN "Kantei update" /F
```

**The old name.** Until 28 December 2026 the app was NTE Companion. Its first
start as Kantei copies the old folders under `%APPDATA%` and `%LOCALAPPDATA%`
([`old_name.rs`](../crates/nte-engine/src/old_name.rs)). The database goes in
last, so its presence says that everything else arrived. A new folder that
has a database is never overwritten. The old folders are never changed or
deleted: that is the user's choice. `scripts\move-to-kantei.ps1` replaces an
installed NTE Companion. It installs the build and creates the tasks under
the new names. Once the data is in the new folder, it deletes the old program
and its tasks.

## Overlay

**Right above the game, not above everything.** The overlay is one
transparent window laid exactly over the game window's picture and kept
directly above the game's window in the stacking order. A window in front of
the game covers the overlay as it covers the game. Working in a window beside
the game leaves the overlay where it is. It hides when the game is minimised
or gone, and when "Hide overlay" switches it off. Nothing is drawn inside the
game, so it shows over borderless or windowed mode, not exclusive full
screen.

**It hides with the game's interface, by the chat bubble.** During an
ultimate's cinematic, a cutscene or a full-screen menu the game hides its
own interface. The app tells by looking at the screen where the game's white
chat bubble is, in the bottom-left corner
([`hud.rs`](../crates/nte-engine/src/hud.rs)). Three looks in a row without
it (about a quarter of a second) hide the overlay. One look with it brings
the overlay back. The login menu and loading screens have no bubble, so the
overlay first shows when the bubble is first found at the current window
size. Holding Alt shows it anyway.

- Why three looks and not one: on five recorded fights, the bubble was
  missing for single frames in two of them. It was also missing for
  stretches of 2.4 to 3.4 s, each an ultimate or skill cinematic. One or two
  misses must not hide the overlay.
- A hide is noticed about 0.17 s late and dated back by that much in the
  fight's record.
- The costs: each look reads a small rectangle of the screen, about twelve
  times a second, and waits for the next screen refresh. The bubble's place
  was measured at 2560×1440 and is scaled by the picture's height. Where the
  interface is laid out differently (another aspect ratio, a HUD scale
  setting) the bubble is never found. The overlay then only shows while Alt
  is held. When a widget is moved over the bubble, or another window covers
  that corner, the check is skipped. The overlay then stays as it was.
  A game mode that draws its interface without the bubble would hide the
  overlay wrongly.

**It never takes a click.** The overlay window lets every click through. To
move a widget (Alt and the left button), the app follows the drag from the
outside. It asks Windows where the cursor is and whether the button is down,
and tells the page how far the widget moved. The game also receives the
click. With Alt held the game shows its cursor, and a click on the picture
does nothing in play. A widget stays inside the game window with a 10-pixel
margin, and a moved widget is remembered relative to its nearest edges.

**Keys are read, never sent.** The app asks Windows which of the watched keys
are down (`GetAsyncKeyState`) every 4 ms, only while the game's window is in
front. Hold times are good to a few milliseconds, on the capture's clock. The
0.3 s that separates a press from a hold is this app's choice, not a value
read from the game. With Alt held, mouse buttons are not logged as attacks.
Reading keys next to the elevated game needs the app elevated too, as
capture does. The watched keys and what is recorded are in
[`combat_log.rs`](../crates/nte-engine/src/combat_log.rs).

**What a fight's record holds.** The record takes the key presses and skill
calls of the 2 seconds before the fight started. The first hit follows the
input that caused it. It takes hits up to 2 seconds after the end. Totals
count hits dealt by the player's characters only. An action on the meter is
the hits of one character under one effect name that landed within 3 seconds
of each other.

**Where it sits, and how it looks.** The default places are one column in the
bottom-left corner, stacked upward from the game's chat pill. At 16:9 that is
the one area the game's own interface leaves free in the open world, the
console instances and "Beyond the Rails" alike. The font is Bahnschrift, a
condensed face that ships with Windows. It resembles the game's HUD type. The
game's own fonts are the publisher's files and are not used. Sizes follow the
height of the game's picture, as the game's interface does. The looks and the
key layouts are chosen in Settings, and
[`DESIGN.md`](../apps/desktop/DESIGN.md) holds the colours.

## Damage per second

The rate is the fight's damage over its active time. The active time runs
from the first hit one of the player's characters deals to their last hit.
It counts only while the game shows its interface. The fight's timer still counts
from the game's enter call to its leave call, so it matches the video.
`perSecond` in [`combatLog.ts`](../apps/desktop/src/lib/combatLog.ts) rates
any fight from its record, old ones included.

- **Why from the first hit.** The game can declare a fight long before the
  first blow. In one fight the call came 19.7 s before it. With the hidden
  time taken off, 12.7 s still counted, and the meter read 9,740 per second
  for hits that all landed within 2 s. From the first hit it read 46,549. An
  enemy's hit does not start the clock: in another fight one landed 3.5 s
  before the player's first.
- **Why without the hidden time.** Nothing is dealt during an ultimate's
  cinematic. In one recorded fight two ultimates were called at 21.19 s and
  26.94 s. The next hits came 2.97 s and 3.15 s later, and not even the
  lingering damage ticked in between.
- **Why to the last hit.** The game's leave call ends the fight some time
  after the last hit. The wait was about 2.0 s in the open world and 0.2 to
  0.7 s in instances. It was 6.7 and 7.0 s in two boss fights, 8 s when a
  fight ends for want of hits, and once 165 s. That wait weighed on short
  fights. One read 28,962 per second with the clock running to the call, and
  65,188 with the clock stopped at the last hit. While the fight is on, the
  clock runs to now: a wait is not known to be the last one until the call
  comes.
- **`nte hits` knows nothing of the interface.** Its "per second" runs from
  the first hit the player's characters dealt to the last, hidden time
  included. So its figure differs from the app's.

## Recording fights

A debug setting, off by default. While it is on and a capture runs, `ffmpeg`
records the monitor the game's window is on. The recording runs from the
start of a fight to 3 seconds after its end, so the last damage numbers are
on it. A fight that
starts within those 3 seconds joins the same video. No video is longer than
10 minutes. [`recorder.rs`](../crates/nte-engine/src/recorder.rs) holds the
rules.

- **The desktop is grabbed from outside**, the way streaming software does.
  The game's window is only looked up, by process id, to learn which monitor
  it is on. `ffmpeg` must be on `PATH`. Without it the setting says so.
- **`gdigrab`, not `ddagrab`.** On an HDR display `ddagrab` gave washed-out
  colours.
- **The NVIDIA hardware encoder** when ffmpeg has it, else `libx264
  ultrafast`, and `libx264` after the hardware encoder failed once.
- **Matroska first, then MP4.** ffmpeg writes an `.mkv`, which stays readable
  when the app is ended in the middle of a fight. A finished recording
  becomes the `.mp4` of the same name with its pictures copied as they are,
  which takes a second and loses nothing
  ([`share.rs`](../crates/nte-engine/src/share.rs)). A recording that stayed
  `.mkv` is still found, and becomes an MP4 the first time "Show in Explorer"
  is used on its fight.
- **A small copy to send.** "Show in Explorer" and `nte share` make
  `fight-…-small.mp4` next to the video. It is the same video encoded again,
  in two passes, to fit in about 9 MB, for chat programs that take 10 MB. The longer
  the video, the lower the copy's resolution. ffmpeg runs at low priority,
  behind the game.
- **The clock box.** Every frame carries the UTC time of day, to the
  millisecond, and the video time in a black box in the bottom-left corner.
  That is the clock packets are stamped with, so a damage number on screen
  can be matched to the message that caused it. The box also covers the
  account id the game prints in that corner. The rest of the monitor is
  recorded as it is: look through a video before sharing it.
- **The first frame is about 0.4 s late**: that is how long ffmpeg needs to
  start. The first hit of a fight is on the video only when something else
  started the fight. If the app is killed during a fight, ffmpeg keeps
  recording until its 10-minute limit.
- A change of the setting made in the app applies from the next fight. One
  made with `nte record-fights` applies when the app is next started.

**Only videos are deleted.** Videos go after 7 days by default, for good and
not to the Recycle Bin. Settings offers 1, 3, 7, 14 or 30 days, or never. The
app looks when it starts and then once an hour. The command line never
deletes videos. A video's age counts from when its file was last written,
which is the end of the fight. Only files named `fight-….mp4` or `fight-….mkv`
are counted and deleted, small copies included. **Lock** on a fight's page
keeps that fight's video and its small copy for as long as the lock is on.
The fight itself stays, with its numbers and timeline, and says its video was
deleted.

## Fights: storage and reading again

**In the database, not in files.** A fight is stored in the table `fight` of
`companion.sqlite`, as a summary and a timeline, both JSON. The list needs
the totals of hundreds of fights without reading every hit of every fight.
The captures are listed in the same database, and reading a fight again needs
its capture. A fight is written whole or not at all, and clearing out
`recordings` to win back disk space does not take the history along. The two
parts are the overlay's own record of the fight, so a field added to the
record needs no change to the table. The `.log.json` files that earlier
builds wrote are taken in the first time the app or `nte log` reads the list,
and stay where they are.

**Nothing deletes stored fights.** Only their videos have a limit. Whether a
fight is locked is a column of its own (`locked`), so reading the fight again
keeps it. A fight that is still on when the app is killed is lost, though its
capture has it. A fight appears in the list about 2 seconds after it ends,
once late answers are in.

**Reading again keeps what only the live run knew.** When the decoder learns
something, stored fights can be read again from their captures ("Read again",
"Read all again from captures", `nte log --reread`). Hits, skill calls, names
and totals are worked out anew. Key presses and the times the game hid its
interface are kept: only the live run knew those. A hit keeps its stored
critical, Break bar, element and effect data when the new reading does not
give them. The result says how many hits did. A fight stays as it was in
three cases. Its capture is gone. The new reading finds fewer hits than are
stored. The new reading has no hit for a stored one with such data.

**A record that cannot be read hides no other.** Records are JSON as the
version that stored them wrote it. One that cannot be read is left out of the
list, and the Fights page and `nte log` say how many were. It is never
overwritten. While it is locked, the clean-up keeps every video that could be
its, for good: delete those by hand in the recordings folder.

## The Fights page

**Fights "like it"** are fights against the same one enemy, or, with several
enemies, in the same place at the same level. In the open world they are
fights against the same enemies. The result compares a fight's damage per
second with those.

**The map** ([`fightMap.ts`](../apps/desktop/src/lib/fightMap.ts)) is worked
out from the fight's record alone:

- **A circle is a cast**: the hits of one attack no more than 1.2 s apart,
  4 s in all. The icon is the ability's, the size its damage. Circles that
  would cover each other are joined into one, which lists them all.
- **Who is on the field** follows the skill calls: a character who starts
  something is on it. Help given off the field (the game's "XieTong"
  abilities) does not count. A start in the second after somebody else came
  in does not count.
- **Esper reactions** are drawn where the switch happened, with an arrow
  from the character who left to the one who came in. A bar on the enemy
  shows how long the reaction lasted. Which reaction it is follows from the
  two elements. The bar ends with its last hit where the reaction's damage
  was seen. Without damage, its length is the one in the game's text. The
  bar is then faint with a dashed edge: that one is worked out, not seen. A
  character who came in without a Support Skill gets a reaction only when
  its damage was seen, and the card says so.
- **A switch that set nothing off** has a small circle on its arrow, and its
  card says why. The reasons: the same element twice, two elements that do
  not react, or two that do without a Support Skill or damage of the
  reaction. For the
  last one the likely cause is a Cycle gauge that was not full. The gauge
  itself is not read from the traffic.
- **Colours are the elements'**, after the game's own signs. Chaos and
  Psyche are moved a little apart, because colour-blind eyes cannot tell the
  game's violet and blue apart. Characters who share an element get shades
  of its colour, and every face carries its element's sign.
- **Broken** marks when a Break bar was emptied, with the Break damage that
  followed. It belongs to no attack, but it can be a large part of the
  total. **Grey** is a time the game hid its interface, which the rate
  leaves out.
- **The scale** is 12 pixels for a second, so a long fight is wider than the
  page. It scrolls sideways while the characters stay in place. A fight that
  is too long by a quarter or less is squeezed in instead.
- Circles, reactions, Broken marks and Break damage add up to the fight's
  total damage. A test holds that. Buffs add nothing to it: what a buff
  changes in the numbers is not read.
- **Buffs** are bars under the characters' lines, one row for each buff the
  game names on each character, with the character's face, in the
  character's colour and for as long as the buff was on. A character who
  only got a buff has a row but no line. The bar ends where the server
  removed the buff. When the removal was not seen, it ends where the buff's
  own duration runs out (counted from the last time it was put on), faint
  with a dashed edge: that end is a guess, and the card says so. A buff
  with no duration that was not removed runs to the fight's end; when its
  character left the view with it on, that bar is dashed too, and the card
  says when. One on since before the fight starts at the left edge; one
  that was over before the fight started is not drawn. The map keeps the
  six buffs on for the longest and counts the rest. The game's inner
  effects (cooldowns, counters), which it never shows, are not drawn and
  not listed: `nte log` has them.

**"Open video"** asks Explorer to open the file, so the player does not run
as administrator.

## Pull history

**The app never requests pages.** Asking the server for a page would mean
sending forged packets on the game's connection (README, "Ground rules"). So
"to complete the history" means the app tells the player which pages to open
in the game, and stores them as the player does.

**Every page seen is stored**, merged across captures in `companion.sqlite`
(tables `pull` and `pull_sync`), one history per kind of board, so the
history survives the capture files. During a capture each page is stored
within about a second of arriving. Older captures are read once, the first
time the history is asked for. `nte pulls --rescan` reads every recorded
capture again, for use after an update that reads more from the same
traffic. Nothing stored is lost by it.

**The game's page count** is read when the history opens. With it the app
can say which pages are still to open, and recognise the last page even when
it is full.

**Gaps and minimums.** Where two stretches of pages cannot be proven to
follow one another, the history keeps a mark between them. Every count that
crosses the mark is shown as a minimum. A mark goes away when the pages
across it are seen in one capture.

**Fresh pages win.** Stored entries that disagree with pages seen now are
replaced.

**The merge rule and its weak case.** Merging is exact when two stretches
share an entry at the start of a second: all entries of one multi-roll share
a timestamp. When they only meet inside one such group, they are joined by
their longest overlap. That could be wrong if a multi-roll holds repeated
identical runs. Paging through in one capture avoids relying on it. The logic
and its tests are in [`pull_cache.rs`](../crates/nte-engine/src/pull_cache.rs).

## Development

**The shape of the data is checked three times.** The same data passes
through the database, the app and the pages, and `bun run check` fails when
they disagree:

- **App and pages.** The types of what the pages are sent are written once,
  in Rust. `bun run types` makes `apps/desktop/src/lib/wire.ts` from them
  (crate `ts-rs`), and `types.ts` passes them on. To change a field, change
  it in Rust, run `bun run types` and follow the type errors in the pages.
  The test in
  [`wire_types.rs`](../apps/desktop/src-tauri/src/wire_types.rs) compares the
  file with the Rust types and names each field that differs. Which command
  returns which type is written by hand in `backend.ts`. `bun run types`
  builds the desktop crate, so a new clone needs `bun run web:build` once
  before it.
- **Database versions.** A test in `nte-store` upgrades a database of every
  older version, with rows in every table, and compares every value. A new
  entry in `MIGRATIONS` needs rows in `ROWS` next to that test, with a value
  in every new column, and its fingerprint in `SHIPPED`. An edit to a
  shipped entry fails. An entry that changes stored values on purpose needs
  an exception there.
- **Stored fights.**
  [`stored_fights.rs`](../crates/nte-engine/tests/stored_fights.rs) keeps a
  made-up record of each older shape and checks that it opens with all it
  holds. A field added to a record is an `Option` or has a default. One that
  is renamed keeps its old name as an alias.

**The installed app is not for trying things out.** Two scripts make a safe
place next to it, and both work while it runs and records. The steps are in
the skills `refresh-test-data` and `test-window`. What they guarantee:

- `refresh-test-data.ps1` lets SQLite make the copy, so fights that are only
  in the "-wal" file are in it. The source is opened with nothing written
  next to it, not even SQLite's helper files. In the copy, every path into
  the installed app's folder is changed to lead into `data\test`, and
  automatic capture and recording are off. `bun run test:scripts` tests the
  copy on made-up folders.
- `start-test-app.ps1` starts the same program as `kantei.exe --test-data
  <folder>` ([`test_mode.rs`](../apps/desktop/src-tauri/src/test_mode.rs)).
  In this mode it refuses the installed app's folder, also through a
  junction, a hard link to its database or a network name. It has its own
  lock and its own interface storage per folder. It never captures or
  records, has no overlay and no notification-area icon, and does not read
  keys or the screen. It deletes no videos and leaves the sign-in task alone.
  An argument the app does not know is an error, so a misspelt flag does not
  open the real data. While the game runs, the window opens behind all
  others and does not take the keyboard.
- **Made-up data** covers what the real data may not have, and is all that
  automatic tests and committed files use. The sets are `SEEDS` in
  [`mockFights.ts`](../apps/desktop/src/lib/mockFights.ts). They are written
  in the database shape of
  [`schema-6.sql`](../scripts/test-data/schema-6.sql) and stay in it, so
  opening one also tests the upgrade.

**Several worktrees work at the same time.** One card is one worktree, and
two or three of them build, preview and test at once without touching each
other. `bun scripts/setup-worktree.ts` prepares a new one: `bun install`,
the link to the copy of the real data, `bun run web:build`, then the Rust
build. It is safe to run again.

- **Each worktree builds in its own `target`.** A shared build folder
  (`CARGO_TARGET_DIR`) gave one worktree the other one's program. `sccache`
  was tried and not kept. With a warm cache it saved a few seconds of a
  one-minute build: binaries, proc macros and incremental crates are never
  cached.
- **Ports.** The page takes the first free port from 1420
  ([`ports.ts`](../scripts/ports.ts)), and Vite prints the address.
  `bun run dev` ([`dev.ts`](../scripts/dev.ts)) tells Tauri the same port,
  and `bun run dev -- --test-data <folder>` opens the app in its test mode.
  A preview tool that sets `PORT` is obeyed. The test app's `-Port` takes
  the next free one when the one asked for is taken, and says which.
- **One copy of the real data for all worktrees.** `data\test` in a worktree
  is a junction to the main checkout's `data\test`, made by the setup script
  and by `refresh-test-data.ps1` when it is missing. A worktree with a
  `data\test` folder of its own keeps it. The test app holds a lock per
  folder, so one worktree at a time opens the copy. The seeds are each
  worktree's own, in `data\seeds\<name>`, outside the link. A test app of a
  branch that changes the database upgrades the copy: refresh it before an
  older branch opens it. Deleting the worktree deletes the link, not the
  copy. `bun run test:scripts` tests the link and the free port in a made-up
  repository.

**Guards for Claude Code.** `.claude/settings.json` starts small scripts
around Claude's tool calls, in the main checkout and in every worktree. They
refuse the common mistakes of an agent:

- a commit of a data file, a commit or push on `main`, a force push, and
  `--no-verify`.
- a merge outside the gate. The gate: CI green on the head, and a review
  summary for that head that says ready.
- a way into the installed app's data, and a search or a change of the game
  data's folder.

GitHub protects `main` too, with the ruleset
`.github/rulesets/main.json`, but does not read the review: the guard does.
The rules are in [`rules.mjs`](../.claude/hooks/rules.mjs) and
[`flow.mjs`](../.claude/hooks/flow.mjs), their tests next to them. What they
cannot catch: they read the command's text, so a script file or a path put
together by a program gets past them. When a guard is not sure, it lets the
command through. A hook that fails by itself shows a notice and stops
nothing. They only watch Claude, not a terminal of the user. Without
`node_modules` there is no lint and no formatting at a commit.

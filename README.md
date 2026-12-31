# Kantei

A desktop companion for _Neverness to Everness_, on Windows. It records what
the game sends over the network and reads the messages. From them it keeps
the record the game itself does not keep. That is every fight hit by hit,
with its damage and a video, and the history of pulls with its counters. It
watches from outside the game, and it never talks to the game.

## Ground rules

The app is **passive by design**:

- It never injects into the game, reads its memory or opens a handle to it.
- It never sends, changes or blocks a packet. It only listens, so it cannot
  ask the server for anything: a missing history page is one the player
  opens in the game.
- The overlay is a separate window kept right above the game's window.
  Nothing is drawn inside the game, so the game must run in borderless or
  windowed mode. The overlay never takes a click or the keyboard.
- The overlay hides while the game hides its own interface. To tell, the app
  reads a small rectangle of the screen where the game's chat bubble is, the
  way a screenshot does.
- The optional fight recording grabs the desktop from outside, the way
  streaming software does.
- To show inputs next to the traffic, the app asks Windows which of a few
  keys are down (`GetAsyncKeyState`, no keyboard or mouse hook). It asks only
  while the game's window is in front. Alt, the left button and the cursor's
  place are also read while the overlay shows, to move its widgets. It never
  sends a key or a click.

The game ships with a kernel anti-cheat (ACE). Passive capture from outside
the process is the least intrusive method available. Whether the publisher
tolerates third-party tools of this kind is **not confirmed**. Use it on your
own account at your own risk, and read the terms of service before you share
anything built on it.

Captures, databases, videos and logs hold your account's traffic and
identifiers. They stay on this machine, and `*.pcap` and `*.sqlite` are
git-ignored. Look through a capture or a video before you share it.

## Layout

```
crates/
  nte-capture    raw-socket capture, IPv4/UDP/TCP parsing, pcap read/write,
                 process-to-port attribution
  nte-protocol   Unreal bit-stream reader, string scanner, the decoders
                 (fights, hits, skills, instance, pull history, board state)
  nte-store      SQLite store with append-only migrations
  nte-engine     ties the above together: capture thread, packet ring,
                 fights, pull history, recording. The app and the CLI sit on it
  nte-gamedata   builds the name tables and character kits from the game data
  nte-cli        `nte`, the command-line tool
apps/desktop
  src-tauri      Tauri 2 shell: thin commands over nte-engine
  src            React 19 + TypeScript + Tailwind 4 interface
docs             decisions, the protocol, the game data, the agents
scripts          install, update and test-data helpers
.claude          Claude Code: skills, agents, and hooks that stop common mistakes
```

Everything that matters is in the Rust crates, and is testable without a
window. The desktop shell only forwards calls.

## Requirements

- Windows 10/11
- Rust (stable, pinned by `rust-toolchain.toml`) with the MSVC build tools
- Bun 1.4+
- WebView2 runtime (preinstalled on Windows 11)
- Optional: `ffmpeg` on `PATH`, for the "Record fights" debug setting

Keep the checkout at a short path such as `C:\dev\kantei`. Deep paths push
build outputs past Windows' 260-character limit, and both the linker and the
TypeScript tooling fail.

## Commands

```powershell
bun install            # once
bun scripts/setup-worktree.ts   # a new worktree: install, the test-data link, the first builds

bun run dev            # desktop app with hot reload, on the installed data
bun run build          # release build and installer
bun run web:dev        # interface only, in a browser, on made-up data
bun run check          # everything CI runs

.\scripts\refresh-test-data.ps1   # copy the installed app's data to data\test
.\scripts\start-test-app.ps1      # this checkout's app on that copy, next to the installed one
.\scripts\start-test-app.ps1 -Seed long   # the same on made-up data
```

`cargo run -p nte-cli -- --help` lists the `nte` commands. The app and `nte`
store their data under `%APPDATA%\dev.kantei.desktop`. `KANTEI_DATA_DIR`
names another folder for both. `nte --data-dir` does the same for `nte`.

## Where to look

| Question                                             | File                                                 |
| ---------------------------------------------------- | ---------------------------------------------------- |
| What was decided, why, and what it costs             | [docs/decisions.md](docs/decisions.md)               |
| What the traffic means, and how it was proved        | [docs/protocol.md](docs/protocol.md)                 |
| Where the game data is, and how a value gets in      | [docs/game-data.md](docs/game-data.md)               |
| How the agents work, and what was measured           | [docs/agentic-workflow.md](docs/agentic-workflow.md) |
| How a page looks: colours, type, spacing             | [apps/desktop/DESIGN.md](apps/desktop/DESIGN.md)     |
| Who the app is for, and what it must answer          | [apps/desktop/PRODUCT.md](apps/desktop/PRODUCT.md)   |
| The rules for an agent, and the ticket flow          | [CLAUDE.md](CLAUDE.md)                               |
| What counts as a finding in a review                 | [REVIEW.md](REVIEW.md)                               |
| The steps of one task: install, test data, game data | [.claude/skills/](.claude/skills/)                   |

## Game data

Names, ability texts and icons come from the game's own files, extracted by
the community project Waifus-Grace/NTE_Assets. It was once the subtree
`repos/NTE_Assets`. Now one clone sits in the folder `KANTEI_ASSETS` names,
else `~/Projects/nte-assets`. It has no licence and is the publisher's
content: never publish it. See [docs/game-data.md](docs/game-data.md).

## Credits

Protocol starting points (message sizes and markers for pull history) come
from reading the community project
[Golumpa/nte-exporter](https://github.com/Golumpa/nte-exporter). No code was
copied from it.

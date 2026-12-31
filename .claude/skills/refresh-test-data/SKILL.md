---
name: refresh-test-data
description: Copy the installed Kantei's real fights, pulls and sessions to data/test, for local checks. Use before checking a page or a database change against real data, when the copy is missing or old, or when the user says "use my real data" or "refresh the test data".
---

# Refresh the test data

```powershell
.\scripts\refresh-test-data.ps1                        # the database
.\scripts\refresh-test-data.ps1 -Captures 1 -Videos 1  # and the newest capture with fights, and a video
```

It works while Kantei runs and records, and only reads the installed app's
folder. It prints how many fights the copy has and when the newest one was:
say that date when you report something about real data.

- **Never open the installed database yourself**, not with `nte`, not with
  SQLite: opening it upgrades it, and the installed Kantei then refuses it.
  This script is the only way in.
- **The copy holds account identifiers.** Everything stays in `data/test`,
  which git ignores. Never commit, upload or share anything from it, and never
  put a UID in an answer or a picture.
- To read the copy: `cargo run -q -p nte-cli -- log --data-dir data/test`. To
  see it: the `test-window` skill.
- In the copy, paths to captures and videos lead into `data/test`, and
  automatic capture and recording are off. "Read again" works only for fights
  whose capture was copied (`-Captures`). Files copied before stay until you
  ask for new ones.
- "The test Kantei has the old copy open": close it with
  `.\scripts\start-test-app.ps1 -Stop`.
- In a session of the Claude desktop app, `%APPDATA%` can be a private, old
  copy. If the newest fight is older than the user's last one, run the script
  in the user's Terminal panel instead.
- All worktrees share one copy: `data/test` in a worktree is a link to the
  main checkout's `data/test`, made when it is missing. A refresh from any
  worktree refreshes it for all. One test app at a time can have it open.

Automatic tests and committed files never use this copy: they use made-up data
(`SEEDS` in `apps/desktop/src/lib/mockFights.ts`).

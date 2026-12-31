---
name: test-window
description: Open the real app in a real desktop window on a copy of the real data, or on made-up data, next to the installed Kantei. Use when the user says "show me in a real window", to check a page with real fights, to check a database change, or when a change is about the window itself (frame, corners, drag zone, window buttons, resize).
---

# Test window

```powershell
.\scripts\start-test-app.ps1               # builds, then opens the copy of the real data
.\scripts\start-test-app.ps1 -Seed long    # made-up data instead
.\scripts\start-test-app.ps1 -NoBuild      # as last built
.\scripts\start-test-app.ps1 -Stop         # close it
```

This is the real program in its test mode (`--test-data <folder>`, see
`apps/desktop/src-tauri/src/test_mode.rs`). It never captures, has no overlay,
deletes no videos, leaves the sign-in task alone and refuses the installed
app's folder. What you change in it changes only `data/test`.

1. **The copy.** Made on the first start. Refresh it with the
   `refresh-test-data` skill when it is old.
2. **The seeds:** `empty` (no database), `old` (what the first build left),
   `gaps` (missing values), `quiet` (no damage), `short`, `long`, `crowd` (over
   fifty enemies), `mixed`. After a change of the database or of what is
   stored, open `empty`, `old`, `gaps` and the copy. In the browser,
   `bun run web:dev` shows a seed at `/?seed=<name>`.
3. **The first build** takes a few minutes: say so before starting.
4. **Several worktrees.** The copy is one for all worktrees (a link to the
   main checkout's `data/test`), and one test app at a time can open it.
   The seeds are each worktree's own (`data/seeds/<name>`). When another
   test app has the port, `-Port` takes the next free one: read it from
   the script's last line for `look.ts`.

## Do not disturb the game

While the game runs, the window opens behind all others and takes no keyboard.
Do not pass `-Front`, and do not use the mouse, unless the user asks to see it.

Work with it from outside instead:

```powershell
.\scripts\start-test-app.ps1 -NoBuild -Port 9333
bun scripts/test-data/look.ts --port 9333 --page Fights --size 1180x700 --shot data/test/shots/fights.png
bun scripts/test-data/look.ts --port 9333 --eval "document.title"
.\scripts\test-data\shoot-window.ps1       # the window with its frame and corners
```

Pictures of the copy show real data: keep them in `data/test`, and do not
commit or publish them.

## The window itself

- Check with the tools: the corners and the frame (`shoot-window.ps1`), and
  the window buttons (press them with `look.ts --eval`).
- Leave dragging, resizing and a double click on the header to the user, and
  say so.

If it does not open, the script prints the end of `app.log`, which is in the
folder of the data it opened.

---
name: install
description: Build Kantei and install it over the running app with no administrator prompt. Use when the user says "install", "merge and install", or asks to see a change in the real app.
---

# Install Kantei

Only when the user asks for an install. It closes the running app, so a
capture in progress is cut. Do the steps in order and stop at the first one
that fails.

1. **Is a fight in progress?** Read the last lines of
   `%APPDATA%\dev.kantei.desktop\app.log`. If a fight or a recording started
   and did not end, tell the user and wait. Read only this log in that
   folder: do not open the database or the captures.
2. **Check.** `bun run check` at the repository root must exit 0.
3. **Build.** `bun run --cwd apps/desktop tauri build --no-bundle`. The
   result is `target\release\kantei.exe`.
4. **Install.** Run
   `powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\update.ps1`
   from the repository root. In the Claude desktop app, the session's own
   shell redirects writes under AppData, so run it in the user's Terminal
   panel there. If the script says the task "Kantei update" does not exist,
   the user must run `scripts\setup-update-task.ps1` once (one administrator
   prompt, theirs to approve).
5. **Prove it.** The sha256 of
   `%LOCALAPPDATA%\Programs\Kantei\kantei.exe` must equal the sha256 of
   `target\release\kantei.exe`, and `update.log` next to the installed app
   must end with "done". The app log must show a new start.
6. **Tell the user** the build is installed, and that the game must be
   restarted (or logged out and in) for the capture to see ability names:
   a capture that starts in the middle of a game session misses them.

Never ask the user to quit or reinstall the app themselves. Say plainly if
you did not see the installed window yourself.

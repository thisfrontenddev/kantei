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
   from the repository root, with the session's own shell. It copies the
   build to `staging\` next to the installed app and starts the task
   "Kantei update", which closes the running app, puts the staged build in
   its place and starts it in the notification area. Step 5 proves
   it worked: some apps redirect a session's writes under AppData, and then
   the two files differ. Only in that case, ask the user to run the command
   in their own terminal. If the script says the task "Kantei update" does not exist,
   the user must run `scripts\setup-update-task.ps1` once (one administrator
   prompt, theirs to approve).
5. **Prove it.** The sha256 of
   `%LOCALAPPDATA%\Programs\Kantei\kantei.exe` must equal the sha256 of
   `target\release\kantei.exe`, and `update.log` next to the installed app
   must end with "done". The app log must show a new start.
6. **Tell the user** the build is installed. The game does not need a
   restart or a new login: the app picks the running game up again.

Never ask the user to quit or reinstall the app themselves. Say plainly if
you did not see the installed window yourself.

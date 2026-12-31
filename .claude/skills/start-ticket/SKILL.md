---
name: start-ticket
description: Start the work of a card of the Kanzo project kantei: take the card, move it to doing, and put the worktree on the card's branch from the latest origin/main. Use at the start of a thread, when the user names a card ("take kantei#21", "do the next card"), or before any code change for a card.
---

# Start a ticket

One card is one thread, one worktree and one PR. This skill takes about two
minutes. Stop at the first step that fails and tell the user.

1. **Pick the card.** The user names one, or you take the first of
   `list_tasks` (`project: "kantei"`, `status: "todo"`) that is not human,
   waits on nothing, and has the highest priority. Read it with `get_task`:
   Goal, Done when, Limits, How to check, and all comments. A card without
   `Done when` is not started: set it `escalated` with a comment that says
   what is missing.
2. **Take it.** A card already in doing belongs to another thread: stop and
   ask the user which thread keeps it. Else `update_task` with
   `status: "doing"` and a comment that names this thread and the worktree.
3. **Branch.** From the worktree, `git fetch origin` and compare:
   - The branch must be `kantei-<number>-<short-name>` (2 or 3 words,
     hyphens). On another name with no commits of its own:
     `git branch -m kantei-<number>-<short-name>`. With commits of its own,
     ask the user.
   - The branch must contain `origin/main`. If not:
     `git rebase origin/main`.
   - The main checkout is never used for this: it stays on `main`.
4. **Prepare the worktree.** T3 Code runs `bun scripts/setup-worktree.ts`
   when it makes the worktree: `bun install`, the link to the copy of the
   real data, the built pages, the first Rust build (about one minute). If
   `node_modules` or `target` is missing, start that script in the
   background now; it is safe to run again.
5. **Plan.** Before the first edit, write in the thread, in 10 lines at
   most: the files you expect to change, the tests you expect to add, and
   what you do not change (the Limits). For a visible change, read
   `apps/desktop/DESIGN.md` first. For a protocol change, read
   `.claude/agents/capture-reader.md`.
6. **Work.** Do only the work of the card. A finding that is not the card
   gets a new card (skill `write-card`). Commit on the card's branch in
   small steps; each message names the card: `(kantei#<number>)`.

When the code is done, use the skill `finish-ticket`. A thread that cannot
continue sets the card `escalated` with what it needs, and stops.

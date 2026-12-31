# Kantei

[README.md](README.md) describes the project, its layout and its commands.

## Ticket flow

One card is one thread, one worktree and one PR. Four skills carry it; the
SessionStart note says where a card's work stands and which step is next.

1. Work starts from a card in todo of the Kanzo project `kantei`. Always pass
   `project: "kantei"`. Skill `start-ticket` takes the card, moves it to
   doing, and puts the worktree (made from `origin/main`) on a branch
   `kantei-<number>-<short-name>`.
2. Do only the work of that card. A new card for each other finding: skill
   `write-card`. The card is a proposal (`human`) until the user accepts it.
3. Skill `finish-ticket` does the rest: `bun run check`, the PR that names
   the card, the wait for CI without polling, the review by a second agent
   (skill `review`, standard `REVIEW.md`), the corrections, and the rebase
   on `origin/main` if it moved.
4. `finish-ticket` merges the PR when CI passed and the review has no open
   blocker or should, then moves the card to done with the report (the
   merge commit, the CI link, the review link, what was not checked). The
   user is asked only for what an agent cannot do: the install, an account
   setting, a purchase, a decision the user kept.

- A card in review waits for the user: a finding stayed open, or a decision
  is the user's. A thread that cannot continue sets the card to escalated
  and says what it needs.
- The main checkout stays on `main` and clean. Use it only for installs and
  for the thread "Dispatcher" (skill `dispatch`), which reads the board there
  and pulls `main` forward.
- Each worktree builds in its own `target` folder. Do not share one Rust
  build folder between worktrees: the result is wrong programs. The first
  build takes about one minute.
- Pictures in a PR show made-up data only.

## Rules

- Commit and push only for a card, or when the user asks. Install only when
  the user asks (skill `install`).
- `bun run check` must pass before you report the work as complete. Tell the
  user what you did not check.
- Kantei only watches from outside (README, "Ground rules"). Never add code
  that sends data to the game, changes the game, reads its memory or presses
  keys.
- Captures, databases, videos and logs can contain account identifiers. Never
  commit them, share them or send them to an outside service.
- In `%APPDATA%\dev.kantei.desktop`, read only `app.log`. A newer build
  upgrades the database there, and the installed app then refuses it.
- `nte` and `bun run dev` open the installed data by default. Use the copy:
  `nte --data-dir data/test log` (skill `refresh-test-data`).
- Before a change to a page, read `apps/desktop/DESIGN.md`. After the change,
  use the skill `check-ui`.
- In Bash, first run `export PATH="$HOME/.cargo/bin:$PATH"`. PowerShell is
  Windows PowerShell 5.1, which has no `&&`.
- Before you read the hits or the skill calls of a capture, read
  `.claude/agents/capture-reader.md`, or give the question to that agent.
- The hooks in `.claude/hooks/` refuse these mistakes: a commit, merge or
  push on `main`, a force push, `--no-verify`, a merge of a PR before CI
  passed and the review said ready, and a merge in another form than
  `gh pr merge <n> --squash --delete-branch`. They do not refuse every
  mistake. If a hook refuses a correct command, tell the user. Do not bypass
  the hook. Never use the MCP merge tool: it goes around the check.

## Game data outside the repository

The game data is 4 GB from another project. It is not code. All worktrees
share one clone: the folder that `KANTEI_ASSETS` names, else
`~/Projects/nte-assets`.

- Never search, list or edit the folder. Use the skill `game-data`, which
  starts with `nte tables`.
- If the folder is missing, run `scripts/update-assets.ps1`. It clones the
  folder.
- Builds, CI and tests must not need the folder. Only
  `scripts/update-assets.ps1` changes it.
- If the app needs a value from the game data, extend the generator (crate
  `nte-gamedata`). Never copy a value by hand.

## Language

Replies, cards, PR texts and documents use ASD-STE100 Simplified Technical
English. For a document, use the skill `asd-ste100`.

- Write short sentences: 20 words at most for an instruction, 25 for a
  description.
- Give one instruction in each sentence.
- Use the active voice and the simple tenses.
- Use the same word for the same thing each time.
- Do not use idioms or two-word verbs. Write "start", not "spin up".
- Keep a word of doubt ("can", "possibly") when the doubt is real.

## Visuals

- Show a comparison as a table.
- Show a flow or a structure as a diagram.
- Show numbers as a chart.
- Put one idea in each block.

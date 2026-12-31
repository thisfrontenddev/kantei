# How a change to Kantei is reviewed

The reviewer agents and the skill `review` read this file first. A review
tool that reads a `REVIEW.md` reads it too. It says what counts as a
finding here, what does not, and what each finding must carry.

## What a reviewer reports

| Severity     | Meaning                                                                                                                                                                          | Posted                                    |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| blocker      | The change gives a wrong result, loses or leaks data, makes an older build refuse the database, sends anything to the game or reads its memory, or breaks a rule of `CLAUDE.md`. | always                                    |
| should       | A bug a user can meet, an error that is swallowed, a test that proves nothing, a claim in the PR that the diff does not support.                                                 | always                                    |
| nit          | Style, naming, a comment, a small clean-up.                                                                                                                                      | only when asked, 5 at most                |
| pre-existing | A bug that was there before the change.                                                                                                                                          | as its own list, never against the change |

A finding is a claim about behavior. It carries:

1. `file:line` of the claim, and `file:line` of the code that proves it (a
   caller, a type, a test, a table). A guess from a name is not proof.
2. The failure: concrete input or state, and the wrong output or crash.
3. A fix prompt that another agent can run without a search: what to
   change, where, and how to check it.
4. `confirmed` or `plausible`. Only a verifier that read the code again
   gives `confirmed`. A `plausible` blocker is still posted; a `plausible`
   should is posted when the reviewer says what would confirm it.

A review ends with: the verdict in one line (ready, not ready, needs the
user on X), what was checked, what was not checked (build, tests, the
pages in a browser, real data), and how many nits were found and not
posted. A review with no finding says so in one line. Small changes have,
on average, less than one finding: a review that always finds something
is wrong.

## What a reviewer does not report

- What CI already refuses: format, lint, clippy, type errors,
  `bun run check`.
- Style and taste, unless `DESIGN.md` or `CLAUDE.md` names the rule.
- An input that the program cannot receive.
- A nit as a blocker. "Add a test" without a named behavior is a nit.
- A finding that an open thread of the PR already holds.

## The order of reading

1. The card (Goal, Done when, Limits). State the ask in one sentence.
2. The diff, with `git diff --stat` first: every file maps to the card.
3. The code around the diff: callers, the type in Rust and in `wire.ts`,
   the migration list, the tests.
4. The PR text last, and compare it with the diff. A claim without a
   command and its output is a claim, not a check.

## Checks for a change written by an agent

1. Scope: no file outside the card. No lockfile drift without a new
   dependency. No change to CI or to a hook that makes a check easier.
2. Each `Done when` of the card is met, or the PR says which one is not.
3. Tests: with the implementation reverted, at least one new test fails. No
   test asserts only "did not throw". No test mirrors the mock.
4. No test deleted, skipped (`#[ignore]`, `.skip`, `.only`) or weakened
   without a reason in the PR.
5. No new `#[allow(...)]`, `// biome-ignore`, `@ts-ignore`, `as any`,
   `unwrap_or_default` on an error path, empty `catch {}`, `match _ => {}`
   that hides an error.
6. No hard-coded value from the game data: a value comes from the
   generator (`nte-gamedata`).
7. No leftover `TODO`, `FIXME`, stub, commented-out code, or a comment that
   narrates the session ("the user asked").
8. No account identifier, capture, database, video or log in the diff or
   in the PR text. Pictures show made-up data only.
9. No new dependency without a reason; no new outbound network call.
10. A shared helper that changed: every caller still works.
11. A database change: a new `MIGRATIONS` entry, rows in `ROWS`, a
    fingerprint in `SHIPPED`; no edit of a shipped entry.
12. A page change: `DESIGN.md` rules (gutter, color with a second sign,
    states), and the pictures named in the PR exist.

## The project's hard rules

Quote the rule in the finding. These are blockers:

- Kantei only watches from outside. No code sends data to the game,
  changes the game, reads its memory or presses keys (README, "Ground
  rules").
- The game data's folder is never searched, listed or edited by hand; a
  value the app needs comes from the generator.
- A PR merges only through `finish-ticket`, after CI passed and the review
  left no blocker or should open, as `gh pr merge <n> --squash --delete-branch`.
  Only the user installs.
- `bun run check` passes before the work is called complete.

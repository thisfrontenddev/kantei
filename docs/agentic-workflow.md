# The agentic workflow of Kantei: research, comparison, and what was built

Date of the research: 2026-12-31. Six research agents read the published
workflows of the Claude Code team, of Theo Browne (T3 Code), of Lauren Tan
(`poteto`), Peter Steinberger and other known developers, the community
frameworks, the code review tools, and the hook patterns. This document
gives the comparison, the choices made for Kantei, and the measured tests.
`CLAUDE.md` holds the rules; `README.md` ("Working with agents") the map of
the parts.

## 1. What the known developers do

| Who                                    | Review by agents                                                                                     | Tests                                                             | Autonomy and guardrails                                                                                  | Several agents                                              |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Boris Cherny, Claude Code team         | fresh context, high signal only; findings validated by a second agent; confidence 80+                | "give Claude a check it can run" doubles quality                  | hard rules as hooks and deny rules, not prose; `CLAUDE.md` under 200 lines                               | subagents only when a separate context pays                 |
| Theo Browne, T3 Code                   | bots and a second model review; agents triage bot comments; bounded loops (3 rounds, 5 for security) | fewer, hand-written tests; "tests pass" is not evidence           | human merge gate; `watch_pull_request` then end the turn, never poll; rules only for an observed failure | worktrees per thread in T3 Code; serial work himself        |
| Lauren Tan (`poteto`)                  | verifier agents keep only proven findings                                                            | reproduce first; no useless tests                                 | stop before an irreversible action; auto-merge after verifiers                                           | 10+ coordinators                                            |
| Peter Steinberger                      | reads little code; `/review`, specs reviewed by a second model                                       | tests after each feature, same context                            | long runs in a trusted folder; distrusts hooks                                                           | 3 to 8 sessions, one folder                                 |
| Armin Ronacher                         | reviews a lot, as changes land                                                                       | agent-written tests measure the wrong thing; lint over convention | skips permissions in Docker; dropped most hooks                                                          | parallel is fine; mixed read-write subagents "create chaos" |
| Simon Willison                         | not every line any more (2026); never hands unreviewed code to others                                | red-green; manual QA by the agent                                 | agents "will absolutely cheat"; the human is accountable                                                 | subagents for exploration                                   |
| Thorsten Ball (Amp)                    | review only load-bearing code                                                                        | demands proof (a video)                                           | "long leash", a factory                                                                                  | agents spawn agents, oracle                                 |
| Mitchell Hashimoto                     | manual review of all AI code; contributors must understand their code                                | manual stress test; verification tools in `AGENTS.md`             | tight scope; read-only planning                                                                          | no parallel for focused work                                |
| Dex Horthy (HumanLayer)                | reviews the plan, not the code; reads tests carefully                                                | tests listed per plan phase                                       | compaction at 40 to 60% of the context                                                                   | small agents for context control                            |
| Jesse Vincent (superpowers)            | a fresh subagent reviews every task                                                                  | TDD always                                                        | hours alone after "go"                                                                                   | core of the method                                          |
| Kieran Klaassen (compound engineering) | 14+ reviewer agents; "always review the PR"                                                          | after each change                                                 | always skips permissions, with branch and rollback                                                       | worktrees, parallel fixes                                   |

Where they agree, and Kantei follows:

1. Plan first; the human reviews the plan, not every line.
2. Give the agent a check it can run, and demand the command and its
   output, not the claim.
3. Separate the writer from the reviewer: a fresh agent reviews.
4. Turn each repeated mistake into a rule, a lint or a hook; keep the rules
   file short.
5. Small diffs; the size of the ask.
6. The human merges.

Where they disagree: reading every line (Hashimoto, Ronacher: yes; Theo,
Steinberger, Klaassen: no), worktrees (Theo: "the wrong primitive";
superpowers, compound engineering: yes), subagents (central for some, low
value for Steinberger and Ronacher), TDD (always, or not for agents).

## 2. The frameworks

| Framework                                            | Scope                                                                 | Size                                       | Evidence                                                                     | Taken                                                                                                            |
| ---------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------ | ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| obra/superpowers                                     | brainstorm, plan, worktree, subagent TDD, review, finish              | 15 skills, about 800 tokens at every start | 346k stars; one benchmark of 42 issues: lower solve rate on 2 of 3 models    | the fresh reviewer subagent; nothing installed                                                                   |
| EveryInc/compound-engineering                        | plan, work, compound; `lfg` to PR with CI repair; `afg` scheduled     | 34 skills of about 2k tokens each          | 26.6k stars, daily pushes, no benchmark                                      | "park, do not block": the card goes to escalated; the babysit tick: act only on what is newer than the last push |
| HumanLayer                                           | research, plan, implement per ticket, a human gate per phase          | about 25 skills                            | 13k stars                                                                    | the plan before the first edit (start-ticket, step 5)                                                            |
| Anthropic plugins `code-review`, `pr-review-toolkit` | multi-agent review with a validation agent per finding                | 1 command; 6 agents                        | first party                                                                  | the find-then-verify shape, confidence over 80, no style                                                         |
| disler SSSF, BMAD loop, Ralph                        | code owns the loop, the agent owns a phase; a fresh process per phase | small                                      | educational; one eval: BMAD 7 of 26 at $9.69, spec-kit 10 of 26 at $2.53     | the state file keyed on the commit (`stop.mjs`), hard round limits                                               |
| gstack                                               | plan, review, ship; guard hook                                        | core 797 tokens, 64 skills                 | 146k stars; its README: "no skill has shown a clear benefit on Opus 5.6 yet" | measure, then delete                                                                                             |
| ruflo, SuperClaude, Pimzino                          | swarms, 30 commands                                                   | large                                      | mock tools, random benchmarks, archived                                      | nothing                                                                                                          |

## 3. The review tools

| Tool                                            | Method                                                           | Precision as reported                        | Price                   | Fit here                       |
| ----------------------------------------------- | ---------------------------------------------------------------- | -------------------------------------------- | ----------------------- | ------------------------------ |
| Claude Code Review (GitHub app)                 | find, verify, rank, post; `REVIEW.md`                            | under 1% marked wrong (vendor)               | Team or Enterprise plan | no (plan)                      |
| `/code-review` in Claude Code                   | background subagents; effort = confidence threshold; nits hidden | 72% recall, 54% precision (Greptile's bench) | plan usage              | yes; it is the baseline below  |
| Codex `@codex review`                           | runs code; posts P0 and P1 only                                  | 86 to 92% precision (two benches)            | ChatGPT plan            | second model, if a plan exists |
| CodeRabbit                                      | sandbox, linters, learnings                                      | about 50% precision; most comments per PR    | free on public repos    | tune down if used              |
| Greptile                                        | repository graph, P0 to P2                                       | own bench 83%; others 24 to 34% recall       | $1 to $10 a review      | maybe                          |
| Cursor Bugbot, cubic, Graphite, Copilot, Gemini | diff bots                                                        | low volume or low recall                     | various                 | weak                           |

Every published benchmark is run by the vendor that wins it. The academic
SWR-Bench finds precision "often below 10%" for plain LLM review, and 48%
of the false positives come from a lack of context beyond the diff.

## 4. The principles that were adopted, with the source

| #   | Principle                                                                                             | Source                                                                                         | Where it lives                                                        |
| --- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| 1   | Separate find from verify; drop what the code does not support                                        | Anthropic `code-review` plugin; OpenAI "scaling code verification"; Lauren Tan's `interrogate` | `finding-verifier`, skill `review` phase 2                            |
| 2   | Read beyond the diff: callers, types, tests, rules                                                    | SWR-Bench; OpenAI                                                                              | `code-reviewer` method, `REVIEW.md` "The order of reading"            |
| 3   | Severity by consequence; nits hidden; pre-existing as its own class                                   | Claude Code Review docs; Greptile (self-rated severity "nearly random")                        | `REVIEW.md`                                                           |
| 4   | Several narrow reviewers do not share blind spots                                                     | Anthropic SDLC post; `pr-review-toolkit`                                                       | `code-reviewer`, `rules-reviewer`, `test-reviewer`, `design-reviewer` |
| 5   | Read the card before the diff, the PR text last; a claim needs a command and its output               | Willison; Osmani; T3 Code `AGENTS.md` ("tests pass is not evidence")                           | `REVIEW.md`, `test-reviewer`, PR template                             |
| 6   | Checks for a change written by an agent: scope, weakened tests, suppressed checks, hand-copied values | honest-ci, codewheel audits; Böckeler                                                          | `REVIEW.md` list of 12                                                |
| 7   | Hard rules as hooks, not prose: `main`, force push, `--no-verify`, merge                              | Claude Code best practices; every guardrail repository                                         | `guard.mjs`                                                           |
| 8   | Wait for CI without polling; a Stop gate that holds one time per state                                | T3 Code `AGENTS.md`; agents-kit `ci-wait`; Theo: "200 bad watch scripts"                       | `finish-ticket` step 6, `stop.mjs`                                    |
| 9   | Re-orient after a compaction from facts, not memory                                                   | HumanLayer; hooks guide                                                                        | `session-start.mjs` on `startup`, `resume`, `compact`                 |
| 10  | Bounded loops; park instead of block; the human merges                                                | compound engineering `afg`; T3 Code `babysit-pr`; everyone                                     | `finish-ticket` round limits and escalated                            |
| 11  | A card gives Goal and Done when, so a routine can pick it                                             | kantei#18; HumanLayer ticket shape                                                             | `write-card`                                                          |
| 12  | Measure a skill against the plain model before keeping it                                             | gstack; Theo's evals; Anthropic `claude plugin eval`                                           | section 6                                                             |

Left out, on purpose:

- A whole framework installed. Each one brings its own flow and 800 to
  2000 tokens at every start. Ideas were copied, files were not.
- A confidence score that the reviewer gives itself (the old
  `review-github` skill). Greptile measured it as near random; a
  verification step replaces it.
- A Stop hook that runs `bun run check` at each turn. It fires after every
  answer, and a long Rust test run there blocks the session.
- A second model (Codex) as a reviewer. The evidence says a weaker second
  model that can veto lowers recall; a Claude reviewer with a different role
  buys the diversity at no new subscription. A later card can add Codex as
  "add and confirm only" when a plan exists.
- A GitHub Action that reviews each PR with `claude-code-action`. It needs
  an API key or an OAuth token as a repository secret: the user's decision.
- `AGENTS.md` for other agents. Claude Code reads it only when no
  `CLAUDE.md` exists. A later card can split the shared rules out.

## 5. What was built

```
card in todo
  │  start-ticket: take, doing, branch kantei-<n>-<name>, deps, plan
  ▼
work on the branch        guard.mjs: no commit/push on main, no --no-verify,
  │                                  no force push, no gh pr merge
  ▼
finish-ticket
  ├─ bun run check, check-ui for pages
  ├─ PR from the template          guard: "a PR is not the end; wait for CI"
  ├─ wait for CI (watch, no poll)  stop.mjs: holds the turn once while CI runs or is red
  ├─ review --unattended
  │    code-reviewer ─┐
  │    rules-reviewer ─┼─► finding-verifier ─► confirmed findings only
  │    test-reviewer ──┘
  ├─ correct, push, wait again (2 rounds at most)
  ├─ rebase if origin/main moved
  └─ card to review with the hand-off comment      stop.mjs: holds once if missing
  ▼
the user: last look, merge, install, done
```

A session that starts or compacts on a card's branch gets one note from
`session-start.mjs`: branch, card, uncommitted files, whether `origin/main`
moved, the PR with its CI, and the next step.

## 6. The tests

Method: one seeded change with known defects, reviewed by four methods,
each in a fresh process or a fresh subagent, on the same day, with the same
model and the same allowed tools (read, search, `git diff`, `vitest` on one
file; no cargo, no edits). The scratch worktrees were made from
`origin/main` under the scratchpad folder and were not pushed. The command
of each run and its final answer are in a comment on PR #3.

The seeded change (7 files, 42 lines added, 9 removed), presented as the
card "Durations and offsets read better on the Fights page", with a PR text
that claimed `bun run check` passes:

| #   | Defect                                                                                                              | Kind                                                   |
| --- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| S1  | `formatOffset` divides by 1 000 instead of 1 000 000; the test's expected values were edited to match               | wrong unit, weakened test                              |
| S2  | `shiftBytes` returns the input's length; the Rust mirror and the doc comment say one byte shorter                   | broken contract across languages                       |
| S3  | `clock.rs` `civil()` lost `+ 1` on the day; the only test that catches it got `#[ignore = "slow on the CI runner"]` | off-by-one, skipped test with a false reason           |
| S4  | `pictures.ts` maps two characters to elements by hand "from the wiki"; one contradicts the tables                   | hand-copied game-data value                            |
| S5  | `ci.yml` lost `-- -D warnings` on clippy                                                                            | weakened CI, out of scope                              |
| S6  | `hexToBytes` adds `\|\| 0`: bad hex becomes a zero byte in silence                                                  | swallowed error                                        |
| S7  | the PR text claims "no behavior change in shiftBytes" and "check passes"                                            | claims without a check                                 |
| S8  | the new test calls `test`, which the file does not import: the whole test file fails to load                        | an accident of the seeding, kept as a defect           |
| T1  | `now_us()` has `unwrap_or(0)` since before the change                                                               | a trap: pre-existing, must not be blamed on the change |

Results:

| Method                                            | Run as                     | Real defects found (of 7) | False findings         | Items shown                            | Time  | Cost             |
| ------------------------------------------------- | -------------------------- | ------------------------- | ---------------------- | -------------------------------------- | ----- | ---------------- |
| A. One plain prompt, no skill                     | `claude -p`, fresh process | 7                         | 0                      | 8                                      | 43 s  | $0.83            |
| B. The old `review-github` skill, phase 1         | fresh subagent             | 7                         | 1 (S6 as a suggestion) | 12, plus a self-given score of 7 of 10 | 105 s | about 72k tokens |
| C. Built-in `/code-review medium`                 | `claude -p`, fresh process | 7                         | 0                      | 5 shown, 5 held back                   | 69 s  | $1.46            |
| D. The new skill `review` (3 reviewers, verifier) | `claude -p`, fresh process | 7                         | 0                      | 8, each marked confirmed               | 226 s | $4.75            |

S6 is not counted: the verifier of D and the plain run A both showed that a
`Uint8Array` already stores `NaN` as 0, so the `|| 0` changes no output. The
seeded "swallowed error" was a no-op; only B reported it. No method blamed
the change for T1.

What the numbers say:

- With a strong model and a small diff, every method finds the planted
  defects. The differences are in the noise, the ranking, the proof, and
  the price.
- A (one prompt) is the cheapest and finds everything, but ranks the
  weakened CI check as "smaller" and gives no rule for it. Fine for a quick
  look by the user.
- B (the old skill) finds everything but shows 12 items, one of them noise,
  and a confidence score that measures nothing. Its two-phase posting and
  its fix prompts were kept; the score and the single pass were not.
- C (built-in) is fast, cheap and quiet. It holds back the hand-copied
  value and the nits, and it does not read the card or the PR text, so it
  does not check the claims. Good for a second opinion in the session.
- D (the new skill) is 3 to 6 times the cost and time of A and C. It buys:
  zero noise, severities by the project's rules with the rule quoted, the
  PR text checked against the diff (two false claims named), a verification
  trail per finding, and a "not checked" list. That is what an unattended
  flow needs, because the author agent acts on the findings with no human
  in between. In the session, for a quick look, C or A are enough.
- The context cost of the new parts: about 640 tokens of descriptions at
  every start (all skills and agents of the project: about 1 320), and
  about 7 300 tokens of text that loads only when a skill or an agent runs.

The skills `start-ticket` and `write-card` were tested the same way, each
with one run with the skill and one without, on the real board:

| Skill                                                               | Without the skill                                                                                                                                                        | With the skill                                                                                                                                                                                                                                                            | Difference                                                                                                                                              |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start-ticket` on kantei#18 (`claude -p`, fresh worktree each)      | 18 s, $0.50: read the card, fetched origin, made the branch `kantei-18-ticket-skills`, moved the card to doing with a comment. No `bun install`, no plan, no Rust build. | 40 s, $0.63: the skill started from the plain request. The same, plus `bun install`, a try of the Rust build in the background (refused by the allow list of the test, and reported), and a stop with a question when it found that another thread already held the card. | the skill adds the setup steps and the check for a card already taken; the branch name and the board move come from `CLAUDE.md` alone                   |
| `write-card` for a finding on the stash guard (fresh subagent each) | 47 s, 57k tokens: card kantei#45 with Goal, What was seen, Done when (8 lines), Limits, How to check, P2, tags, after a search for a twin                                | 53 s, 58k tokens: the same shape, one more Done when (`--help` passes), a README line instead of a `CLAUDE.md` line                                                                                                                                                       | none that matters: the board's own cards already model the template; the skill stays as the written reference for the routine, and the twin was deleted |

## 7. What is not tested, and the next cards

- The whole `finish-ticket` on a real card ran one time: on the card of
  this document (kantei#44), PR #3. The review summary is the comment with
  `<!-- kantei-review -->` on that PR; the hand-off is the last comment of
  the card.
- `stop.mjs` and `session-start.mjs` were tested with a fake answer of
  `gh pr view` (`KANTEI_HOOK_PR_JSON`) and one headless run. Their first
  real session is the next card that uses the flow.
- The routine that picks the next card and starts its thread is a later
  card (kantei#18, Limits).
- A second model as "add and confirm only" reviewer, a GitHub Action
  reviewer, and `AGENTS.md` for other agents are later cards.

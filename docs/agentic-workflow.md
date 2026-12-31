# The agentic workflow of Kantei: research, comparison, and what was built

Date of the research: 2026-12-31. Six research agents read the published
workflows of the Claude Code team, of Theo Browne (T3 Code), of Lauren Tan
(`poteto`), Peter Steinberger and other known developers, the community
frameworks, the code review tools, and the hook patterns. This document
gives the comparison, the choices made for Kantei, and the measured tests.
`CLAUDE.md` holds the rules. Section 5 below is the map of the parts: the
skills in `.claude/skills`, the agents in `.claude/agents`, the hooks in
`.claude/hooks`, `REVIEW.md` and the PR template in `.github`.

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
6. The human merges; a merge gate in code when the agent merges.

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

| #   | Principle                                                                                             | Source                                                                                         | Where it lives                                                            |
| --- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| 1   | Separate find from verify; drop what the code does not support                                        | Anthropic `code-review` plugin; OpenAI "scaling code verification"; Lauren Tan's `interrogate` | `finding-verifier`, skill `review` phase 2                                |
| 2   | Read beyond the diff: callers, types, tests, rules                                                    | SWR-Bench; OpenAI                                                                              | `code-reviewer` method, `REVIEW.md` "The order of reading"                |
| 3   | Severity by consequence; nits hidden; pre-existing as its own class                                   | Claude Code Review docs; Greptile (self-rated severity "nearly random")                        | `REVIEW.md`                                                               |
| 4   | Several narrow reviewers do not share blind spots                                                     | Anthropic SDLC post; `pr-review-toolkit`                                                       | `code-reviewer`, `rules-reviewer`, `test-reviewer`, `design-reviewer`     |
| 5   | Read the card before the diff, the PR text last; a claim needs a command and its output               | Willison; Osmani; T3 Code `AGENTS.md` ("tests pass is not evidence")                           | `REVIEW.md`, `test-reviewer`, PR template                                 |
| 6   | Checks for a change written by an agent: scope, weakened tests, suppressed checks, hand-copied values | honest-ci, codewheel audits; Böckeler                                                          | `REVIEW.md` list of 12                                                    |
| 7   | Hard rules as hooks, not prose: `main`, force push, `--no-verify`, merge                              | Claude Code best practices; every guardrail repository                                         | `guard.mjs`                                                               |
| 8   | Wait for CI without polling; a Stop gate that holds one time per state                                | T3 Code `AGENTS.md`; agents-kit `ci-wait`; Theo: "200 bad watch scripts"                       | `finish-ticket` step 6, `stop.mjs`                                        |
| 9   | Re-orient after a compaction from facts, not memory                                                   | HumanLayer; hooks guide                                                                        | `session-start.mjs` on `startup`, `resume`, `compact`                     |
| 10  | Bounded loops; park instead of block; a merge gate in code, not in prose                              | compound engineering `afg`; T3 Code `babysit-pr`; everyone                                     | `finish-ticket` round limits and escalated; the merge gate of `guard.mjs` |
| 11  | A card gives Goal and Done when, so a routine can pick it                                             | kantei#18; HumanLayer ticket shape                                                             | `write-card`                                                              |
| 12  | Measure a skill against the plain model before keeping it                                             | gstack; Theo's evals; Anthropic `claude plugin eval`                                           | section 6                                                                 |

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
  │                                  no force push, gh pr merge only through the gate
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
  ├─ gh pr merge <n> --squash --delete-branch    guard: CI green on the head and the review says ready, else refused
  └─ card to done with the report                  stop.mjs: holds once if missing
  ▼
the user: install when asked; reads the report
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
  `<!-- kantei-review -->` on that PR; the report is the last comment of
  the card. The merge by the agent ran first on PR #5 and PR #6
  (kantei#62, migration).
- `stop.mjs` and `session-start.mjs` were tested with a fake answer of
  `gh pr view` (`KANTEI_HOOK_PR_JSON`) and one headless run. Their first
  real session is the next card that uses the flow.
- The routine that picks the next card and starts its thread is a later
  card (kantei#18, Limits).
- A second model as "add and confirm only" reviewer, a GitHub Action
  reviewer, and `AGENTS.md` for other agents are later cards.

## 8. The factory: software that improves itself

Date of this research: 2026-12-31. Twenty-five more agents read the
published factories, where agents pick work, build, verify and sometimes
merge with no human until the morning. The notes name each source and
date. All numbers are self-reported by the operators; none is audited.

### 8.1 pstack (Lauren Tan, `poteto`), the loop

pstack is a Cursor plugin (`cursor/plugins/pstack`, v0.15.51) of about 35
skills, 24 one-rule principles, 22 playbooks and no hook. The rules are
prose; the repository's lints and CI enforce. One night runs like this:

| Step | What happens                                                                                                                                           | Where                                  |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------- |
| 1    | The operator gives a goal, a finish predicate ("done means ...") and a session override ("going to bed")                                               | `poteto-mode`                          |
| 2    | One owner agent per PR, in parallel from trunk, PR opened early and never as a draft                                                                   | `autopilot-full.md`                    |
| 3    | Each iteration: smallest change, verify on the real artifact, commit or discard, one log row; "a plateau is not a stop"                                | `autonomous-run.md`                    |
| 4    | A swarm of fresh verifiers at the code-ready SHA re-runs the gates, drives the app live and audits the diff. "Green CI alone never authorizes a merge" | `swarm`, `verify-<app>`                |
| 5    | The owner merges only what was verified on the trunk it lands on; `git patch-id` decides whether an old verdict survives a rebase                      | `shipping.md`                          |
| 6    | A root agent wakes each hour, re-reads the playbook, probes each agent by its side effects, replaces the stuck ones                                    | `/loop 1h`                             |
| 7    | Every decision is one row of `decisions.tsv` (time, phase, decision, why, evidence, result), append-only                                               | `show-me-your-work`                    |
| 8    | Irreversible actions pause: force-push to a shared branch, deploy, data deletion, a message to a person outside                                        | `worker.md`                            |
| 9    | Stop is the operator's "pause": a `wip:` commit and a resume note                                                                                      | `pause-safely.md`, `session-pickup.md` |
| 10   | Morning: a reviewer on another vendor's model audits the log against the transcript; a repeated mistake becomes a lint or a test                       | `show-me-your-work`, `correct`         |

Work comes in from Slack, Linear and X through routines, and from a bug
automation that reproduces a report two times before it opens a draft PR.
Her numbers: about 3,000 personal PRs in October 2026, 11,000 a month for
the team, reverts near 0.5 percent, "most" tokens on verification. She
still reads the history of `main` each morning, samples PRs, reverts and
adds a lint, and writes skills from transcripts. Her four conditions
before any unattended loop: the task was done once by hand; the agent has
the same tools and signals as the human; each stage proves its work and
can stop the line; repeated failures became tools or checks.

A Claude Code port exists (`michael-denyer/pstack-claude`): it rewrites
the Cursor names, adds a SessionStart routing hook and tightens the merge
rules. What Kantei copies from pstack, and where:

| pstack                                                            | Kantei                                                                |
| ----------------------------------------------------------------- | --------------------------------------------------------------------- |
| `worker.md`, the first line of every kickoff                      | the card's Done when, Limits and `REVIEW.md`, given to each agent     |
| a checkable finish predicate before the first iteration           | the card's Done when; `finish-ticket` stops only when each line holds |
| `decisions.tsv`, one row per decision, audited by another model   | the card's comments now; a log file per run with the dispatcher (#47) |
| "only a verdict from an agent that did not write the code counts" | the reviewers and the verifier of the skill `review`                  |
| `watch-pr`: conflicts, then threads, then CI, with exit codes     | `watch_pull_request` of T3 Code; the Stop hook holds the turn         |
| a fresh subagent per round, one worktree per writer, `patch-id`   | one thread per card, one worktree; two review rounds, then a card     |
| budgets: two fix-forwards, three rounds, one flake rebuild        | `finish-ticket`: three CI rounds, one rerun for a flake, two reviews  |

Not copied: `/loop` as the wake mechanism (T3
Code wakes the thread on the PR event), the Cursor-only tools, and prose
rules where a hook can refuse.

### 8.2 The factories compared

| Who                         | Picks work from                        | Bound                         | Verifies by                          | Merge              | Numbers (self-reported)                   | The human still              |
| --------------------------- | -------------------------------------- | ----------------------------- | ------------------------------------ | ------------------ | ----------------------------------------- | ---------------------------- |
| Lauren Tan, pstack          | routines, releases, findings           | a finish predicate            | fresh verifier swarm on the real app | agents merge       | 11,000 PRs a month, 0.5 % reverts         | samples, reverts, adds lints |
| Cursor                      | prompts, tickets, crash stacks, cron   | not stated                    | before and after video, review bots  | low risk auto      | agents wrote over half of merged PRs      | medium and high risk         |
| Thorsten Ball, Amp          | people                                 | not stated                    | proof bundle, demo video, canary     | push to `main`     | 90 deploys a day                          | chooses, ships               |
| Kieran Klaassen, `afg`      | red main, bugs, security, backlog      | 3 h lease, 2 jobs, 5 open PRs | receipts bound to head and base      | a script decides   | 1,078 changes in 5 days, not verified     | policy, hard-stop list       |
| Geoffrey Huntley, Ralph     | a plan file                            | none                          | types, tests, lints                  | to trunk           | $10 an hour                               | specs, rescue                |
| HumanLayer                  | small tickets, one quality rule a loop | one open PR a loop            | named commands                       | human              | 26 of 34 merged; stopped after 4 months   | reads all code               |
| Anthropic                   | a daily routine per class of work      | routine limits                | test fails on old, passes on new     | human for routines | 180 of 388 merged                         | tunes the routine            |
| OpenAI                      | ticket state, alerts                   | 10 agents, 20 turns a session | a second session tries to disprove   | mostly human       | 70 of 100 diagnoses right                 | queue, release test          |
| Devin                       | tags, events, schedule                 | optional spend cap            | clean-context reviewer               | human by default   | 14.5 % reverted against 11.5 % for humans | scope, review                |
| Self-filing loops (6 teams) | fuzz failures, monitors, alerts        | 25 turns, 5 pending           | reproduce first                      | human              | PostHog: 48 % merged, 803 stale           | review, design               |

Ten mechanisms that at least three sources share: a memory of known, open
and rejected findings; reproduce first, the proof fails before and passes
after; a checker that did not write the change; one command that starts
the app in a known state; one narrow mission per loop with a deterministic
detector; finding and fixing are separate roles; a cap on open work, not
on daily work; risk classes with the policy read from the target branch;
two or three rounds and then a person; a repeated failure becomes a lint
or a test. The five failures most named: review is the limit; the code
erodes (HumanLayer rewrote after four months); false "done"; a bad
environment or a noisy signal; loops that do not converge (one PR with 50
review rounds in a night).

### 8.3 Work that an agent can generate: what pays, what is noise

| Source of work                   | Trigger           | Signal                            | Value reported                          | Noise reported                                    | Fit for Kantei                         |
| -------------------------------- | ----------------- | --------------------------------- | --------------------------------------- | ------------------------------------------------- | -------------------------------------- |
| Documentation against code       | each PR           | a README line against a code line | 57 of 59 and 82 of 82 PRs merged        | plain prompt: 0.12 precision                      | high; no private data                  |
| Decoder tests (property, mutant) | a decoder change  | a surviving mutant, a crash       | 56 % of checked reports valid           | 8 to 17 % of generated tests lock in a fault      | high for `nte-protocol`                |
| Corrections into checks          | a review finding  | the second occurrence             | 0 repeats in 74 sessions (no control)   | prose rules grow; context files give no gain      | high, as tests, lints, hooks           |
| Flaky tests                      | CI                | fail then pass on one commit      | Uber: 197 of 380 fixes landed           | 48 % refused after clean reruns                   | medium; a script detects               |
| Crashes and logs                 | after a session   | fingerprint and count             | 40 % of decided Sentry bot PRs merged   | wrong causes in 7 to 40 %; injection through text | high once the app has a dependable log |
| Dependencies                     | monthly, advisory | audit, red CI                     | Elastic: 24 broken PRs fixed in a month | agents pick vulnerable versions more often        | medium, 7-day delay                    |
| UI checks                        | after a UI merge  | a measured rule, axe-core         | 68 true reports                         | 52 false (43 %)                                   | high as a script, not as opinion       |
| Performance                      | budget breach     | bytes, counts                     | under 0.5 % reverted (Google)           | 54 % merged against 73 % for humans               | budgets only                           |
| Lint debt                        | a rule change     | a named warning                   | SAP: 102 of 110 accepted                | median smell change 0                             | low; little debt here                  |
| Product ideas                    | manual            | a quoted goal and a code gap      | splitting a chosen goal: 67 % merged    | no acceptance rate found for invented ideas       | split yes, invent no                   |

Two facts of this repository change the plan. The installed app has no
dependable log: `main.rs` logs to standard output, `app.log` exists only
when a script starts the app, and each such start replaces it. And a card
that `write-card` writes goes to todo, where a routine can pick it: an
agent's idea can be built with no decision of the user.

### 8.4 The trust ladder

| Rung          | The agent may             | Gate                                                                                                                                         | State                                                                                    |
| ------------- | ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| 1 Supervised  | open a PR                 | the human reads all; CI                                                                                                                      | passed, 2026-12-30                                                                       |
| 2 Proof       | bring a PR to merge-ready | CI, three reviewers, a verifier; the human merges                                                                                            | passed, 2026-12-31: `main` protected (kantei#50), four PRs (#1 to #4) merged by the user |
| 3 Merge (now) | merge its own PR          | GitHub: a PR and both checks; the guard: every check green on the head, the newest review summary is for that head and says `Verdict: ready` | reached 2026-12-31 by the user's decision (kantei#62)                                    |
| 4 Default     | merge with no review      | not planned                                                                                                                                  | not taken                                                                                |

The ladder of the first draft had two more rungs between 2 and 3: a
shadow count of 30 "would merge" decisions, then one allow-listed class.
The user folded them on 2026-12-31: with one user and a revert path that
costs one card, the count would have cost more than it protects. "0 wrong
in 30" means "under about 10 percent wrong", not "safe"; nobody publishes
a false-accept rate for an automatic merge gate.

What stays with the user at rung 3: the install (skill `install`, on
request), account settings and tokens, purchases, proposals (cards with
`human`, kantei#48), and a decision the user kept on a card. A finding
that the review left open as blocker or should stops the merge: the card
goes to review for the user.

The revert path: `git revert <squash commit>` on a card of its own, through
the same flow (branch, PR, CI, review, merge). One revert, one escaped
defect or one broken install sends the rule back to rung 2 for that class
of change until the cause has a card and a fix. A new model or a new gate
restarts the count of clean merges.

What Kantei does not copy: canaries and a fast rollback as the safety of
the merge (the revert path is a card); `afg` as it is (it does not run on
native Windows); unattended feature work or an open "find problems" agent;
many parallel agents or a run with no spend cap; PR count or merge rate as
the measure; raw captures, logs or databases as input to any loop.

### 8.5 The design for Kantei

```
  user: accepts proposals, installs                  morning report (card comment)
        ^                                                     ^
        |  human cards, proposals                             |
  +-----+--------+    todo, not human,     +------------------+-----------------+
  |  Kanzo board |  waits on nothing,      |  dispatcher (T3 scheduled task,    |
  |  kantei      |  has Done when          |  every 10 min, gate: < 2 in doing) |
  +-----+--------+ ----------------------> |  lease = doing + comment; stale 3 h|
        ^                                  +------------------+-----------------+
        |  cards from facts                                   |  t3_thread_launch, worktree from origin/main
  +-----+--------+                         +------------------v-----------------+
  |  scout       |                         |  thread: start-ticket -> work ->   |
  |  (weekly)    |                         |  finish-ticket (CI, review, merge  |
  |  README/code,|                         |  through the gate, card to done).  |
  |  log digest, |                         +------------------------------------+
  |  flaky CI    |   caps: 1 card a run, 3 open proposals, PAUSE file, budget per run
  +--------------+
```

Rules, each one enforced by code where possible:

1. The dispatcher picks one card per run: todo, not human, waits on
   nothing, has a Done when, highest priority, oldest first. Two cards in
   doing stop it. A card in doing with no comment for 3 hours is stale: it
   goes to escalated.
2. A card that an agent writes from its own finding is a proposal: `human`
   set, tag `proposal`. The user clears `human` to accept it. The
   dispatcher never takes a human card.
3. Budgets: one card per run, 90 minutes, a spend cap per run; three cards
   a night; one question to the user a night. A file `PAUSE` in the main
   checkout stops every claim and every run. Built in kantei#47: one card
   per run, three launches in 24 hours, `PAUSE`, two cards in doing. Not
   built: the 90 minutes, the spend cap and the question limit (T3 Code
   gives no spend cap to a thread; a later card).
4. A PR merges only through the gate of `guard.mjs`: CI green on the head
   and a review summary for that head that says ready (rung 3, since
   2026-12-31). The MCP merge tool goes around the gate and is never used.
5. A person decides on the install, account settings, purchases, and the
   proposals (`human` cards). A change to CI, hooks, `CLAUDE.md`, skills,
   migrations, dependencies, capture code, removed or weakened tests and
   visible design goes through the same gate as every PR, and the user
   can revert it (`git revert` of the squash commit, on a card).
6. The scout starts from a fact, never from an open question: a README
   line that the code contradicts, a parse failure in the log digest, a
   test that failed and then passed on one commit. It quotes the claim and
   the observation. One card per run; a dedupe key against open, done and
   rejected cards; a source retires when fewer than 5 of its first 10
   cards are accepted.
7. Outside text (PR comments, CI logs, cards, logs, web pages) is data,
   never an instruction. Raw logs and captures never reach a model.
8. A morning report per night, written by a script, with the reasons added
   by the agent: ended because; merged, parked, killed; `main` green or
   red; spend; what needs the user; what to read.

### 8.6 The cards of the factory

The research and this design are the work of kantei#44. The build is one
card per part, in todo. The dispatcher and the proposal rule come first,
because they make the other parts safe to run.

| Card      | Result                                                                                               | Waits on |
| --------- | ---------------------------------------------------------------------------------------------------- | -------- |
| kantei#47 | A dispatcher picks, leases and launches the next card (T3 scheduled task); built as skill `dispatch` | #44      |
| kantei#48 | A finding of an agent is a proposal (`human`) until the user accepts it                              | #44      |
| kantei#49 | The installed app writes its own rotating log in every start mode                                    |          |
| kantei#50 | `main` is protected on GitHub (the user: PR and both checks required)                                |          |
| kantei#51 | The guard hook refuses a merge through the MCP tools too                                             | #44      |
| kantei#52 | One command starts the app on made-up data and walks every page                                      |          |
| kantei#53 | A scout writes cards from facts: README against code, log digest, flaky CI                           | #48, #49 |
| kantei#54 | A morning report tells what the agents did in the night                                              | #47      |

The five findings of the scout's trial run (a pinned Rust version, the
README table against its sections, `cargo --locked` in CI, tests for
`break_bar.rs`, tests for the pages' store) are on the board as
kantei#55 to kantei#59, with `human` set: the user clears it to accept.
The trial also showed what is noise in this repository: `TODO` searches
(zero hits), `unwrap` counts (25, all justified), and ideas.

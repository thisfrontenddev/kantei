---
name: finish-ticket
description: Take the finished code of a card to a PR that CI passed and that a second agent reviewed, merge it when the review left no blocker or should open, and move the card to done with the report. Use when the code of a card is done, when the user says "finish", "open the PR", "hand it off", or when a session resumes on a card's branch with a PR open (the SessionStart note names the step). Asks the user only for what an agent cannot do.
---

# Finish a ticket

A card in done means all of this is done: CI passed, a second agent
reviewed, the PR is merged, and the report on the card says what was
checked and what was not. The skill takes 15 to 60 minutes, most of it
waiting for CI. Start at the step the state shows (the SessionStart note,
or `git status`, `gh pr view`).

Hard limits, from `CLAUDE.md`: never install, never commit or push on
`main`, never `--no-verify`, never poll CI in the foreground, never merge
in another way than step 10 (no `gh api`, no MCP merge tool). A step that
cannot continue sets the card `escalated` (step 12) and stops.

1. **State.** `git status`, the branch (`kantei-<n>-<name>`), the card
   (`get_task`): Goal, Done when, Limits. `git fetch origin`. If
   `origin/main` moved: `git rebase origin/main` first, resolve, and only
   then check.
2. **Read the diff whole**, `git diff origin/main...HEAD`. Take out what
   the card did not ask for (a new card for it, skill `write-card`).
   Leftover `TODO`, debug output, commented code, narration in comments:
   remove. A `Done when` that is not met: say so in the PR and the
   report, do not hide it.
3. **Check.** `bun run check` at the repository root must exit 0. For a
   change under `apps/desktop/src` that shows: skill `check-ui`. Keep the
   pictures (made-up data only) for the PR.
4. **Commit and push.** Small commits, each message names the card:
   `<result> (kantei#<n>)`. `git push -u origin <branch>`; after a rebase,
   `--force-with-lease`.
5. **PR.** Not a draft: review tools skip drafts.
   `gh pr create --title "<result> (kantei#<n>)" --body-file <file>` with
   `.github/pull_request_template.md` filled: Card, Change, Checked (each
   command and its result), Not checked, Done when. Then
   `update_task` with `url` = the PR link. In T3 Code, also
   `link_pull_request`.
6. **Wait for CI, without polling.**
   - In T3 Code: `watch_pull_request` (until checks) and end the turn.
     The thread is woken when CI ends. Never `sleep`, never a loop.
   - Else: `gh pr checks <n> --watch --fail-fast` in a background Bash
     (`run_in_background: true`), and continue when it ends. Also fine:
     `gh event listen --resource <PR URL> --event com.github.pull_request.check_suite.status.changed.v1 --timeout 30m`.
   - Queued over 30 minutes with no runner: escalated (step 12).
7. **CI failed.** Read the log: `ci_logs` in T3 Code, else
   `gh run view <run id> --log-failed`. Decide: the change, or not the
   change (a time limit on a slow runner, a network error)?
   - The change: correct the cause, `bun run check`, push, back to 6.
   - Not the change: `gh run rerun <run id> --failed` once, and a new card
     for the flaky test (skill `write-card`). Fails again: escalated.
   - Three repair rounds at most. Then escalated, with the log's last
     lines in the comment.
8. **Review by a second agent.** Skill `review <n> --unattended`: the
   agents `code-reviewer`, `rules-reviewer`, `test-reviewer`
   (`design-reviewer` for pages) and `finding-verifier`. Then, for each
   confirmed finding:
   - blocker or should: correct it, push, back to 6. After the push, the
     review runs again on the new head: the merge needs a summary that
     says ready for that head.
   - a fix that grows the PR past the card (a new behavior, a new file
     outside the card's area): do not make it. New card, and escalated
     if it blocks the card.
   - a finding you dismiss: write why under its comment
     (`gh api repos/{owner}/{repo}/pulls/<n>/comments/<id>/replies -f body=...`).
   Two review rounds at most. A round is one run of the four agents on
   a head. A new head after a round is not a new round when only the
   verifier reads `git diff <read head>..<new head>` and confirms that
   the change is the corrections of its findings, a rebase with the same
   patch, or a CI fix with no weakened test; then the summary is edited
   with the new `Head:` and "Updated after <short SHA>". A blocker or
   should that stays open after two rounds stops the merge: step 11, the
   card to review.
9. **Rebase check.** `git fetch origin`; if `origin/main` moved since the
   last push: `git rebase origin/main`, `bun run check`, push with
   `--force-with-lease`, back to 6.
10. **Merge.** Only when the review summary says `Verdict: ready` for the
    head that CI passed. From the worktree:
    `gh pr merge <n> --squash --delete-branch`. The guard hook reads
    `gh pr view <n>` first and allows the command only when every check
    passed on the head and the newest `<!-- kantei-review -->` summary
    has that head on its `Head:` line and says ready. A refusal prints the reason: correct
    that (wait for CI, review again, correct a finding). Never go around
    the hook: no `gh api`, no `--admin`, no MCP merge tool. Then wait for
    the merge commit: `gh pr view <n> --json state,mergeCommit` must show
    `MERGED` and the squash commit's `oid`. If the state is still `OPEN`,
    in T3 Code `watch_pull_request` (until merged) and end the turn; else
    `gh event listen --resource <PR URL> --event com.github.pull_request.state.changed.v1 --timeout 10m`.
    The local branch can stay when the worktree is on it: that is fine.
11. **Close the card.** Merged: `update_task` with `status: "done"` and
    the report:
    ```
    **Merged**: <PR link>, squash commit <short SHA> on `main`.
    **Completed**: <the parts, one line each>
    **Checked**: CI <link> passed at <short SHA>; `bun run check` at <SHA>;
    review <link to the summary comment>: <n> findings, <m> corrected, <k> dismissed (why)
    **Not checked**: <build, pictures, real data, install>
    **For the user**: <the install (skill `install`), if the change is in the app; else nothing>
    ```
    Not merged, because a blocker or should stayed open: `update_task`
    with `status: "review"`, `url` the PR, and a comment with the
    finding, why it stayed open, and what the user must decide. Then stop.
12. **Blocked.** `update_task` with `escalated: true` and a comment
    with the facts (times, links, the log's last lines), what you need,
    and what you did meanwhile. Then stop.

Then stop. The install is the user's (skill `install`, on request).

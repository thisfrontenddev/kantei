---
name: finish-ticket
description: Take the finished code of a card to a PR that CI passed, that a second agent reviewed, and that waits for the user's last look, with the card in review. Use when the code of a card is done, when the user says "finish", "open the PR", "hand it off", or when a session resumes on a card's branch with a PR open (the SessionStart note names the step). Never merges.
---

# Finish a ticket

A card in review means all of this is done. The user's last look takes 2
minutes, so the hand-off says exactly where to look. The skill takes 15
to 60 minutes, most of it waiting for CI. Start at the step the state
shows (the SessionStart note, or `git status`, `gh pr view`).

Hard limits, from `CLAUDE.md`: never merge, never install, never commit
or push on `main`, never `--no-verify`, never poll CI in the foreground.
A step that cannot continue sets the card `escalated` (step 10) and stops.

1. **State.** `git status`, the branch (`kantei-<n>-<name>`), the card
   (`get_task`): Goal, Done when, Limits. `git fetch origin`. If
   `origin/main` moved: `git rebase origin/main` first, resolve, and only
   then check.
2. **Read the diff whole**, `git diff origin/main...HEAD`. Take out what
   the card did not ask for (a new card for it, skill `write-card`).
   Leftover `TODO`, debug output, commented code, narration in comments:
   remove. A `Done when` that is not met: say so in the PR and the
   hand-off, do not hide it.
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
   - Queued over 30 minutes with no runner: escalated (step 10).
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
   - blocker or should: correct it, push, back to 6.
   - a fix that grows the PR past the card (a new behavior, a new file
     outside the card's area): do not make it. New card, and escalated
     if it blocks the card.
   - a finding you dismiss: write why under its comment
     (`gh api repos/{owner}/{repo}/pulls/<n>/comments/<id>/replies -f body=...`).
   Two review rounds at most. What stays goes in the hand-off as "Not
   corrected, and why".
9. **Rebase check.** `git fetch origin`; if `origin/main` moved since the
   last push: `git rebase origin/main`, `bun run check`, push with
   `--force-with-lease`, back to 6.
10. **Hand off.** `update_task` with `status: "review"`, `url` the PR, and
    the comment:
    ```
    **Completed**: <the parts, one line each>
    **Checked**: CI <link> passes at <short SHA>; `bun run check` at <SHA>;
    review by a second agent: <n> findings, <m> corrected, <k> dismissed (why)
    **Not corrected, and why**: <...>
    **Not checked**: <build, pictures, real data, install>
    **What the user must look at (2 minutes)**: 1. <...> 2. <...>
    To continue: open the T3 thread of this card, worktree <name>.
    ```
    Blocked instead: `update_task` with `escalated: true` and a comment
    with the facts (times, links, the log's last lines), what you need,
    and what you did meanwhile. Then stop.

Then stop. The user merges, asks for the install, and moves the card to
done. Do not wait for the merge; do not watch the PR after the hand-off.

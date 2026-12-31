// Where a card's work stands: the branch, the card, what is not committed,
// whether origin/main moved, and the PR with its checks. session-start.mjs
// tells it at the start of a session; stop.mjs gates the end of a turn on it.
//
// `gh` is asked once, with a short time limit. When it fails, the state has
// no PR and the hooks say nothing about CI. KANTEI_HOOK_PR_JSON names a file
// that stands in for the answer of `gh pr view`, for the tests.

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";

export const CARD_BRANCH = /^kantei-(\d+)-[\w.-]+$/;
const MAIN = /^(main|master)$/;
const PR_FIELDS = "number,url,state,isDraft,headRefOid,statusCheckRollup,reviewDecision";

export function flowState(cwd, env = process.env) {
  const top = git(["rev-parse", "--show-toplevel"], cwd);
  if (!top || !existsSync(`${top}/scripts/update-assets.ps1`)) return null;
  const branch = git(["rev-parse", "--abbrev-ref", "HEAD"], top);
  const head = git(["rev-parse", "HEAD"], top);
  const card = CARD_BRANCH.exec(branch)?.[1] ?? null;
  const dirty = git(["status", "--porcelain"], top).split("\n").filter(Boolean).length;
  const upstream = git(["rev-parse", "--verify", "-q", "origin/main"], top);
  const behind = upstream ? Number(git(["rev-list", "--count", "HEAD..origin/main"], top) || 0) : 0;
  const ahead = upstream ? Number(git(["rev-list", "--count", "origin/main..HEAD"], top) || 0) : 0;
  const pr = MAIN.test(branch) ? null : pullRequest(top, branch, env);
  return { top, branch, head, card, dirty, behind, ahead, onMain: MAIN.test(branch), pr };
}

/**
 * The answer of `gh pr view <ref> --json <fields>`, parsed, or null when `gh`
 * fails or answers nothing. `file` (KANTEI_HOOK_PR_JSON) stands in for `gh`:
 * its text is the answer. `repo` is passed on as `-R`.
 */
export function pullRequestJson(cwd, ref, fields, { file, repo } = {}) {
  let text;
  if (file) {
    try {
      text = readFileSync(file, "utf8");
    } catch {
      return null;
    }
  } else {
    const args = ["pr", "view", ref, "--json", fields];
    if (repo) args.unshift("-R", repo);
    const done = spawnSync("gh", args, {
      cwd,
      encoding: "utf8",
      timeout: 10_000,
      windowsHide: true,
    });
    if (done.status !== 0 || !done.stdout) return null;
    text = done.stdout;
  }
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

/** The checks of a PR, each as pending, success or failure. */
export function checksOf(raw) {
  const rollup = Array.isArray(raw?.statusCheckRollup) ? raw.statusCheckRollup : [];
  return rollup.map((check) => ({
    name: check.name ?? check.context ?? "check",
    state: checkState(check),
    url: check.detailsUrl ?? check.targetUrl ?? null,
  }));
}

/** The open or merged PR of the branch, with its checks summed up, or null. */
function pullRequest(top, branch, env) {
  const raw = pullRequestJson(top, branch, PR_FIELDS, { file: env.KANTEI_HOOK_PR_JSON });
  if (raw === null) return null;
  const checks = checksOf(raw);
  const failing = checks.filter((check) => check.state === "failure");
  let ci = "none";
  if (checks.length > 0) {
    if (failing.length > 0) ci = "failure";
    else if (checks.some((check) => check.state === "pending")) ci = "pending";
    else ci = "success";
  }
  return {
    number: raw.number,
    url: raw.url,
    state: String(raw.state ?? "").toUpperCase(),
    draft: Boolean(raw.isDraft),
    head: raw.headRefOid ?? null,
    review: raw.reviewDecision ?? "",
    ci,
    failing: failing.map((check) => check.name),
    checks: checks.length,
  };
}

/** pending, success or failure, from a check run or a commit status. */
function checkState(check) {
  const status = String(check.status ?? "").toUpperCase();
  const conclusion = String(check.conclusion ?? check.state ?? "").toUpperCase();
  if (status && status !== "COMPLETED") return "pending";
  if (/^(SUCCESS|NEUTRAL|SKIPPED)$/.test(conclusion)) return "success";
  if (/^(PENDING|EXPECTED|QUEUED|IN_PROGRESS|)$/.test(conclusion)) return "pending";
  return "failure";
}

/** The state in a few plain sentences, for the agent. */
export function describe(state) {
  if (state === null) return null;
  const lines = [];
  if (state.onMain) {
    lines.push(
      `The checkout is on \`${state.branch}\`. The work of a card happens on a branch ` +
        "`kantei-<number>-<short-name>` in a worktree (skill `start-ticket`); `main` only takes installs.",
    );
    return lines.join(" ");
  }
  const card = state.card ? `, card kantei#${state.card}` : ", no card in the name";
  lines.push(`Branch \`${state.branch}\`${card}.`);
  if (state.dirty > 0) lines.push(`${state.dirty} file(s) changed and not committed.`);
  if (state.behind > 0) {
    lines.push(
      `origin/main is ${state.behind} commit(s) ahead: rebase on it before the PR or before the hand-off.`,
    );
  }
  const pr = state.pr;
  if (!pr) {
    if (state.ahead > 0) lines.push(`${state.ahead} commit(s) ahead of origin/main, no PR yet.`);
  } else if (pr.state === "MERGED") {
    lines.push(`PR #${pr.number} is merged.`);
  } else if (pr.state === "CLOSED") {
    lines.push(`PR #${pr.number} is closed.`);
  } else {
    const where =
      pr.head && state.head && !state.head.startsWith(pr.head) ? ", local HEAD not pushed" : "";
    const draft = pr.draft ? " (draft: review tools skip drafts)" : "";
    lines.push(`PR #${pr.number} open${draft}${where}: ${pr.url}.`);
    lines.push(ciSentence(pr));
  }
  return lines.join(" ");
}

export function ciSentence(pr) {
  const head = pr.head ? pr.head.slice(0, 7) : "the head";
  if (pr.ci === "none") return `CI has not reported on ${head} yet.`;
  if (pr.ci === "pending") return `CI runs on ${head}.`;
  if (pr.ci === "failure") return `CI failed on ${head}: ${pr.failing.join(", ")}.`;
  return `CI passed on ${head} (${pr.checks} checks).`;
}

function git(args, cwd) {
  const done = spawnSync("git", args, {
    cwd,
    encoding: "utf8",
    timeout: 10_000,
    windowsHide: true,
  });
  return done.status === 0 ? (done.stdout ?? "").trim() : "";
}

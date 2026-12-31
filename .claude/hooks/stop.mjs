// At the end of a turn (Stop): on a card's branch with an open PR, the
// turn does not end while CI on the pushed commit is red or still runs,
// or when it passed and the review, the merge or the card's close may
// still be missing. Each state of
// each commit blocks one time only, so a session is never held in a loop.
// A failure of the hook ends the turn as if the hook were not there.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { ciSentence, flowState } from "./flow.mjs";

try {
  const input = JSON.parse(await Bun.stdin.text());
  const reason = gate(input, flowState(input.cwd ?? process.cwd()));
  if (reason) console.log(JSON.stringify({ decision: "block", reason }));
} catch (error) {
  console.error(`The stop hook failed and held nothing: ${error?.stack ?? error}`);
  process.exitCode = 1;
}

/** Why the turn must go on, or null. */
export function gate(input, state) {
  if (input.stop_hook_active) return null;
  if (!state || state.onMain || !state.card || !state.pr) return null;
  const pr = state.pr;
  if (pr.state !== "OPEN") return null;
  // The pushed commit is judged, never a local one.
  const sha = pr.head ?? state.head;
  if (!sha) return null;
  const key = `${sha}:${pr.ci}`;
  const seen = remember(input, key);
  if (seen) return null;
  const waits = Array.isArray(input.background_tasks) && input.background_tasks.length > 0;
  const where = `PR #${pr.number} (kantei#${state.card})`;
  if (pr.ci === "failure") {
    return (
      `${ciSentence(pr)} The card is not done while CI is red on ${where}. Read the log ` +
      "(`ci_logs` in T3 Code, else `gh run view <id> --log-failed`), correct the cause, run " +
      "`bun run check`, push (skill `finish-ticket`, step 7). If you already did and wait for CI, stop again."
    );
  }
  if (pr.ci === "pending" || pr.ci === "none") {
    if (waits) return null;
    return (
      `${ciSentence(pr)} The card is not done at "PR open" (${where}): wait for CI without polling. ` +
      "In T3 Code call `watch_pull_request` and end the turn; else start " +
      `\`gh pr checks ${pr.number} --watch --fail-fast\` in a background Bash (skill \`finish-ticket\`, step 6). ` +
      "If you already did, stop again."
    );
  }
  return (
    `${ciSentence(pr)} ${where}: if the review by a second agent (skill \`review ${pr.number} --unattended\`), ` +
    `the rebase check, the merge (\`gh pr merge ${pr.number} --squash --delete-branch\`) and the card to done ` +
    "are not done, do them now (skill `finish-ticket`, steps 8 to 11). If the card is in review " +
    "with an open finding, stop again."
  );
}

/** True when this session was already held for this key. Records it otherwise. */
function remember(input, key) {
  const folder = input.scratchpad_dir || path.join(tmpdir(), "kantei-hooks");
  const file = path.join(
    folder,
    `stop-${String(input.session_id ?? "session").replace(/[^\w-]/g, "")}.json`,
  );
  let seen = [];
  try {
    seen = JSON.parse(readFileSync(file, "utf8"));
  } catch {
    seen = [];
  }
  if (seen.includes(key)) return true;
  try {
    if (!existsSync(folder)) mkdirSync(folder, { recursive: true });
    writeFileSync(file, JSON.stringify([...seen, key].slice(-50)));
  } catch {
    // Without a record, the next stop blocks again, at worst once per turn.
  }
  return false;
}

// At the start of a session, and again after a compaction (SessionStart):
// tell the agent where the card's work stands, in a few sentences. It
// adds context; it decides nothing. A failure shows a notice and adds nothing.

import { describe, flowState } from "./flow.mjs";

try {
  const input = JSON.parse(await Bun.stdin.text());
  const state = flowState(input.cwd ?? process.cwd());
  const text = describe(state);
  if (text) {
    const next = nextStep(state);
    console.log(
      JSON.stringify({
        hookSpecificOutput: {
          hookEventName: "SessionStart",
          additionalContext: `Ticket flow: ${text}${next ? ` ${next}` : ""}`,
        },
      }),
    );
  }
} catch (error) {
  console.error(`The session-start hook failed and added nothing: ${error?.stack ?? error}`);
  process.exitCode = 1;
}

/** The step that the state points at: a step of finish-ticket, or the next card. */
export function nextStep(state) {
  if (!state || state.onMain || !state.card) return null;
  const pr = state.pr;
  if (!pr) return "Next: the work of the card, then skill `finish-ticket` from step 1.";
  if (pr.state === "MERGED" || pr.state === "CLOSED") {
    return "Next: this card is the user's now. The next card starts with skill `start-ticket`.";
  }
  if (pr.ci === "failure")
    return "Next: read the failing log, correct the cause, push (skill `finish-ticket`, step 7).";
  if (pr.ci === "pending" || pr.ci === "none") {
    return "Next: wait for CI without polling (skill `finish-ticket`, step 6).";
  }
  return "Next: the review by a second agent, then the hand-off (skill `finish-ticket`, steps 8 to 10), unless the card is already in review.";
}

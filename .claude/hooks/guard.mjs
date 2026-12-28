// Before a tool runs (PreToolUse): refuse the mistakes listed in rules.mjs.
// If this script itself fails, the call goes through: exit code 1 only
// shows a notice.

import { check } from "./rules.mjs";

try {
  const reason = check(JSON.parse(await Bun.stdin.text()));
  if (reason) {
    console.log(
      JSON.stringify({
        hookSpecificOutput: {
          hookEventName: "PreToolUse",
          permissionDecision: "deny",
          permissionDecisionReason: reason,
        },
      }),
    );
  }
} catch (error) {
  console.error(`The guard hook failed and let the call through: ${error?.stack ?? error}`);
  process.exitCode = 1;
}

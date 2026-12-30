// Before a tool runs (PreToolUse): refuse the mistakes listed in rules.mjs,
// and add a reminder to a call that goes through when rules.mjs has one.
// If this script itself fails, the call goes through: exit code 1 only
// shows a notice.

import { check, remind } from "./rules.mjs";

try {
  const input = JSON.parse(await Bun.stdin.text());
  const reason = check(input);
  const reminder = reason ? null : remind(input);
  if (reminder) {
    // No decision: the call asks for permission as it would without the hook.
    console.log(
      JSON.stringify({
        hookSpecificOutput: { hookEventName: "PreToolUse", additionalContext: reminder },
      }),
    );
  }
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

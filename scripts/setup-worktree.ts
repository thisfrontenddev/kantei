// Set up a worktree so that a thread can start its work at once. T3 Code runs
// it when it makes a worktree ("run on worktree create", in the project's
// scripts); the skill `start-ticket` runs it when something is missing. It is
// safe to run again: each step does nothing when its result is there.
//
//   bun scripts/setup-worktree.ts            everything
//   bun scripts/setup-worktree.ts --no-rust  without the Rust build
//
// 1. `bun install --frozen-lockfile`.
// 2. `data\test` leads to the main checkout's copy of the real data, so that
//    the worktree does not make a copy of its own (scripts/test-data/folders.ts).
// 3. `bun run web:build`: the Rust crate of the desktop app embeds the built
//    pages, and `bun run types` needs them.
// 4. `cargo build --workspace --all-targets`, in this worktree's own `target`
//    folder. Never share one build folder between worktrees: measured on
//    2026-12-30, a shared folder gave one worktree the other one's program.

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { ROOT, run, shareTestData } from "./test-data/folders";

/** `cargo` from the PATH, or from its usual place when the PATH lacks it. */
function cargo(): string {
  const usual = join(
    homedir(),
    ".cargo",
    "bin",
    process.platform === "win32" ? "cargo.exe" : "cargo",
  );
  const onPath = spawnSync("cargo", ["--version"], { encoding: "utf8" }).status === 0;
  return onPath || !existsSync(usual) ? "cargo" : usual;
}

function step(what: string, command: string, args: string[]): void {
  console.log(`> ${what}`);
  const done = spawnSync(command, args, { cwd: ROOT, stdio: "inherit" });
  if (done.error) throw new Error(`${what}: ${done.error.message}`);
  if (done.status !== 0) throw new Error(`${what} failed with exit code ${done.status}.`);
}

await run(() => {
  const started = Date.now();
  step("bun install --frozen-lockfile", "bun", ["install", "--frozen-lockfile"]);
  const linked = shareTestData();
  console.log(`> ${linked ?? "data\\test is this checkout's own, or the link is there already"}`);
  step("bun run web:build", "bun", ["run", "web:build"]);
  if (!process.argv.includes("--no-rust")) {
    step("cargo build --workspace --all-targets", cargo(), [
      "build",
      "--workspace",
      "--all-targets",
    ]);
  }
  console.log(
    `The worktree ${ROOT} is ready, after ${Math.round((Date.now() - started) / 1000)} s.`,
  );
});

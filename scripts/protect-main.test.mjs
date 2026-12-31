// Run with: bun run test:scripts
// Checks the ruleset file, and runs protect-main.ps1 against a stand-in for
// gh that records its calls and answers with canned JSON. GitHub is not
// touched.

import { afterAll, expect, setDefaultTimeout, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

setDefaultTimeout(60_000);
const HERE = import.meta.dir;
const ruleset = JSON.parse(readFileSync(path.join(HERE, "../.github/rulesets/main.json"), "utf8"));
const base = mkdtempSync(path.join(tmpdir(), "kantei-protect-"));
afterAll(() => rmSync(base, { recursive: true, force: true }));

test("the ruleset protects the default branch with a PR and both checks", () => {
  expect(ruleset.enforcement).toBe("active");
  expect(ruleset.conditions.ref_name.include).toEqual(["~DEFAULT_BRANCH"]);
  expect(ruleset.bypass_actors).toEqual([]);
  const rule = (type) => ruleset.rules.find((r) => r.type === type);
  expect(rule("deletion")).toBeDefined();
  expect(rule("non_fast_forward")).toBeDefined();
  // 1 approval would lock out the owner: the agents open PRs from the owner's account.
  expect(rule("pull_request").parameters.required_approving_review_count).toBe(0);
  const checks = rule("required_status_checks").parameters;
  expect(checks.strict_required_status_checks_policy).toBe(true);
  expect(checks.required_status_checks.map((c) => c.context).sort()).toEqual([
    "Rust (fmt, clippy, tests)",
    "Web (lint, types, tests, build)",
  ]);
  // The same names as the jobs of CI.
  const ci = readFileSync(path.join(HERE, "../.github/workflows/ci.yml"), "utf8");
  for (const check of checks.required_status_checks) expect(ci).toContain(`name: ${check.context}`);
});

// A stand-in gh: records the call, answers from canned files by the verb.
const fakeGh = (answers) => {
  const folder = path.join(base, `gh-${Math.random().toString(36).slice(2)}`);
  rmSync(folder, { recursive: true, force: true });
  spawnSync("cmd", ["/c", "mkdir", folder]);
  for (const [name, text] of Object.entries(answers)) writeFileSync(path.join(folder, name), text);
  writeFileSync(
    path.join(folder, "gh.cmd"),
    [
      "@echo off",
      `echo %* >> "${folder}\\calls.txt"`,
      `if "%2"=="repos/{owner}/{repo}/rulesets" type "${folder}\\list.json" & exit /b 0`,
      `if "%2"=="repos/{owner}/{repo}/rules/branches/main" type "${folder}\\rules.json" & exit /b 0`,
      `type "${folder}\\made.json"`,
      "exit /b 0",
    ].join("\r\n"),
  );
  return folder;
};
const run = (folder, ...args) =>
  spawnSync(
    "powershell",
    [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      path.join(HERE, "protect-main.ps1"),
      ...args,
    ],
    { encoding: "utf8", env: { ...process.env, PATH: `${folder};${process.env.PATH}` } },
  );
const inEffect = JSON.stringify([
  { type: "deletion" },
  { type: "non_fast_forward" },
  { type: "pull_request" },
  {
    type: "required_status_checks",
    parameters: { required_status_checks: [{ context: "Web (lint, types, tests, build)" }] },
  },
]);

test("a missing ruleset is created, an existing one is updated", () => {
  const fresh = fakeGh({ "list.json": "[]", "made.json": '{"id":7}', "rules.json": inEffect });
  let done = run(fresh);
  expect(done.status).toBe(0);
  expect(done.stdout).toContain("(7) created");
  let calls = readFileSync(path.join(fresh, "calls.txt"), "utf8");
  expect(calls).toMatch(/-X POST repos\/\{owner\}\/\{repo\}\/rulesets --input/);

  const existing = fakeGh({
    "list.json": '[{"id":30935986,"name":"main protection"}]',
    "made.json": "{}",
    "rules.json": inEffect,
  });
  done = run(existing);
  expect(done.status).toBe(0);
  expect(done.stdout).toContain("(30935986) updated");
  calls = readFileSync(path.join(existing, "calls.txt"), "utf8");
  expect(calls).toMatch(/-X PUT repos\/\{owner\}\/\{repo\}\/rulesets\/30935986 --input/);
  expect(done.stdout).toContain("Required checks: Web (lint, types, tests, build)");
});

test("a rule the server does not apply fails the script", () => {
  const weak = fakeGh({
    "list.json": "[]",
    "made.json": '{"id":1}',
    "rules.json": '[{"type":"deletion"}]',
  });
  const done = run(weak, "-Show");
  expect(done.status).toBe(1);
  expect(done.stdout).toContain("MISSING: non_fast_forward");
  // -Show writes nothing to GitHub.
  expect(readFileSync(path.join(weak, "calls.txt"), "utf8")).not.toMatch(/-X (PUT|POST)/);
});

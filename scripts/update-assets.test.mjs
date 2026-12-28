// Run with: bun run test:scripts
// Runs update-assets.ps1 in a small made-up repository with a made-up
// upstream and a stand-in for nte.exe. Nothing real is touched.

import { afterAll, beforeAll, expect, setDefaultTimeout, test } from "bun:test";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

setDefaultTimeout(60_000);
const base = mkdtempSync(path.join(tmpdir(), "kantei-assets-"));
const upstream = path.join(base, "upstream");
const checkout = path.join(base, "checkout");
afterAll(() => rmSync(base, { recursive: true, force: true }));

const put = (folder, file, text) => {
  mkdirSync(path.dirname(path.join(folder, file)), { recursive: true });
  writeFileSync(path.join(folder, file), text);
};
const git = (cwd, ...args) => {
  const done = spawnSync("git", args, { cwd, encoding: "utf8" });
  if (done.status !== 0) throw new Error(`git ${args.join(" ")}: ${done.stderr}`);
  return done.stdout.trim();
};
const commitAll = (cwd, message) => {
  git(cwd, "add", "-A");
  git(cwd, "commit", "-qm", message);
};
const start = (cwd) => {
  mkdirSync(cwd, { recursive: true });
  git(cwd, "init", "-q", "-b", "main");
  for (const [name, value] of [
    ["user.name", "Test"],
    ["user.email", "test@example.invalid"],
    ["core.autocrlf", "false"],
  ]) {
    git(cwd, "config", name, value);
  }
};
/** Run the script as typed in PowerShell, with everything it prints. */
const update = (more = "", { cwd = checkout, env = {} } = {}) => {
  const script = path.relative(cwd, path.join(checkout, "scripts/update-assets.ps1"));
  const line = `& '.\\${script}' ${more}; exit $LASTEXITCODE`;
  const done = spawnSync(
    "powershell",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", line],
    { cwd, encoding: "utf8", env: { ...process.env, ...env } },
  );
  // Long lines are broken at the width of the window.
  return `${done.stdout}\n${done.stderr}`.replace(/\s+/g, " ");
};
const NTE = "-Nte '..\\nte.cmd'";
const sameData = () =>
  expect(git(checkout, "rev-parse", "HEAD:repos/NTE_Assets")).toBe(
    git(upstream, "rev-parse", "HEAD^{tree}"),
  );

beforeAll(() => {
  start(upstream);
  put(upstream, "DataTable/A/1.json", "[1]\n");
  put(upstream, "DataTable/A/2.json", "[2]\n");
  commitAll(upstream, "one");

  start(checkout);
  mkdirSync(path.join(checkout, "scripts"));
  copyFileSync(
    path.join(import.meta.dir, "update-assets.ps1"),
    path.join(checkout, "scripts/update-assets.ps1"),
  );
  put(checkout, "crates/nte-engine/data/names.json", "{}\n");
  put(checkout, "apps/desktop/src/assets/game/a.txt", "a\n");
  commitAll(checkout, "start");
  // The folder as `git subtree add --squash` leaves it.
  const first = git(upstream, "rev-parse", "HEAD");
  git(checkout, "remote", "add", "nte-assets", upstream);
  git(checkout, "fetch", "-q", "--depth", "1", "nte-assets", "main");
  const squash = git(
    checkout,
    ...["commit-tree", `${first}^{tree}`, "-m", "Squashed 'repos/NTE_Assets/' content"],
    ...["-m", `git-subtree-dir: repos/NTE_Assets\ngit-subtree-split: ${first}`],
  );
  git(checkout, "merge", "-q", "--allow-unrelated-histories", "-s", "ours", "--no-commit", squash);
  git(checkout, "read-tree", "--prefix=repos/NTE_Assets/", "-u", squash);
  git(checkout, "commit", "-qm", "Add the data");
  git(checkout, "update-ref", "-d", "refs/remotes/nte-assets/main");
  writeFileSync(
    path.join(base, "nte.cmd"),
    '@echo a warning 1>&2\r\n@if "%FAIL%"=="1" exit /b 1\r\n@exit /b 0\r\n',
  );
});

test("up to date: only the map is written", () => {
  expect(update(NTE)).toContain("is up to date");
  const map = readFileSync(path.join(checkout, "repos/CLAUDE.md"), "utf8");
  expect(map).toContain("## DataTable");
  expect(map).toContain("Folders: A.");
  expect(map).not.toContain("\r");
  commitAll(checkout, "map");
});

test("a wrong -Nte stops it before anything is merged", () => {
  put(upstream, "DataTable/A/2.json", "[22]\n");
  put(upstream, "UI/n.png", "n");
  rmSync(path.join(upstream, "DataTable/A/1.json"));
  commitAll(upstream, "two");
  const head = git(checkout, "rev-parse", "HEAD");
  expect(update("-Nte .\\missing.exe")).toContain("missing.exe");
  expect(git(checkout, "rev-parse", "HEAD")).toBe(head);
});

test("an update whose tables fail says what to do, and -SkipFetch goes on", () => {
  // From another folder, with git's own chatter on the error stream.
  const options = { cwd: path.join(checkout, "scripts"), env: { FAIL: "1", GIT_TRACE: "1" } };
  const output = update("-Nte '..\\..\\nte.cmd'", options);
  expect(output).toContain("run this again with -SkipFetch");
  sameData();
  expect(git(checkout, "status", "--porcelain")).toBe("");
  // The warning on the error stream is no failure, also when redirected.
  expect(update(`${NTE} -SkipFetch 2>&1`)).toContain("Map written");
  commitAll(checkout, "tables");
});

test("a second update, and the map stays", () => {
  put(upstream, "DataTable/A/2.json", "[222]\n");
  commitAll(upstream, "three");
  expect(update(NTE)).toContain("updated from");
  sameData();
  expect(existsSync(path.join(checkout, "repos/CLAUDE.md"))).toBe(true);
  expect(update(NTE)).toContain("is up to date");
});

test("a conflict is taken back", () => {
  put(checkout, "repos/NTE_Assets/DataTable/A/2.json", "[0]\n");
  commitAll(checkout, "edited here");
  put(upstream, "DataTable/A/2.json", "[2222]\n");
  commitAll(upstream, "four");
  const head = git(checkout, "rev-parse", "HEAD");
  expect(update(NTE)).toContain("could not be merged, and nothing was changed");
  expect(git(checkout, "rev-parse", "HEAD")).toBe(head);
  expect(git(checkout, "status", "--porcelain")).toBe("");
});

test("a missing remote is named", () => {
  git(checkout, "remote", "remove", "nte-assets");
  expect(update(NTE)).toContain("'nte-assets' does not appear to be a git repository");
});

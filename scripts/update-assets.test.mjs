// Run with: bun run test:scripts
// Runs update-assets.ps1 in a small made-up repository with a made-up
// upstream, a made-up mirror and a stand-in for nte.exe. The game data goes
// to a made-up folder outside the checkout. Nothing real is touched.

import { afterAll, beforeAll, expect, setDefaultTimeout, test } from "bun:test";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

setDefaultTimeout(60_000);
const base = mkdtempSync(path.join(tmpdir(), "kantei-assets-"));
const upstream = path.join(base, "upstream");
const mirror = path.join(base, "mirror.git");
const checkout = path.join(base, "checkout");
const assets = path.join(base, "nte-assets");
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
/**
 * Run the script as typed in PowerShell, with everything it prints. The real
 * upstream and the real mirror are never its defaults here.
 */
const update = (more = "", { cwd = checkout, env = {} } = {}) => {
  const script = path.relative(cwd, path.join(checkout, "scripts/update-assets.ps1"));
  const made = [
    /-Upstream\b/.test(more) ? "" : `-Upstream '${upstream}'`,
    /-Mirror\b/.test(more) ? "" : "-Mirror ''",
  ].join(" ");
  const line = `& '.\\${script}' ${more} ${made}; exit $LASTEXITCODE`;
  const done = spawnSync(
    "powershell",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", line],
    { cwd, encoding: "utf8", env: { ...process.env, KANTEI_ASSETS: assets, ...env } },
  );
  // Long lines are broken at the width of the window.
  return `${done.stdout}\n${done.stderr}`.replace(/\s+/g, " ");
};
const NTE = "-Nte '..\\nte.cmd'";
const MIRROR = `-Mirror '${mirror}'`;
const MAP = ".claude/skills/game-data/map.md";
const sameData = () => {
  expect(git(assets, "rev-parse", "HEAD")).toBe(git(upstream, "rev-parse", "HEAD"));
  expect(git(assets, "status", "--porcelain")).toBe("");
};
const mirrored = () => git(mirror, "rev-parse", "refs/heads/main");

beforeAll(() => {
  start(upstream);
  put(upstream, "DataTable/A/1.json", "[1]\n");
  put(upstream, "DataTable/A/2.json", "[2]\n");
  commitAll(upstream, "one");
  mkdirSync(mirror);
  git(mirror, "init", "-q", "--bare", "-b", "main");

  start(checkout);
  mkdirSync(path.join(checkout, "scripts"));
  copyFileSync(
    path.join(import.meta.dir, "update-assets.ps1"),
    path.join(checkout, "scripts/update-assets.ps1"),
  );
  put(checkout, "crates/nte-engine/data/names.json", "{}\n");
  put(checkout, "apps/desktop/src/assets/game/a.txt", "a\n");
  put(checkout, MAP, "old\n");
  commitAll(checkout, "start");
  // It prints its words, so that a test sees which folder it was given.
  writeFileSync(
    path.join(base, "nte.cmd"),
    '@echo a warning 1>&2\r\n@echo nte %*\r\n@if "%FAIL%"=="1" exit /b 1\r\n@exit /b 0\r\n',
  );
});

test("a wrong -Nte stops it before anything is fetched", () => {
  expect(update("-Nte .\\missing.exe")).toContain("missing.exe");
  expect(() => git(assets, "rev-parse", "HEAD")).toThrow();
});

test("the first run clones the folder and writes the map; no mirror is said", () => {
  const output = update(NTE);
  expect(output).toContain("Game data cloned from upstream at");
  expect(git(assets, "remote", "get-url", "--push", "origin")).toBe("no-pushing-to-upstream");
  expect(output).toContain("No mirror");
  expect(output).toContain(`tables --assets ${assets}`);
  expect(output).toContain(`tables --assets ${assets} --icons`);
  sameData();
  const map = readFileSync(path.join(checkout, MAP), "utf8");
  expect(map).toContain("## DataTable");
  expect(map).toContain("Folders: A.");
  expect(map).not.toContain(".git");
  expect(map).not.toContain("\r");
  expect(output).toContain("map.md");
  commitAll(checkout, "map");
});

test("up to date: nothing changes, and the mirror gets the data", () => {
  const output = update(`${NTE} ${MIRROR}`);
  expect(output).toContain("is up to date");
  expect(output).toContain("Mirror up to date");
  expect(output).toContain("Neither the tables nor the map changed");
  expect(mirrored()).toBe(git(upstream, "rev-parse", "HEAD"));
});

test("an update whose tables fail says what to do, and -SkipFetch goes on", () => {
  put(upstream, "DataTable/A/2.json", "[22]\n");
  put(upstream, "UI/n.png", "n");
  rmSync(path.join(upstream, "DataTable/A/1.json"));
  commitAll(upstream, "two");
  // From another folder, with git's own chatter on the error stream.
  const options = { cwd: path.join(checkout, "scripts"), env: { FAIL: "1", GIT_TRACE: "1" } };
  const output = update(`-Nte '..\\..\\nte.cmd' ${MIRROR}`, options);
  expect(output).toContain("Game data updated from");
  expect(output).toContain("run this again with -SkipFetch");
  sameData();
  // The backup is made before the tables: it has the new data already.
  expect(mirrored()).toBe(git(upstream, "rev-parse", "HEAD"));
  // The warning on the error stream is no failure, also when redirected.
  const again = update(`${NTE} -SkipFetch 2>&1`);
  expect(again).toContain("Map written");
  expect(again).not.toContain("up to date");
  expect(readFileSync(path.join(checkout, MAP), "utf8")).toContain("## UI");
});

test("another folder can be named, and the map alone written", () => {
  const other = path.join(base, "other");
  put(other, "Text/B/1.json", "[1]\n");
  expect(update(`-MapOnly -Assets '${other}'`)).toContain("Map written");
  expect(readFileSync(path.join(checkout, MAP), "utf8")).toContain("Folders: B.");
  expect(update(`-MapOnly -Assets '${path.join(base, "missing")}'`)).toContain("is not in");
  expect(update(`${NTE} -SkipFetch -Assets '${path.join(base, "missing")}'`)).toContain(
    "to clone it",
  );
  expect(update(`${NTE} -Assets '${other}'`)).toContain("is no git clone");
});

test("a mirror that fails is a warning, and the next run mends it", () => {
  put(upstream, "DataTable/A/2.json", "[222]\n");
  commitAll(upstream, "three");
  const kept = `${mirror}.away`;
  renameSync(mirror, kept);
  const output = update(`${NTE} ${MIRROR}`);
  expect(output).toContain("the mirror was NOT updated");
  expect(output).toContain("Map written");
  sameData();
  renameSync(kept, mirror);
  expect(update(`${NTE} ${MIRROR}`)).toContain("Mirror up to date");
  expect(mirrored()).toBe(git(upstream, "rev-parse", "HEAD"));
});

test("game data that was edited here is not fetched over", () => {
  put(assets, "DataTable/A/2.json", "[0]\n");
  put(upstream, "DataTable/A/2.json", "[2222]\n");
  commitAll(upstream, "four");
  const head = git(assets, "rev-parse", "HEAD");
  expect(update(NTE)).toContain("has changes of its own, and nothing was fetched");
  expect(git(assets, "rev-parse", "HEAD")).toBe(head);
  git(assets, "checkout", "--", ".");
  expect(update(NTE)).toContain("Game data updated from");
  sameData();
});

test("a clone that is ahead of upstream says so", () => {
  const head = git(assets, "rev-parse", "HEAD");
  git(
    assets,
    "-c",
    "user.name=T",
    "-c",
    "user.email=t@example.invalid",
    "commit",
    "-q",
    "--allow-empty",
    "-m",
    "ours",
  );
  const output = update(NTE);
  expect(output).toContain("has commits that upstream");
  expect(output).not.toContain("Game data updated from");
  git(assets, "reset", "-q", "--hard", head);
});

test("an upstream with a rewritten history changes nothing", () => {
  git(upstream, "commit", "-q", "--amend", "-m", "four, again");
  put(upstream, "DataTable/A/2.json", "[3]\n");
  commitAll(upstream, "five");
  const head = git(assets, "rev-parse", "HEAD");
  expect(update(NTE)).toContain("could not be moved forward");
  expect(git(assets, "rev-parse", "HEAD")).toBe(head);
});

test("an upstream that is gone: the folder stays, and the tables are still made", () => {
  const head = git(assets, "rev-parse", "HEAD");
  const output = update(`${NTE} ${MIRROR} -Upstream '${path.join(base, "gone")}'`);
  expect(output).toContain("could not be reached. The game data stays at");
  expect(output).toContain("Map written");
  expect(git(assets, "rev-parse", "HEAD")).toBe(head);
});

test("an upstream that is gone and no folder: the mirror is cloned", () => {
  const fresh = path.join(base, "fresh");
  const gone = path.join(base, "gone");
  const output = update(`${NTE} ${MIRROR} -Upstream '${gone}' -Assets '${fresh}'`);
  expect(output).toContain("could not be cloned. Cloning the mirror instead");
  expect(output).toContain("Game data cloned from the mirror at");
  expect(output).toContain(`tables --assets ${fresh}`);
  expect(git(fresh, "rev-parse", "HEAD")).toBe(mirrored());
  expect(git(fresh, "remote", "get-url", "origin")).toBe(gone);
  expect(git(fresh, "remote", "get-url", "mirror")).toBe(mirror);
  // Without a mirror there is nothing to clone, and it says why.
  const none = update(`${NTE} -Upstream '${gone}' -Assets '${path.join(base, "none")}'`);
  expect(none).toContain("git clone failed");
  expect(none).not.toContain("Map written");
});

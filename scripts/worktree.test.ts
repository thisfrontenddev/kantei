// Run with: bun run test:scripts
// What several worktrees share and what they do not: the copy of the real
// data (scripts/test-data/folders.ts) and the port of the page
// (scripts/ports.ts). Everything happens in a made-up repository.

import { afterAll, beforeAll, expect, setDefaultTimeout, test } from "bun:test";
import { spawnSync } from "node:child_process";
import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { freePort, givenPort } from "./ports";
import { mainCheckout, shareTestData } from "./test-data/folders";

setDefaultTimeout(60_000);
const base = mkdtempSync(path.join(tmpdir(), "kantei-worktree-"));
const main = path.join(base, "main");
const worktree = path.join(base, "worktree");
const alone = path.join(base, "alone");
afterAll(() => rmSync(base, { recursive: true, force: true }));

const git = (cwd: string, ...args: string[]) => {
  const done = spawnSync("git", args, { cwd, encoding: "utf8" });
  if (done.status !== 0) throw new Error(`git ${args.join(" ")}: ${done.stderr}`);
  return done.stdout.trim();
};

beforeAll(() => {
  mkdirSync(main, { recursive: true });
  git(main, "init", "-q", "-b", "main");
  git(main, "config", "user.name", "Test");
  git(main, "config", "user.email", "test@example.invalid");
  writeFileSync(path.join(main, "a.txt"), "a\n");
  git(main, "add", "-A");
  git(main, "commit", "-qm", "start");
  git(main, "worktree", "add", "-q", worktree, "-b", "card");
  mkdirSync(alone);
});

const isLink = (folder: string) => existsSync(folder) && lstatSync(folder).isSymbolicLink();
// The temp folder can have a short name (`RUNNER~1` on CI); git answers with
// the long one. Paths are compared as they really are.
const same = (a: string | null, b: string) =>
  a !== null && realpathSync.native(a).toLowerCase() === realpathSync.native(b).toLowerCase();

test("the main checkout is found from a worktree, and is itself from itself", () => {
  expect(same(mainCheckout(worktree), main)).toBe(true);
  expect(same(mainCheckout(main), main)).toBe(true);
  expect(mainCheckout(alone)).toBeNull();
});

test("in a worktree, data/test becomes a link to the main checkout's copy", () => {
  const said = shareTestData(worktree);
  expect(said).toContain("data\\test leads to the copy of the real data in ");
  const shared = said?.slice(said.indexOf(" in ") + 4) ?? "";
  expect(same(shared, path.join(main, "data", "test"))).toBe(true);
  expect(isLink(path.join(worktree, "data", "test"))).toBe(true);
  // What is written through the link lands in the main checkout.
  writeFileSync(path.join(worktree, "data", "test", "copy.txt"), "real\n");
  expect(existsSync(path.join(main, "data", "test", "copy.txt"))).toBe(true);
  // A second time there is nothing to do.
  expect(shareTestData(worktree)).toBeNull();
});

test("a link whose end is gone is made again", () => {
  rmSync(path.join(main, "data"), { recursive: true, force: true });
  expect(existsSync(path.join(worktree, "data", "test"))).toBe(false);
  expect(shareTestData(worktree)).not.toBeNull();
  expect(existsSync(path.join(main, "data", "test"))).toBe(true);
  expect(isLink(path.join(worktree, "data", "test"))).toBe(true);
});

test("the main checkout and a folder outside git keep their own data/test", () => {
  expect(shareTestData(main)).toBeNull();
  expect(isLink(path.join(main, "data", "test"))).toBe(false);
  expect(shareTestData(alone)).toBeNull();
  expect(existsSync(path.join(alone, "data"))).toBe(false);
});

test("a worktree with a data/test of its own keeps it", () => {
  const own = path.join(base, "own");
  git(main, "worktree", "add", "-q", own, "-b", "own");
  mkdirSync(path.join(own, "data", "test"), { recursive: true });
  expect(shareTestData(own)).toBeNull();
  expect(isLink(path.join(own, "data", "test"))).toBe(false);
});

test("the port of the page is the one given, else the first free one", async () => {
  expect(givenPort({})).toBeNull();
  expect(givenPort({ PORT: "4321" })).toBe(4321);
  expect(givenPort({ KANTEI_DEV_PORT: "1500", PORT: "4321" })).toBe(1500);
  expect(() => givenPort({ PORT: "page" })).toThrow("not a port");

  const first = await freePort(14200);
  const server: Server = createServer();
  await new Promise<void>((done) => server.listen(first, "127.0.0.1", done));
  try {
    const next = await freePort(first);
    expect(next).toBeGreaterThan(first);
    expect(await freePort(next)).toBe(next);
  } finally {
    await new Promise((done) => server.close(done));
  }
});

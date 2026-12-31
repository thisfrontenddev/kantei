// What the test-data scripts share: where things are, and the promise not to
// write into the installed app's folder.

import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";

export const DATABASE = "companion.sqlite";

/** The root of this checkout. */
export const ROOT = resolve(import.meta.dir, "../..");

/**
 * `data/test` of this checkout; git ignores all of `data`. In a worktree it
 * leads to the main checkout's (see `shareTestData`).
 */
export const TEST_DATA = join(ROOT, "data", "test");

/**
 * Where the made-up seeds are written, `data/seeds/<name>`: a folder of this
 * checkout, never shared, so that two worktrees' test apps do not touch each
 * other's seed.
 */
export const SEEDS = join(ROOT, "data", "seeds");

/**
 * The main checkout of the repository that `root` is in: the folder that
 * holds git's common dir. For a worktree that is another folder; for the main
 * checkout it is `root` itself. Null outside git.
 */
export function mainCheckout(root: string = ROOT): string | null {
  const done = spawnSync("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], {
    cwd: root,
    encoding: "utf8",
  });
  if (done.status !== 0 || !done.stdout.trim()) return null;
  return dirname(resolve(done.stdout.trim()));
}

/**
 * In a worktree, make `data/test` lead to the main checkout's `data/test`, a
 * junction, so that every worktree uses the one copy of the real data instead
 * of making its own. Nothing is done in the main checkout, when `data/test`
 * is already there (a folder of its own, or the link), or outside git. A link
 * whose end is gone is made again. Returns one line about what was done, or
 * null when nothing was.
 */
export function shareTestData(root: string = ROOT): string | null {
  const main = mainCheckout(root);
  if (!main || real(main).toLowerCase() === real(root).toLowerCase()) return null;
  const own = join(root, "data", "test");
  const shared = join(main, "data", "test");
  if (existsSync(own)) return null;
  try {
    if (lstatSync(own).isSymbolicLink()) rmSync(own);
  } catch {
    // There is no link.
  }
  mkdirSync(shared, { recursive: true });
  mkdirSync(dirname(own), { recursive: true });
  symlinkSync(shared, own, "junction");
  return `data\\test leads to the copy of the real data in ${shared}`;
}

/** `%APPDATA%`, and where it usually is in case the variable says otherwise. */
const roaming = new Set([
  ...(process.env.APPDATA ? [process.env.APPDATA] : []),
  join(homedir(), "AppData", "Roaming"),
]);

/** The installed app's data folder, now and under the app's old name. */
export const INSTALLED = [...roaming].flatMap((base) =>
  ["dev.kantei.desktop", "dev.ntecompanion.desktop"].map((name) => join(base, name)),
);

/** Where a path really leads, links followed, even if its end does not exist yet. */
function real(path: string): string {
  if (existsSync(path)) return realpathSync.native(path);
  const parent = dirname(path);
  return parent === path ? path : join(real(parent), basename(path));
}

const inside = (path: string, folder: string) =>
  `${path.toLowerCase()}\\`.startsWith(`${folder.toLowerCase()}\\`);

/**
 * Throws when writing to `path` could touch the installed app's data, or
 * another folder in `also`.
 */
export function mustBeOurs(path: string, also: string[] = []): void {
  const target = real(resolve(path));
  if (target.startsWith("\\\\") && !/^\\\\\?\\[a-z]:/i.test(target)) {
    // The same folder can have another name through the network.
    throw new Error(`${path} is on the network. Nothing was written.`);
  }
  for (const folder of [...INSTALLED, ...also].map(real)) {
    if (inside(target, folder) || inside(folder, target)) {
      throw new Error(`${path} leads to the installed app's data. Nothing was written.`);
    }
  }
}

/** The value after `--name` on the command line. */
export function option(name: string): string | undefined {
  const at = process.argv.indexOf(`--${name}`);
  if (at < 0) return undefined;
  const value = process.argv[at + 1];
  if (!value || value.startsWith("--")) throw new Error(`--${name} needs a value`);
  return value;
}

/** Run a script's body; an error becomes one line and exit code 1. */
export async function run(body: () => void | Promise<void>): Promise<void> {
  try {
    await body();
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}

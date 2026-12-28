// What the test-data scripts share: where things are, and the promise not to
// write into the installed app's folder.

import { existsSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";

export const DATABASE = "companion.sqlite";

/** `data/test` of this checkout; git ignores all of `data`. */
export const TEST_DATA = resolve(import.meta.dir, "../../data/test");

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

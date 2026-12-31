// `bun run dev`: the desktop app with hot reload, on a port of its own, so
// that several worktrees can run at the same time. The page takes the first
// free port from 1420 (scripts/ports.ts) and Tauri is told the same one.
// What follows `--` goes to the app: `bun run dev -- --test-data <folder>`.

import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { isAbsolute, join, resolve } from "node:path";
import { devPort } from "./ports";

const ROOT = resolve(import.meta.dir, "..");

const port = await devPort();
// `bun run dev -- <args>` gives this script the arguments. Tauri gives what
// follows one `--` to cargo, and what follows a second one to the app, which
// it starts in apps/desktop/src-tauri: a path written from here is made
// absolute, so that it still leads there, also when the folder does not
// exist yet. The app's only words that are not flags are paths.
const forApp = process.argv
  .slice(2)
  .map((arg) => (isAbsolute(arg) || arg.startsWith("-") ? arg : resolve(arg)));
// Tauri merges this file into tauri.conf.json. A file, not a JSON argument:
// quotation marks do not survive every shell on Windows.
const config = join(ROOT, "target", "dev-url.json");
mkdirSync(join(ROOT, "target"), { recursive: true });
writeFileSync(config, JSON.stringify({ build: { devUrl: `http://localhost:${port}` } }));
console.log(`The page is on http://localhost:${port}`);

const done = spawnSync(
  "bun",
  [
    "run",
    "--cwd",
    join(ROOT, "apps/desktop"),
    "tauri",
    "dev",
    "--config",
    config,
    ...(forApp.length > 0 ? ["--", "--", ...forApp] : []),
  ],
  {
    cwd: ROOT,
    stdio: "inherit",
    env: { ...process.env, KANTEI_DEV_PORT: String(port) },
  },
);
process.exit(done.status ?? 1);

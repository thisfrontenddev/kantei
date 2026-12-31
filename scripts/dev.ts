// `bun run dev`: the desktop app with hot reload, on a port of its own, so
// that several worktrees can run at the same time. The page takes the first
// free port from 1420 (scripts/ports.ts) and Tauri is told the same one.

import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { devPort } from "./ports";

const ROOT = resolve(import.meta.dir, "..");

const port = await devPort();
// Tauri merges this file into tauri.conf.json. A file, not a JSON argument:
// quotation marks do not survive every shell on Windows.
const config = join(ROOT, "target", "dev-url.json");
mkdirSync(join(ROOT, "target"), { recursive: true });
writeFileSync(config, JSON.stringify({ build: { devUrl: `http://localhost:${port}` } }));
console.log(`The page is on http://localhost:${port}`);

const done = spawnSync(
  "bun",
  ["run", "--cwd", join(ROOT, "apps/desktop"), "tauri", "dev", "--config", config],
  {
    cwd: ROOT,
    stdio: "inherit",
    env: { ...process.env, KANTEI_DEV_PORT: String(port) },
  },
);
process.exit(done.status ?? 1);

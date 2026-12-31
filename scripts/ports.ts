// The port of the page in development, chosen so that several worktrees can
// run at the same time: the one given in the environment, else the first
// free one from 1420.
//
//   bun scripts/ports.ts 9333      prints the first free port from 9333
//
// `KANTEI_DEV_PORT` is what `scripts/dev.ts` tells Vite, so that Tauri and
// Vite agree. `PORT` is what a preview tool sets (`.claude/launch.json`).

import { createServer } from "node:net";

/** The first port tried when none is given; `devUrl` in tauri.conf.json names it too. */
export const DEV_PORT = 1420;

/** How many ports above the first one are tried. */
const TRIES = 100;

/** The port the environment asks for, or null. */
export function givenPort(env: NodeJS.ProcessEnv = process.env): number | null {
  for (const name of ["KANTEI_DEV_PORT", "PORT"]) {
    const value = env[name];
    if (!value) continue;
    const port = Number(value);
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      throw new Error(`${name}=${value} is not a port.`);
    }
    return port;
  }
  return null;
}

/** Whether something listens on `port` of `host`. */
function taken(port: number, host: string): Promise<boolean> {
  return new Promise((done) => {
    const server = createServer();
    server.once("error", (error: NodeJS.ErrnoException) => {
      done(error.code === "EADDRINUSE" || error.code === "EACCES");
    });
    server.once("listening", () => server.close(() => done(false)));
    server.listen(port, host);
  });
}

/** The first port from `from` that is free on both loopback addresses. */
export async function freePort(from = DEV_PORT): Promise<number> {
  for (let port = from; port < from + TRIES; port += 1) {
    if (!(await taken(port, "127.0.0.1")) && !(await taken(port, "::1"))) return port;
  }
  throw new Error(`No free port between ${from} and ${from + TRIES - 1}.`);
}

/** The port for the page: the given one, else the first free one. */
export async function devPort(env: NodeJS.ProcessEnv = process.env): Promise<number> {
  return givenPort(env) ?? freePort();
}

if (import.meta.main) {
  const from = process.argv[2] ? Number(process.argv[2]) : DEV_PORT;
  if (!Number.isInteger(from) || from < 1 || from > 65535) {
    console.error(`${process.argv[2]} is not a port.`);
    process.exit(1);
  }
  console.log(await freePort(from));
}

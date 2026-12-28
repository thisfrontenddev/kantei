import { Database } from "bun:sqlite";
import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { copy } from "./copy";
import { DATABASE, INSTALLED, mustBeOurs } from "./folders";

let root: string;
let from: string;
let to: string;
/** The pretend installed app's own connection, while it runs. */
let app: Database;

const listing = (folder: string) =>
  readdirSync(folder, { recursive: true })
    .map(String)
    .sort()
    .map((name) => {
      const file = join(folder, name);
      const { size, mtimeMs } = statSync(file);
      return statSync(file).isDirectory()
        ? name
        : [name, size, mtimeMs, Bun.hash(readFileSync(file))];
    });

function addFight(at: number, video: string | null, capture: string | null) {
  app.run(
    "INSERT INTO capture_session (id, started_at_us, ended_at_us, pcap_path) VALUES (?1, ?1, ?1, ?2)",
    [at, capture ?? join(from, "captures", `${at}.pcap`)],
  );
  app.run(
    "INSERT INTO fight (started_at_us, session_id, saved_at_us, summary, entries) VALUES (?1, ?1, ?1, ?2, '[]')",
    [at, JSON.stringify({ video, note: join(from, "recordings", "x") })],
  );
}

/** One value out of the copy. */
function read(sql: string): unknown {
  const database = new Database(join(to, DATABASE), { readonly: true });
  try {
    return database.query<{ v: unknown }, []>(sql).get()?.v;
  } finally {
    database.close(true);
  }
}

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "kantei-copy-"));
  // The last part of the name is also in the path of the copy.
  from = join(root, "in stalled", "test");
  to = join(root, "data", "test");
  mkdirSync(join(from, "captures"), { recursive: true });
  mkdirSync(join(from, "recordings"));
  app = new Database(join(from, DATABASE), { create: true });
  app.exec("PRAGMA journal_mode = WAL");
  app.exec(readFileSync(join(import.meta.dir, "schema-6.sql"), "utf8"));
  app.run("INSERT INTO setting VALUES ('auto_capture', '1'), ('record_fights', '1')");
  addFight(1, "fight-1.mp4", null);
  addFight(2, "fight-2.mkv", null);
  for (const name of ["1.pcap", "2.pcap"]) writeFileSync(join(from, "captures", name), name);
  for (const name of ["fight-1.mp4", "fight-2.mp4"]) {
    writeFileSync(join(from, "recordings", name), name);
  }
});

afterEach(() => {
  app.close(true);
  rmSync(root, { recursive: true, force: true });
});

test("copies what a running app wrote last, and writes nothing next to it", () => {
  const before = listing(from);
  // In another process, as it really is: SQLite shares its memory for one
  // database between all of a process's connections.
  const script = `import { copy } from ${JSON.stringify(join(import.meta.dir, "copy.ts"))};
    copy(${JSON.stringify({ from, to })});`;
  const made = Bun.spawnSync([process.execPath, "-e", script]);
  expect(made.stderr.toString()).toBe("");
  expect(listing(from)).toEqual(before);
  expect(read("SELECT count(*) AS v FROM fight")).toBe(2);
  expect(readdirSync(to)).toEqual([DATABASE]);
});

test("copies the database of a closed app without making files there", () => {
  app.close(true);
  const before = listing(from);
  copy({ from, to });
  expect(listing(from)).toEqual(before);
  expect(readdirSync(from)).not.toContain(`${DATABASE}-wal`);
  expect(read("SELECT count(*) AS v FROM fight")).toBe(2);
});

test("cuts the copy loose from the installed app", () => {
  copy({ from, to });
  expect(read("SELECT pcap_path AS v FROM capture_session WHERE id = 1")).toBe(
    join(to, "captures", "1.pcap"),
  );
  expect(read("SELECT summary ->> 'note' AS v FROM fight LIMIT 1")).toBe(
    join(to, "recordings", "x"),
  );
  expect(read("SELECT group_concat(value) AS v FROM setting")).toBe("0,0,0");
});

test("does not let through a path written in a way it cannot change", () => {
  copy({ from, to });
  for (const other of [from.toUpperCase(), from.replaceAll("\\", "/")]) {
    addFight(3, null, `${other}/captures/3.pcap`);
    expect(() => copy({ from, to })).toThrow("still names the installed app's folder");
    app.run("DELETE FROM fight WHERE started_at_us = 3");
    app.run("DELETE FROM capture_session WHERE id = 3");
  }
  // The copy made before is still there, and nothing else.
  expect(readdirSync(to)).toEqual([DATABASE]);
  expect(read("SELECT count(*) AS v FROM fight")).toBe(2);
});

test("brings the newest files, and leaves them when asked for none", () => {
  copy({ from, to, captures: 1, videos: 1 });
  expect(readdirSync(join(to, "captures"))).toEqual(["2.pcap"]);
  // Stored as .mkv, and made into an .mp4 since.
  expect(readdirSync(join(to, "recordings"))).toEqual(["fight-2.mp4"]);
  copy({ from, to });
  expect(readdirSync(join(to, "captures"))).toEqual(["2.pcap"]);
  expect(readdirSync(join(to, "recordings"))).toEqual(["fight-2.mp4"]);
});

test("keeps the old copy while a test app has it open", () => {
  copy({ from, to });
  const open = new Database(join(to, DATABASE));
  open.query("SELECT count(*) FROM fight").get();
  addFight(3, null, null);
  try {
    expect(() => copy({ from, to })).toThrow("has the old copy open");
  } finally {
    open.close();
  }
  expect(readdirSync(to)).toEqual([DATABASE]);
  expect(read("SELECT count(*) AS v FROM fight")).toBe(2);
});

test("refuses to write where it reads, also through a link", () => {
  const before = listing(from);
  expect(() => copy({ from, to: from, captures: 1 })).toThrow("Nothing was written");
  expect(() => copy({ from, to: join(from, "deeper") })).toThrow("Nothing was written");
  mkdirSync(join(root, "data"));
  symlinkSync(from, to, "junction");
  expect(() => copy({ from, to, captures: 1 })).toThrow("Nothing was written");
  rmSync(to, { recursive: true });
  mkdirSync(to);
  symlinkSync(join(from, "recordings"), join(to, "recordings"), "junction");
  expect(() => copy({ from, to, videos: 1 })).toThrow("Nothing was written");
  expect(listing(from)).toEqual(before);
  expect(existsSync(join(to, DATABASE))).toBe(false);
});

test("knows the installed app's folders, and network names of any folder", () => {
  for (const folder of INSTALLED) {
    expect(() => mustBeOurs(join(folder, "captures").toUpperCase())).toThrow("Nothing was written");
  }
  expect(() => mustBeOurs(`\\\\localhost\\${root.replace(":", "$")}`)).toThrow("on the network");
  expect(() => mustBeOurs(to)).not.toThrow();
});

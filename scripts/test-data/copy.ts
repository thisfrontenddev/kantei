// Copy the installed app's database to `data/test`, while the app runs.
// Started by `scripts/refresh-test-data.ps1`, which explains the options.
//
// Nothing is written to the source folder, not even SQLite's own helper
// files: the database is opened read-only, with its shared memory read-only
// too. SQLite makes the copy, so the newest fights are in it even while they
// are only in the "-wal" file.
//
// The copy is then cut loose from the installed app: paths that led into its
// folder lead into `data/test`, and automatic capture and recording are off.

import { constants, Database } from "bun:sqlite";
import { copyFileSync, existsSync, mkdirSync, renameSync, rmSync, statSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { DATABASE, INSTALLED, mustBeOurs, option, run, TEST_DATA } from "./folders";

const READ_ONLY = constants.SQLITE_OPEN_READONLY | constants.SQLITE_OPEN_URI;

function openSource(file: string): { source: Database; unchanged: () => boolean } {
  const wal = `${file}-wal`;
  const running = existsSync(wal);
  if (running && !existsSync(`${file}-shm`)) {
    throw new Error(
      "The installed database was not closed properly. Start Kantei once, then retry.",
    );
  }
  const look = () => {
    const { size, mtimeMs } = statSync(file);
    return `${size} ${mtimeMs} ${existsSync(wal)}`;
  };
  const before = look();
  // Without a "-wal" file nobody has the database open, and an ordinary
  // read-only connection would create one. `immutable` does not; it does not
  // notice the app starting meanwhile either, so that is checked afterwards.
  const how = running ? "readonly_shm=1" : "immutable=1";
  const path = encodeURI(file.replaceAll("\\", "/")).replaceAll("#", "%23").replaceAll("?", "%3f");
  const source = new Database(`file:///${path}?mode=ro&${how}`, READ_ONLY);
  return { source, unchanged: () => running || look() === before };
}

const quoted = (name: string) => `"${name.replaceAll('"', '""')}"`;

/** Every column that can hold text, whatever the schema version. */
function textColumns(database: Database): { table: string; column: string }[] {
  return database
    .query<{ table: string; column: string }, []>(
      `SELECT m.name AS "table", c.name AS "column"
       FROM sqlite_schema m JOIN pragma_table_info(m.name) c
       WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite_%' AND upper(c.type) IN ('TEXT', 'ANY', '')`,
    )
    .all();
}

/** Make every path into an installed folder lead into `target`. */
function movePaths(database: Database, from: string[], target: string): void {
  const asJson = (path: string) => JSON.stringify(path).slice(1, -1);
  for (const { table, column } of textColumns(database)) {
    const [t, c] = [quoted(table), quoted(column)];
    for (const folder of from) {
      for (const [old, now] of [
        [folder, target],
        [asJson(folder), asJson(target)],
      ] as const) {
        database.run(`UPDATE ${t} SET ${c} = replace(${c}, ?1, ?2) WHERE instr(${c}, ?1) > 0`, [
          old,
          now,
        ]);
      }
    }
    // Written in some other way (upper case, forward slashes): not known, so
    // not let through.
    for (const name of from.map((folder) => basename(folder).toLowerCase())) {
      const left = database
        .query<{ n: number }, [string]>(
          `SELECT count(*) AS n FROM ${t} WHERE instr(lower(${c}), ?1) > 0`,
        )
        .get(name);
      if (left?.n) {
        throw new Error(
          `${table}.${column} still names the installed app's folder ${left.n} times.`,
        );
      }
    }
  }
}

function switchOff(database: Database): void {
  const has = database.query("SELECT 1 FROM sqlite_schema WHERE name = 'setting'").get();
  if (!has)
    throw new Error("The database has no `setting` table: teach this script the new shape.");
  // The last one keeps every video.
  for (const key of ["auto_capture", "record_fights", "videos.keep_days"]) {
    database.run(
      "INSERT INTO setting (key, value) VALUES (?1, '0') ON CONFLICT (key) DO UPDATE SET value = '0'",
      [key],
    );
  }
}

/** Copy the files named, newest first, until `count` are there. */
function bring(names: string[], count: number, from: string, to: string): number {
  rmSync(to, { recursive: true, force: true });
  let copied = 0;
  for (const name of names) {
    if (copied >= count) break;
    const file = join(from, basename(name));
    if (!existsSync(file)) continue;
    mkdirSync(to, { recursive: true });
    copyFileSync(file, join(to, basename(name)));
    copied += 1;
  }
  return copied;
}

const count = (name: string) => {
  const value = Number(option(name) ?? 0);
  if (!Number.isInteger(value) || value < 0) throw new Error(`--${name} takes a whole number`);
  return value;
};

await run(() => {
  const from = resolve(option("source") ?? INSTALLED[0] ?? "");
  const target = TEST_DATA;
  const [captures, videos] = [count("captures"), count("videos")];
  const file = join(from, DATABASE);
  if (!existsSync(file)) throw new Error(`There is no database at ${file}.`);
  for (const path of ["", DATABASE, "captures", "recordings"]) mustBeOurs(join(target, path));
  mkdirSync(target, { recursive: true });

  const fresh = join(target, `${DATABASE}.new`);
  for (const suffix of ["", "-wal", "-shm", "-journal"]) rmSync(fresh + suffix, { force: true });
  const { source, unchanged } = openSource(file);
  try {
    source.run("VACUUM INTO ?1", [fresh]);
  } finally {
    source.close(true);
  }
  if (!unchanged()) {
    rmSync(fresh, { force: true });
    throw new Error("Kantei wrote to its database during the copy. Run this again.");
  }

  const copy = new Database(fresh, { readwrite: true });
  let names: { captures: string[]; videos: string[] };
  let found: Record<string, number | string | null>;
  try {
    copy.transaction(() => {
      movePaths(copy, [from, ...INSTALLED], target);
      switchOff(copy);
    })();
    const check = copy.query<{ integrity_check: string }, []>("PRAGMA integrity_check").get();
    if (check?.integrity_check !== "ok") throw new Error("The copy is damaged. Run this again.");
    const list = (sql: string) =>
      copy
        .query<{ name: string }, []>(sql)
        .all()
        .map((row) => row.name);
    names = {
      captures: captures
        ? list(
            `SELECT pcap_path AS name FROM capture_session
             WHERE ended_at_us IS NOT NULL
             ORDER BY id IN (SELECT session_id FROM fight) DESC, started_at_us DESC`,
          )
        : [],
      videos: videos
        ? list(
            `SELECT summary ->> 'video' AS name FROM fight
             WHERE summary ->> 'video' IS NOT NULL ORDER BY started_at_us DESC`,
          )
        : [],
    };
    const one = (sql: string) => copy.query<{ v: number }, []>(sql).get()?.v ?? null;
    const newest = one("SELECT max(started_at_us) AS v FROM fight");
    found = {
      schema: one("SELECT user_version AS v FROM pragma_user_version"),
      fights: one("SELECT count(*) AS v FROM fight"),
      newestFight: newest && new Date(newest / 1_000).toLocaleString("sv"),
      sessions: one("SELECT count(*) AS v FROM capture_session"),
      pulls: one("SELECT count(*) AS v FROM pull"),
    };
  } catch (error) {
    copy.close();
    rmSync(fresh, { force: true });
    throw error;
  }
  copy.close(true);

  const place = join(target, DATABASE);
  try {
    // First the database itself: this fails while a test app has it open,
    // and then the old copy is still whole.
    rmSync(place, { force: true });
  } catch {
    rmSync(fresh, { force: true });
    throw new Error("The test Kantei has the old copy open. Close it, then run this again.");
  }
  for (const suffix of ["-wal", "-shm"]) rmSync(place + suffix, { force: true });
  renameSync(fresh, place);

  const files = {
    captures: bring(names.captures, captures, join(from, "captures"), join(target, "captures")),
    videos: bring(names.videos, videos, join(from, "recordings"), join(target, "recordings")),
  };
  console.log(`Copied to ${place}`);
  console.log(
    `  ${found.fights} fights (newest ${found.newestFight ?? "none"}), ${found.sessions} sessions, ` +
      `${found.pulls} pulls, schema ${found.schema}; ${files.captures} captures, ${files.videos} videos`,
  );
});

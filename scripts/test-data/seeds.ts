// Write the made-up databases for the test app to `data/test/seeds/<name>`.
// Started by `scripts/start-test-app.ps1 -Seed <name>`.
//
// The fights are those of `SEEDS` in `apps/desktop/src/lib/mockFights.ts`, so
// the browser preview (`?seed=<name>`), the automatic tests and the test app
// show the same ones. Two seeds are about the database itself: `empty` has
// none, and `old` is what the very first build left behind, a database
// without fights next to the fight logs it wrote as files.

import { Database } from "bun:sqlite";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { FightDetail, FightEntry } from "../../apps/desktop/src/lib/types";
import { DATABASE, mustBeOurs, option, run, shareTestData, TEST_DATA } from "./folders";

type MockFights = typeof import("../../apps/desktop/src/lib/mockFights");
type MockPulls = typeof import("../../apps/desktop/src/lib/mockPulls");

const OLD = "old";
const HOUR_US = 3_600_000_000;

const DESKTOP = resolve(import.meta.dir, "../../apps/desktop");

/** The made-up data, loaded the way the page loads it: Vite is the page's. */
async function loadMocks() {
  const { createServer } = await import(Bun.resolveSync("vite", DESKTOP));
  const vite = await createServer({
    root: DESKTOP,
    server: { middlewareMode: true, watch: null, ws: false },
    appType: "custom",
    logLevel: "error",
  });
  try {
    const fights = (await vite.ssrLoadModule("/src/lib/mockFights.ts")) as MockFights;
    const pulls = (await vite.ssrLoadModule("/src/lib/mockPulls.ts")) as MockPulls;
    return { fights, pulls };
  } finally {
    await vite.close();
  }
}

/** The app stores a few fields the pages do not read. */
const stored = (entry: FightEntry) =>
  entry.kind === "skill" ? { part: 0, abilityId: 0, ...entry } : entry;

/** The first builds wrote no word about when the rate starts. */
const summary = (fight: FightDetail["fight"]) => {
  const { firstHitUs, pausedBeforeHitUs, ...rest } = fight;
  return firstHitUs === null && fight.damage > 0
    ? rest
    : { firstHitUs, pausedBeforeHitUs, ...rest };
};

const stamp = (us: number) =>
  new Date(us / 1_000).toISOString().slice(0, 19).replaceAll(/[-:]/g, "").replace("T", "-");

function addSessions(database: Database, folder: string, fights: FightDetail[]): Set<number> {
  const insert = database.prepare(
    `INSERT INTO capture_session (id, started_at_us, ended_at_us, pcap_path, packets, bytes)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)`,
  );
  const added = new Set<number>();
  for (const { sessionId, fight } of [...fights].reverse()) {
    if (sessionId === null || added.has(sessionId)) continue;
    added.add(sessionId);
    const start = fight.startedAtUs - 60_000_000;
    // The captures themselves are not made up: reading one fails, as it does
    // for a capture that was deleted.
    const capture = join(folder, "captures", `nte-${stamp(start)}.pcap`);
    insert.run(sessionId, start, start + HOUR_US / 2, capture, 54_321, 12_345_678);
  }
  return added;
}

function writeDatabase(
  folder: string,
  fights: FightDetail[],
  pulls: ReturnType<MockPulls["createMockPullReport"]>,
) {
  const database = new Database(join(folder, DATABASE), { create: true });
  database.exec(readFileSync(join(import.meta.dir, "schema-6.sql"), "utf8"));
  database.transaction(() => {
    addSessions(database, folder, fights);
    database.run("UPDATE capture_session SET pulls_imported = 1");
    const insert = database.prepare(
      `INSERT INTO fight (id, started_at_us, ended_at_us, session_id, saved_at_us, summary, entries, locked)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)`,
    );
    for (const { id, sessionId, fight, entries, locked } of fights) {
      const saved = (fight.endedAtUs ?? fight.startedAtUs) + 2_000_000;
      insert.run(
        id,
        fight.startedAtUs,
        fight.endedAtUs,
        sessionId,
        saved,
        JSON.stringify(summary(fight)),
        JSON.stringify(entries.map(stored)),
        Number(locked),
      );
    }
    const pull = database.prepare(
      `INSERT INTO pull (selector, pos, ticks, roll, reward, items, pool, banner, gap_before)
       VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, ?7, 0)`,
    );
    // .NET ticks: tenths of a microsecond since the year 1.
    const ticks = (us: number) => BigInt(us) * 10n + 621_355_968_000_000_000n;
    [...pulls.history.entries].reverse().forEach((entry, pos) => {
      pull.run(
        entry.selector,
        pos,
        ticks(entry.timeUs),
        entry.roll,
        entry.quantity ? `${entry.reward},${entry.quantity}` : entry.reward,
        entry.pool,
        entry.banner,
      );
    });
    for (const { selector, syncedAtUs, inGamePages, inGamePagesAtUs } of pulls.history.summaries) {
      database.run("INSERT INTO pull_sync VALUES (?1, ?2, ?3, ?4)", [
        selector,
        syncedAtUs,
        inGamePages,
        inGamePagesAtUs,
      ]);
    }
  })();
  database.close();
}

/** What the first build left: sessions, and each fight as a file. */
function writeOld(folder: string, fights: FightDetail[]) {
  const database = new Database(join(folder, DATABASE), { create: true });
  database.exec(
    `CREATE TABLE capture_session (
         id            INTEGER PRIMARY KEY,
         started_at_us INTEGER NOT NULL,
         ended_at_us   INTEGER,
         pcap_path     TEXT    NOT NULL,
         packets       INTEGER NOT NULL DEFAULT 0,
         bytes         INTEGER NOT NULL DEFAULT 0,
         note          TEXT
     ) STRICT;
     CREATE INDEX capture_session_started ON capture_session (started_at_us DESC);
     PRAGMA user_version = 1;`,
  );
  addSessions(database, folder, fights);
  database.close();
  const recordings = join(folder, "recordings");
  mkdirSync(recordings, { recursive: true });
  for (const { fight, entries } of fights) {
    const { enemies: _, video: __, ...log } = summary(fight);
    const lines = entries.map((entry) => {
      if (entry.kind === "skill") {
        // `animation` is what `abilityId` was called then.
        const { ability: _ability, abilityId, ...skill } = entry;
        return { ...skill, animation: abilityId };
      }
      if (entry.kind !== "hit") return entry;
      const { dealtBy: _dealtBy, effect: _effect, ...hit } = entry;
      return hit;
    });
    writeFileSync(
      join(recordings, `fight-${stamp(fight.startedAtUs)}.log.json`),
      JSON.stringify({ ...log, entries: lines }),
    );
  }
}

await run(async () => {
  const { fights: mock, pulls } = await loadMocks();
  const all = [...Object.keys(mock.SEEDS), OLD];
  const asked = option("seed");
  if (asked && !all.includes(asked)) {
    throw new Error(`There is no seed "${asked}". There are: ${all.join(", ")}.`);
  }
  const now = Date.now() * 1_000;
  // In a worktree `data/test` is the main checkout's: the seeds go there too.
  shareTestData();
  for (const name of asked ? [asked] : all) {
    const folder = join(TEST_DATA, "seeds", name);
    mustBeOurs(folder);
    try {
      // The page's own processes end a moment after a test app was closed.
      rmSync(folder, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
    } catch {
      throw new Error(
        `The test Kantei has the seed "${name}" open. Close it, then run this again.`,
      );
    }
    mkdirSync(folder, { recursive: true });
    if (name === OLD) writeOld(folder, mock.seedFights("gaps", now));
    else if (mock.isSeed(name) && name !== "empty") {
      const report = name === "mixed" ? pulls.createMockPullReport() : pulls.emptyPullReport();
      writeDatabase(folder, mock.seedFights(name, now), report);
    }
    console.log(folder);
  }
});

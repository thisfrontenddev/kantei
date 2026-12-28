import { describe, expect, it } from "vitest";
import {
  attackRows,
  breakMoments,
  breakText,
  characterRolls,
  critText,
  damageOverTime,
  dayLabel,
  enemyRows,
  hiddenSpans,
  keepDaysName,
  lineAt,
  mainEnemy,
  percent,
  playerHits,
  rate,
  rateAmount,
  rereadAllText,
  rereadText,
  shownText,
  timelineLines,
  timeTicks,
  videoFate,
} from "./fights";
import { createMockFights } from "./mockFights";
import type { FightEntry, FightHit, FightSummary } from "./types";

const SECOND = 1_000_000;
const START = 1_000 * SECOND;

function hit(at: number, overrides: Partial<FightHit> = {}): FightHit & { atUs: number } {
  return {
    atUs: START + at * SECOND,
    kind: "hit",
    attacker: "Zankou",
    target: "Sample Boss",
    damage: 100,
    effect: null,
    dealtBy: "Wildfire",
    after: "Melee1",
    defeated: false,
    byPlayer: true,
    ...overrides,
  };
}

const shows = (at: number, shown: boolean): FightEntry => ({
  atUs: START + at * SECOND,
  kind: "interface",
  shown,
});

function fight(overrides: Partial<FightSummary> = {}): FightSummary {
  return {
    index: 1,
    startedAtUs: START,
    endedAtUs: START + 20 * SECOND,
    hits: 0,
    damage: 0,
    dealt: [],
    place: null,
    dropped: 0,
    enemies: [],
    ...overrides,
  };
}

describe("a fight's rate", () => {
  it("is the meter's, for the team and for one character", () => {
    const one = fight({ damage: 40_000, pausedUs: 4 * SECOND, ...{ firstHitUs: START } });
    expect(rate(one)).toBe(2_500);
    expect(rate(one, 8_000)).toBe(500);
  });

  it("is none without damage", () => {
    expect(rate(fight())).toBeNull();
    expect(rateAmount(rate(fight()))).toBe("–");
  });
});

describe("a fight's video", () => {
  const DAY = 24 * 3_600 * SECOND;
  it("says when the clean-up will delete it, or that it will not", () => {
    const fate = (locked: boolean, left: number | null) =>
      videoFate({ locked, videoKeptUntilUs: left === null ? null : START + left }, START);
    expect(fate(true, 6 * DAY)).toBe("Its video is kept");
    expect(fate(false, null)).toBe("Videos are kept for good");
    expect(fate(false, 6.9 * DAY)).toBe("Its video is deleted in 6 days");
    expect(fate(false, 1.5 * DAY)).toBe("Its video is deleted in 1 day");
    expect(fate(false, 5.5 * 3_600 * SECOND)).toBe("Its video is deleted in 5 hours");
    expect(fate(false, 1_800 * SECOND)).toBe("Its video is deleted within the hour");
    expect(fate(false, -DAY)).toBe("Its video is deleted within the hour");
  });

  it("says what Show in Explorer made", () => {
    const copy = { small: "fight-1-small.mp4", smallBytes: 9_240_000, made: true, problem: null };
    expect(shownText(copy)).toBe("Made a small copy to send, 8.8 MB: fight-1-small.mp4.");
    expect(shownText({ ...copy, made: false })).toBe(
      "The small copy to send is fight-1-small.mp4, 8.8 MB.",
    );
    expect(
      shownText({
        small: null,
        smallBytes: 0,
        made: false,
        problem: "ffmpeg was not found on PATH",
      }),
    ).toBe("No small copy to send was made: ffmpeg was not found on PATH.");
  });

  it("names the choices for keeping videos", () => {
    expect([1, 7, null].map(keepDaysName)).toEqual(["After 1 day", "After 7 days", "Never"]);
  });
});

describe("damage by attack and by enemy", () => {
  const hits = [
    hit(0, { damage: 100 }),
    hit(1, { damage: 300 }),
    hit(2, { damage: 500, attacker: "Nitsa", target: "Sample Boss 2", defeated: true }),
    hit(3, { damage: 50, dealtBy: null, after: "Branch1" }),
    hit(4, { damage: 10, dealtBy: null, after: null }),
  ];

  it("keeps the same attack of two characters apart", () => {
    expect(attackRows(hits).map((row) => [row.attacker, row.attack, row.damage])).toEqual([
      ["Nitsa", "Wildfire", 500],
      ["Zankou", "Wildfire", 400],
      ["Zankou", "Branch1", 50],
      ["Zankou", "Unknown attack", 10],
    ]);
    expect(attackRows(hits)[1]).toMatchObject({ hits: 2, average: 200, biggest: 300 });
  });

  it("counts critical hits among those that rolled, and what the Break bar lost", () => {
    const bar = { hits: 1, max: 70, emptied: false };
    const rolled = [
      hit(0, { critical: true, breakBar: { ...bar, taken: 0.9, left: 69.1 } }),
      hit(1, { critical: false, breakBar: { ...bar, taken: 0.9, left: 68.2 } }),
      hit(2, { critical: true }),
      // Break damage does not roll, and a hit read before does not say.
      hit(3, { dealtBy: "Break damage" }),
      hit(4, { attacker: "Nitsa", breakBar: { ...bar, taken: 68.2, left: 0, emptied: true } }),
    ];
    const [wildfire] = attackRows(rolled).filter((row) => row.attacker === "Zankou");
    expect(wildfire).toMatchObject({ hits: 3, rolled: 3, critical: 2, emptied: 0 });
    expect(wildfire?.breakTaken).toBeCloseTo(1.8);
    expect(critText(wildfire ?? { rolled: 0, critical: 0 })).toBe("67%");
    expect(critText({ rolled: 0, critical: 0 })).toBe("–");
    expect(characterRolls(rolled).get("Zankou")).toEqual({ rolled: 3, critical: 2 });
    expect(characterRolls(rolled).get("Nitsa")).toEqual({ rolled: 0, critical: 0 });
    const [boss] = enemyRows(rolled);
    expect(boss).toMatchObject({ rolled: 3, critical: 2, emptied: 1 });
    expect(boss?.breakTaken).toBeCloseTo(70);
  });

  it("says what a hit did to the Break bar, and when a bar was emptied", () => {
    const bar = { hits: 1, max: 70, emptied: false };
    expect(breakText({ ...bar, taken: 0.9, left: 68.18 })).toBe("Break -0.9 to 68.2 of 70");
    expect(breakText({ ...bar, hits: 3, taken: 2.7, left: 5.25, max: null })).toBe(
      "Break -2.7 (with 2 more) to 5.25",
    );
    expect(breakText({ ...bar, taken: null, left: 40 })).toBe("Break to 40 of 70");
    expect(breakText({ ...bar, taken: 65.485, left: 0, emptied: true })).toBe(
      "Break -65.5, bar emptied: Broken",
    );
    const fight = { startedAtUs: START } as FightSummary;
    expect(
      breakMoments(fight, [
        hit(1),
        hit(2, { breakBar: { ...bar, taken: 1, left: 0, emptied: true } }),
        hit(3, { breakBar: { ...bar, taken: 1, left: 69 } }),
      ]),
    ).toEqual([{ atUs: 2 * SECOND, target: "Sample Boss" }]);
  });

  it("lists each enemy with what hit it and whether it was defeated", () => {
    const rows = enemyRows(hits);
    expect(rows.map((row) => [row.name, row.damage, row.hits, row.defeated])).toEqual([
      ["Sample Boss 2", 500, 1, true],
      ["Sample Boss", 460, 4, false],
    ]);
    expect(rows[1]?.attacks.map((row) => row.damage)).toEqual([400, 50, 10]);
  });

  it("leaves out what enemies dealt", () => {
    const entries: FightEntry[] = [
      hit(0),
      hit(1, { byPlayer: false }),
      { atUs: START, kind: "input", key: "E", action: "Skill", heldUs: null },
    ];
    expect(playerHits(entries)).toHaveLength(1);
    expect(timelineLines(entries, "hit")).toHaveLength(2);
    expect(timelineLines(entries, "all")).toHaveLength(3);
  });

  it("writes small shares as less than one percent", () => {
    expect(percent(1, 1_000)).toBe("<1%");
    expect(percent(425, 1_000)).toBe("43%");
    expect(percent(0, 0)).toBe("0%");
  });
});

describe("damage over time", () => {
  it("counts every hit once, also those outside the fight's own times", () => {
    const hits = [
      hit(-0.5, { damage: 1 }),
      hit(0, { damage: 10 }),
      hit(0.4, { damage: 20, attacker: "Nitsa" }),
      hit(20.3, { damage: 40 }),
    ];
    const { bucketUs, columns } = damageOverTime(fight(), hits, ["Zankou", "Nitsa"]);
    expect(bucketUs).toBe(SECOND / 2);
    expect(columns).toHaveLength(41);
    expect(columns[0]).toMatchObject({ damage: [11, 20], total: 31 });
    expect(columns.at(-1)).toMatchObject({ damage: [40, 0], total: 40 });
    expect(columns.reduce((sum, column) => sum + column.total, 0)).toBe(71);
  });

  it("uses wider columns for a longer fight, and at most sixty", () => {
    for (const [seconds, width] of [
      [3.5, 0.25],
      [60, 1],
      [302.6, 10],
      [40_000, 667],
    ] as const) {
      const long = fight({ endedAtUs: START + seconds * SECOND });
      const { bucketUs, columns } = damageOverTime(long, [], []);
      expect(bucketUs).toBe(width * SECOND);
      expect(columns.length).toBeLessThanOrEqual(60);
    }
  });

  it("puts the axis' times at round steps", () => {
    expect(timeTicks(20 * SECOND).map((at) => at / SECOND)).toEqual([0, 5, 10, 15, 20]);
    expect(timeTicks(300 * SECOND)).toHaveLength(6);
  });
});

describe("when the interface was hidden", () => {
  it("pairs each hide with its return, within the fight", () => {
    const entries = [shows(3, false), shows(5, true), shows(18, false), shows(23, true)];
    expect(hiddenSpans(fight(), entries)).toEqual([
      { fromUs: 3 * SECOND, toUs: 5 * SECOND },
      { fromUs: 18 * SECOND, toUs: 20 * SECOND },
    ]);
  });

  it("knows a hide that was on when the fight started", () => {
    expect(hiddenSpans(fight(), [shows(2, true)])).toEqual([{ fromUs: 0, toUs: 2 * SECOND }]);
    expect(hiddenSpans(fight({ pausedUs: 20 * SECOND }), [])).toEqual([
      { fromUs: 0, toUs: 20 * SECOND },
    ]);
    expect(hiddenSpans(fight(), [])).toEqual([]);
  });
});

describe("the list of fights", () => {
  it("names the day in local time", () => {
    const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime() * 1_000;
    expect(dayLabel(at(27, 1), at(27, 23))).toBe("Today");
    expect(dayLabel(at(26, 23), at(27, 1))).toBe("Yesterday");
    expect(dayLabel(at(24, 12), at(27, 1))).toContain("24 December 2026");
  });

  it("names the enemy that took the most, and counts the others", () => {
    const enemy = { damage: 5, hits: 1, defeated: false };
    const enemies = [
      { name: "Sample Boss", ...enemy },
      { name: "Sample Add", ...enemy },
    ];
    expect(mainEnemy(fight({ enemies }))).toEqual({ name: "Sample Boss", others: 1 });
    expect(mainEnemy(fight())).toBeNull();
  });
});

describe("the timeline", () => {
  it("finds the line at a time, or the last one", () => {
    const lines = [hit(0), hit(1), hit(4)];
    expect(lineAt(lines, START + 2 * SECOND)).toBe(2);
    expect(lineAt(lines, START + 9 * SECOND)).toBe(2);
    expect(lineAt([], START)).toBe(0);
  });
});

describe("reading again", () => {
  const read = { startedAtUs: 0, hitsBefore: 76, hitsAfter: 76, damageBefore: 9, damageAfter: 9 };
  const report = {
    read: [
      { id: 1, ...read },
      { id: 2, ...read, hitsAfter: 96, damageAfter: 1_200 },
    ],
    failed: [{ id: 3, startedAtUs: 0, reason: "its capture does not hold the fight" }],
  };

  it("says what changed, or why nothing was done", () => {
    expect(rereadText(report, 1)).toContain("the same hits and damage");
    expect(rereadText(report, 2)).toBe(
      "Read again: 96 hits and 1,200 damage, before 76 hits and 9.",
    );
    expect(rereadText(report, 3)).toBe("Not read again: its capture does not hold the fight.");
    expect(rereadText(report, 4)).toBeNull();
    expect(rereadAllText(report)).toBe(
      "2 fights read again, 1 with other figures than before. 1 left as they were.",
    );
  });
});

describe("the preview's fights", () => {
  it("add up like the app's", async () => {
    const mock = createMockFights(Date.UTC(2026, 11, 27) * 1_000);
    const list = await mock.fights(200, null);
    expect(list?.fights.length).toBe(list?.total);
    for (const { id, fight: summary } of list?.fights ?? []) {
      const hits = playerHits((await mock.fight(id)).entries);
      const total = hits.reduce((sum, one) => sum + one.damage, 0);
      expect([hits.length, total]).toEqual([summary.hits, summary.damage]);
      expect(enemyRows(hits).map((row) => [row.name, row.damage, row.defeated])).toEqual(
        summary.enemies.map((enemy) => [enemy.name, enemy.damage, enemy.defeated]),
      );
    }
    expect(await mock.fights(200, list?.revision ?? null)).toBeNull();
  });
});

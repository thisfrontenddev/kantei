import { describe, expect, it } from "vitest";
import {
  attackRows,
  breakText,
  callText,
  critCount,
  critText,
  damageTaken,
  dayLabel,
  enemyRows,
  fightName,
  fightsLike,
  hiddenSpans,
  keepDaysName,
  lacksText,
  lineAt,
  moment,
  outcome,
  percent,
  playerHits,
  rate,
  rereadAllText,
  rereadText,
  shownText,
  timelineLines,
  timeTicks,
  unreadableText,
  verdict,
  videoFate,
  whenText,
} from "./fights";
import { createMockFights, SEEDS, type SeedName } from "./mockFights";
import type { FightEntry, FightHit, FightSummary, StoredFight } from "./types";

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
    pausedUs: 0,
    pausedSinceUs: null,
    firstHitUs: null,
    pausedBeforeHitUs: 0,
    lastHitUs: null,
    pausedAfterHitUs: 0,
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

  it("stops at the last hit, not at the fight's end", () => {
    // 40,000 in the 2 s between the hits; the fight ends 18 s later.
    const short = fight({ damage: 40_000, firstHitUs: START, lastHitUs: START + 2 * SECOND });
    expect(rate(short)).toBe(20_000);
    expect(rate(short, 8_000)).toBe(4_000);
  });

  it("is none without damage", () => {
    expect(rate(fight())).toBeNull();
  });

  it("is none when the end was never seen", () => {
    expect(rate(fight({ damage: 40_000, firstHitUs: START, endedAtUs: null }))).toBeNull();
  });
});

describe("fights that cannot be read", () => {
  it("are counted in one line, and not mentioned when there are none", () => {
    expect(unreadableText(0, 0)).toBeNull();
    expect(unreadableText(1, 0)).toBe(
      "1 stored fight cannot be read and is not in this list. It is kept as it is.",
    );
    expect(unreadableText(12, 0)).toContain("12 stored fights cannot be read");
  });

  it("say that videos are kept for a locked one", () => {
    expect(unreadableText(1, 1)).toContain("old videos that could be its are not deleted");
    expect(unreadableText(3, 1)).toContain("belong to a locked one are not deleted");
  });
});

describe("what an old record lacks", () => {
  it("is said, with what can be done about it", () => {
    expect(lacksText([hit(1), hit(2)], true)).toBe(
      'This fight\'s record has no critical hits, Break data, abilities or elements. If an older version stored it, "Read again" can add them.',
    );
    expect(lacksText([hit(1), hit(2, { critical: false })], false)).toBe(
      "This fight's record has no ability or element of its hits. Its capture is not there any more, so they cannot be added.",
    );
  });

  it("is nothing for a new record, one without rolled hits too", () => {
    expect(lacksText([hit(1), hit(2, { ability: "GA_Sample" })], true)).toBeNull();
    expect(lacksText([hit(1, { element: 0 })], true)).toBeNull();
  });

  it("is nothing without a hit by the player's characters", () => {
    expect(lacksText([shows(1, true), hit(2, { byPlayer: false })], true)).toBeNull();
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

  it("leaves out the buffs the game does not name", () => {
    const buff = (id: number, name: string | null): FightEntry => ({
      atUs: START,
      kind: "buff",
      part: 9,
      character: "Zankou",
      id,
      class: "Buff_Sample",
      name,
      durationUs: null,
      stacks: null,
      endedUs: null,
    });
    const entries = [hit(0), buff(1, "Ember Edge"), buff(2, null)];
    expect(timelineLines(entries, "all")).toHaveLength(2);
    expect(timelineLines(entries, "buff")).toHaveLength(1);
  });

  it("writes small shares as less than one percent", () => {
    expect(percent(1, 1_000)).toBe("<1%");
    expect(percent(425, 1_000)).toBe("43%");
    expect(percent(0, 0)).toBe("0%");
  });
});

describe("the map's axis", () => {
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

  const enemy = (name: string, defeated = true) => ({ name, damage: 5, hits: 1, defeated });
  const bird = { kind: "instance" as const, id: "1", name: "Bird Nest", category: null, level: 3 };

  it("calls a fight by its one enemy, or by where its many were", () => {
    expect(fightName(fight())).toBe("No damage dealt");
    expect(fightName(fight({ enemies: [enemy("Bird")] }))).toBe("Bird");
    const two = { enemies: [enemy("Bird"), enemy("Bird 2", false)] };
    expect(fightName(fight(two))).toBe("2 enemies");
    expect(fightName(fight({ ...two, place: bird }))).toBe("Bird Nest");
  });

  it("says how a fight went", () => {
    expect(outcome(fight(), "8.0s")).toBe("No damage dealt in 8.0s");
    expect(outcome(fight({ enemies: [enemy("Bird")] }), "20s")).toBe("Bird defeated in 20s");
    expect(outcome(fight({ enemies: [enemy("Bird", false)], endedAtUs: null }), "20s")).toBe(
      "Bird not defeated, end not seen",
    );
    const enemies = [enemy("Bird"), enemy("Bird 2", false)];
    expect(outcome(fight({ enemies }), "20s")).toBe("1 of 2 enemies defeated in 20s");
    expect(outcome(fight({ enemies: enemies.slice(0, 1).concat(enemy("Cone")) }), "20s")).toBe(
      "Both enemies defeated in 20s",
    );
  });

  it("compares a fight only with others like it, best first", () => {
    const stored = [
      { id: 1, fight: fight({ damage: 100, firstHitUs: START, enemies: [enemy("Bird")] }) },
      { id: 2, fight: fight({ damage: 300, firstHitUs: START, enemies: [enemy("Bird")] }) },
      { id: 3, fight: fight({ damage: 900, firstHitUs: START, enemies: [enemy("Cone")] }) },
      { id: 4, fight: fight({ damage: 200, firstHitUs: START, enemies: [enemy("Bird")] }) },
      { id: 5, fight: fight({ enemies: [enemy("Bird")] }) },
    ] as StoredFight[];
    const own = stored[3]?.fight ?? fight();
    const others = fightsLike(own, 4, stored);
    expect(others.map((one) => one.id)).toEqual([2, 1]);
    expect(verdict(rate(own), others)).toBe("33% below your best of 3 fights like this one");
    expect(verdict(rate(own), others.slice(1))).toBe(
      "Your best of 2 fights like this one, 100% above the next best",
    );
    expect(verdict(rate(own), [])).toBe("Your first stored fight like this one");
    expect(verdict(null, others)).toBeNull();
  });

  it("writes moments and days short", () => {
    expect([moment(31_449_000), moment(59_960_000), moment(0)]).toEqual([
      "0:31.4",
      "1:00.0",
      "0:00.0",
    ]);
    const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime() * 1_000;
    expect(whenText(at(28, 8), at(28, 9))).toBe("Today 08:00");
    expect(whenText(at(25, 21), at(28, 9))).toBe("25 Dec 21:00");
  });

  it("counts critical hits instead of a share when there were few", () => {
    expect(critCount({ rolled: 6, critical: 5 })).toBe("5 of 6");
    expect(critCount({ rolled: 40, critical: 10 })).toBe("25%");
    expect(critCount({ rolled: 0, critical: 0 })).toBe("–");
  });

  it("adds up what the team took, not what others did", () => {
    const entries = [
      hit(0),
      hit(1, { byPlayer: false, attacker: "Bird", target: "Zankou", damage: 7 }),
      hit(2, { byPlayer: false, attacker: "Bird", target: "Someone", damage: 9 }),
    ];
    expect(damageTaken(entries, ["Zankou"])).toEqual({ damage: 7, hits: 1 });
  });
});

describe("the timeline", () => {
  it("says what a skill call did instead of its section", () => {
    expect(
      ["Melee2", "Branch1", "Skill1", "UltraSkill", "QTE", "Appear", "Odd"].map(callText),
    ).toEqual([
      "used basic attack (2)",
      "used held basic attack (1)",
      "used skill (1)",
      "used ultimate",
      "came in with the Support Skill",
      "came in",
      "started Odd",
    ]);
  });

  it("finds the line at a time, or the last one", () => {
    const lines = [hit(0), hit(1), hit(4)];
    expect(lineAt(lines, START + 2 * SECOND)).toBe(2);
    expect(lineAt(lines, START + 9 * SECOND)).toBe(2);
    expect(lineAt([], START)).toBe(0);
  });
});

describe("reading again", () => {
  const read = {
    startedAtUs: 0,
    hitsBefore: 76,
    hitsAfter: 76,
    damageBefore: 9,
    damageAfter: 9,
    kept: 0,
  };
  const report = {
    read: [
      { id: 1, ...read },
      { id: 2, ...read, hitsAfter: 96, damageAfter: 1_200 },
    ],
    failed: [{ id: 3, startedAtUs: 0, reason: "its capture does not hold the fight" }],
  };

  it("says what changed, or why nothing was done", () => {
    expect(rereadText(report, 1)).toBe(
      "Read again: the same hits and damage as before. Names may have changed.",
    );
    expect(rereadText(report, 2)).toBe(
      "Read again: 96 hits and 1,200 damage, before 76 hits and 9.",
    );
    expect(rereadText(report, 3)).toBe("Not read again: its capture does not hold the fight.");
    expect(rereadText(report, 4)).toBeNull();
    expect(rereadAllText(report)).toBe(
      "2 fights read again, 1 with other figures than before. 1 left as they were.",
    );
  });

  it("says when hits kept stored data the capture no longer gives", () => {
    const kept = {
      read: [
        { id: 1, ...read, kept: 1 },
        { id: 2, ...read, kept: 5 },
      ],
      failed: [],
    };
    expect(rereadText(kept, 1)).toBe(
      "Read again: the same hits and damage as before. Names may have changed. 1 hit kept stored critical, Break, ability or element data that the capture no longer gives.",
    );
    expect(rereadAllText(kept)).toBe(
      "2 fights read again, 0 with other figures than before. 2 kept stored hit data that the capture no longer gives.",
    );
  });
});

describe("the preview's fights", () => {
  it.each(Object.keys(SEEDS) as SeedName[])("add up like the app's: %s", async (seed) => {
    const mock = createMockFights(Date.UTC(2026, 11, 27) * 1_000, 0, seed);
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

  it("show what each set is for", async () => {
    const summaries = async (seed: SeedName) => {
      const list = await createMockFights(Date.UTC(2026, 11, 27) * 1_000, 0, seed).fights(99, null);
      return list?.fights.map((one) => one.fight) ?? [];
    };
    expect(await summaries("empty")).toEqual([]);
    expect((await summaries("quiet")).every((fight) => fight.damage === 0)).toBe(true);
    const [short] = await summaries("short");
    expect(short?.damage).toBeGreaterThan(0);
    const [long] = await summaries("long");
    expect(long?.hits).toBeGreaterThan(1_000);
    const [crowd] = await summaries("crowd");
    expect(crowd?.enemies.length).toBeGreaterThan(40);
    expect((await summaries("gaps")).some((fight) => fight.endedAtUs === null)).toBe(true);
  });
});

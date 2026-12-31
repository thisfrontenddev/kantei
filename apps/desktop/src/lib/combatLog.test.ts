import { describe, expect, it } from "vitest";
import {
  ACTION_LINES,
  actionLine,
  actionLines,
  activeUs,
  amount,
  breakLine,
  clock,
  earlierLine,
  lastedUs,
  meterRows,
  perSecond,
  rateText,
} from "./combatLog";
import type { ActionView, FightView } from "./types";

const SECOND = 1_000_000;

function fight(overrides: Partial<FightView> = {}): FightView {
  return {
    index: 3,
    startedAtUs: 10 * SECOND,
    endedAtUs: null,
    hits: 41,
    damage: 412_300,
    dealt: [
      { name: "Zankou", damage: 102_300, hits: 30, rolled: 0, critical: 0 },
      { name: "Nitsa", damage: 310_000, hits: 11, rolled: 0, critical: 0 },
    ],
    breakBar: null,
    breaks: 0,
    pausedUs: 0,
    pausedSinceUs: null,
    firstHitUs: null,
    pausedBeforeHitUs: 0,
    lastHitUs: null,
    pausedAfterHitUs: 0,
    actions: [],
    ...overrides,
  };
}

describe("figures", () => {
  it("writes damage like the game and time as minutes and seconds", () => {
    expect(amount(128_678.4)).toBe("128,678");
    expect(clock(12.9 * SECOND)).toBe("0:12");
    expect(clock(185 * SECOND)).toBe("3:05");
    expect(clock(-4 * SECOND)).toBe("0:00");
  });
});

describe("a fight's length and rate", () => {
  it("counts a running fight to now and an ended one to its end", () => {
    expect(lastedUs(fight(), 22.4 * SECOND)).toBe(12.4 * SECOND);
    expect(lastedUs(fight({ endedAtUs: 15 * SECOND }), 99 * SECOND)).toBe(5 * SECOND);
  });

  it("gives damage per second, and no wild rate in the first second", () => {
    expect(perSecond(fight({ endedAtUs: 20 * SECOND, damage: 412_300 }), 0)).toBe(41_230);
    expect(perSecond(fight({ damage: 2_179 }), 10.1 * SECOND)).toBe(2_179);
  });

  it("leaves the time the game hid its interface out of the rate", () => {
    // Ten seconds, four of them in cinematics.
    const ended = fight({ endedAtUs: 20 * SECOND, damage: 60_000, pausedUs: 4 * SECOND });
    expect(activeUs(ended, 0)).toBe(6 * SECOND);
    expect(perSecond(ended, 0)).toBe(10_000);
    // The timer still counts the whole fight.
    expect(lastedUs(ended, 0)).toBe(10 * SECOND);
    // A cinematic is playing: the rate holds still while it does.
    const hidden = fight({ damage: 30_000, pausedUs: SECOND, pausedSinceUs: 14 * SECOND });
    expect(perSecond(hidden, 15 * SECOND)).toBe(10_000);
    expect(perSecond(hidden, 17 * SECOND)).toBe(10_000);
    // A fight that was all cinematic does not divide by nothing.
    expect(perSecond(fight({ damage: 500, pausedSinceUs: 10 * SECOND }), 13 * SECOND)).toBe(500);
  });
});

describe("the clock of the rate", () => {
  it("starts at the first hit, however long the fight was on by then", () => {
    const late = fight({ endedAtUs: 32 * SECOND, damage: 60_000, firstHitUs: 30 * SECOND });
    expect(activeUs(late, 0)).toBe(2 * SECOND);
    expect(perSecond(late, 0)).toBe(30_000);
    // The timer still counts the whole fight.
    expect(lastedUs(late, 0)).toBe(22 * SECOND);
  });

  it("leaves out only the hidden time after the first hit", () => {
    // Hidden for 5 s before the hit at 20 s and for 2 s after it.
    const both = fight({
      endedAtUs: 26 * SECOND,
      damage: 40_000,
      firstHitUs: 20 * SECOND,
      pausedUs: 7 * SECOND,
      pausedBeforeHitUs: 5 * SECOND,
    });
    expect(activeUs(both, 0)).toBe(4 * SECOND);
    expect(perSecond(both, 0)).toBe(10_000);
  });

  it("stops at the last hit once the fight is over, not at the game's leave call", () => {
    // Two hits 2 s apart, then 46 s of waiting for the call that ends the
    // fight.
    const short = fight({
      endedAtUs: 60 * SECOND,
      damage: 90_000,
      firstHitUs: 12 * SECOND,
      lastHitUs: 14 * SECOND,
    });
    expect(activeUs(short, 0)).toBe(2 * SECOND);
    expect(perSecond(short, 0)).toBe(45_000);
    // The timer still counts the whole fight.
    expect(lastedUs(short, 0)).toBe(50 * SECOND);
    // While the fight was on, the clock ran to now.
    const on = fight({ damage: 90_000, firstHitUs: 12 * SECOND, lastHitUs: 14 * SECOND });
    expect(activeUs(on, 20 * SECOND)).toBe(8 * SECOND);
    // Hidden from 13.5 to 16 s, across the last hit, and from 20 to 24 s
    // during the wait: only the half second before the hit is taken off.
    const hidden = fight({
      ...short,
      pausedUs: 6_500_000,
      pausedBeforeHitUs: 0,
      pausedAfterHitUs: 6 * SECOND,
    });
    expect(activeUs(hidden, 0)).toBe(1_500_000);
    expect(perSecond(hidden, 0)).toBe(60_000);
    // A record from before the last hit was kept runs to the end.
    const old = fight({ endedAtUs: 60 * SECOND, damage: 90_000, firstHitUs: 12 * SECOND });
    expect(activeUs(old, 0)).toBe(48 * SECOND);
    // A last hit told before the first, as the first was told late and
    // moved: never a negative time.
    const odd = fight({ ...short, lastHitUs: 11 * SECOND });
    expect(activeUs(odd, 0)).toBe(0);
    expect(perSecond(odd, 0)).toBe(90_000);
  });

  it("has no rate before the first hit and runs from there", () => {
    const waiting = fight({ damage: 0, hits: 0, dealt: [], firstHitUs: null });
    expect(activeUs(waiting, 25 * SECOND)).toBe(0);
    expect(perSecond(waiting, 25 * SECOND)).toBe(0);
    expect(rateText(waiting, 25 * SECOND)).toBe("–/s");
    const running = fight({ damage: 12_000, firstHitUs: 25 * SECOND });
    expect(rateText(running, 25.2 * SECOND)).toBe("12,000/s");
    expect(rateText(running, 29 * SECOND)).toBe("3,000/s");
    // The interface has been gone since before the hit: only the time since
    // the hit is taken off.
    const hidden = { ...running, pausedSinceUs: 24 * SECOND };
    expect(activeUs(hidden, 29 * SECOND)).toBe(0);
    expect(activeUs({ ...hidden, pausedSinceUs: 27 * SECOND }, 29 * SECOND)).toBe(2 * SECOND);
  });

  describe("in a log saved before the first hit was kept", () => {
    const at = (seconds: number, shown: boolean) => ({
      atUs: seconds * SECOND,
      kind: "interface",
      shown,
    });
    const hit = (seconds: number, byPlayer = true) => ({
      atUs: seconds * SECOND,
      kind: "hit",
      byPlayer,
    });
    const old = { startedAtUs: 10 * SECOND, endedAtUs: 30 * SECOND, damage: 60_000 };

    it("takes the first hit from the log's lines", () => {
      const entries = [{ atUs: 9 * SECOND, kind: "input" }, hit(11, false), hit(24), hit(28)];
      expect(activeUs({ ...old, entries }, 0)).toBe(6 * SECOND);
      expect(perSecond({ ...old, entries }, 0)).toBe(10_000);
      // Nobody of the player's hit anything.
      expect(rateText({ ...old, damage: 0, entries: [hit(11, false)] }, 0)).toBe("–/s");
    });

    it("takes the hidden time before that hit from them too", () => {
      // Hidden 12 to 15 s, 19 to 21 s around the hit at 20 s, 25 to 27 s.
      const entries = [
        at(12, false),
        at(15, true),
        at(19, false),
        hit(20),
        at(21, true),
        at(25, false),
        at(27, true),
      ];
      expect(activeUs({ ...old, pausedUs: 7 * SECOND, entries }, 0)).toBe(7 * SECOND);
      // Hidden from the fight's start to 13 s: only the return has a line.
      const from = [at(13, true), hit(20)];
      expect(activeUs({ ...old, pausedUs: 3 * SECOND, entries: from }, 0)).toBe(10 * SECOND);
      // Hidden from start to end: no line at all.
      expect(activeUs({ ...old, pausedUs: 20 * SECOND, entries: [hit(20)] }, 0)).toBe(0);
    });

    it("treats an empty first hit with damage dealt as not kept", () => {
      // An old log read back and written again by the app says null.
      const read = { ...old, firstHitUs: null, pausedBeforeHitUs: 0 };
      expect(activeUs({ ...read, entries: [hit(24)] }, 0)).toBe(6 * SECOND);
      expect(activeUs({ ...read, pausedUs: 4 * SECOND }, 0)).toBe(16 * SECOND);
      expect(rateText(read, 0)).toBe("3,000/s");
    });

    it("counts the whole fight when the lines are missing or cut", () => {
      expect(activeUs({ ...old, pausedUs: 4 * SECOND }, 0)).toBe(16 * SECOND);
      expect(activeUs({ ...old, entries: [hit(24)], dropped: 3 }, 0)).toBe(20 * SECOND);
    });
  });
});

describe("the damage meter", () => {
  it("says how often a character's hits were critical, once some rolled", () => {
    const dealt = [
      { name: "Nitsa", damage: 300, hits: 12, rolled: 11, critical: 7 },
      { name: "Zankou", damage: 100, hits: 1, rolled: 0, critical: 0 },
    ];
    const rows = meterRows(fight({ damage: 400, dealt }));
    expect(rows.map((row) => row.crit)).toEqual(["64% crit", undefined]);
  });

  it("shows the Break bar of the enemy hit last", () => {
    expect(breakLine(fight())).toBeNull();
    const bar = { target: "Sample Boss", left: 62.467, max: 70, broken: false };
    expect(breakLine(fight({ breakBar: bar }))).toEqual({
      target: "Sample Boss",
      text: "62.5 / 70",
      share: 62.467 / 70,
      broken: false,
    });
    expect(breakLine(fight({ breakBar: { ...bar, left: 4.5, max: null } }))?.text).toBe("4.5");
    expect(breakLine(fight({ breakBar: { ...bar, left: 0, broken: true } }))).toMatchObject({
      text: "Broken",
      share: 0,
    });
  });

  it("lists who dealt the damage, largest share first", () => {
    expect(meterRows(fight())).toEqual([
      { name: "Nitsa", damage: "310,000", share: 310_000 / 412_300, percent: "75%" },
      { name: "Zankou", damage: "102,300", share: 102_300 / 412_300, percent: "25%" },
    ]);
  });

  it("leaves out who dealt nothing, and stops at a team's four", () => {
    expect(
      meterRows(
        fight({
          damage: 0,
          dealt: [{ name: "Nitsa", damage: 0, hits: 0, rolled: 0, critical: 0 }],
        }),
      ),
    ).toEqual([]);
    const dealt = [5, 1, 4, 2, 3].map((damage) => ({
      name: `c${damage}`,
      damage,
      hits: 1,
      rolled: 0,
      critical: 0,
    }));
    expect(meterRows(fight({ damage: 15, dealt })).map((row) => row.name)).toEqual([
      "c5",
      "c4",
      "c3",
      "c2",
    ]);
  });
});

describe("lines", () => {
  const action: ActionView = {
    atUs: 1,
    character: "Nitsa",
    label: "Skill3",
    damage: 128_678,
    hits: 3,
    targets: [{ name: "enemy 1", damage: 128_678 }],
  };
  const onTargets = (count: number): ActionView => ({
    ...action,
    damage: count * 1_000,
    hits: count,
    targets: Array.from({ length: count }, (_, index) => ({
      name: `enemy ${index + 1}`,
      damage: 1_000,
    })),
  });

  it("words an action with what it dealt, without counting hits", () => {
    expect(actionLine(action)).toEqual({
      id: "1NitsaSkill3",
      who: "Nitsa",
      label: "Skill3",
      damage: "128,678",
      // One target: the total says it all.
      targets: [],
      more: "",
    });
  });

  it("shows nothing for an action that has not hit, and ? for an unknown character", () => {
    expect(
      actionLine({
        ...action,
        character: null,
        label: "FrontEvade",
        damage: 0,
        hits: 0,
        targets: [],
      }),
    ).toMatchObject({ who: "?", label: "FrontEvade", damage: "", targets: [], more: "" });
  });

  it("lists what each target took when an action damaged several", () => {
    const line = actionLine({
      ...action,
      label: "Flickering Shadow",
      damage: 36_475,
      hits: 4,
      targets: [
        { name: "enemy 1", damage: 19_060 },
        { name: "enemy 2", damage: 17_415 },
      ],
    });
    expect(line.damage).toBe("36,475");
    expect(line.targets).toEqual([
      { name: "enemy 1", damage: "19,060" },
      { name: "enemy 2", damage: "17,415" },
    ]);
    expect(line.more).toBe("");
  });

  it("cuts a long list of targets and says how many more there are", () => {
    expect(actionLine(onTargets(4))).toMatchObject({ more: "" });
    const line = actionLine(onTargets(7));
    expect(line.targets.map((target) => target.name)).toEqual([
      "enemy 1",
      "enemy 2",
      "enemy 3",
      "enemy 4",
    ]);
    expect(line.more).toBe("+3 more");
    expect(line.damage).toBe("7,000");
  });

  it("keeps the meter's actions within their lines, newest last", () => {
    const plain = (atUs: number): ActionView => ({ ...action, atUs });
    // Four actions of one line each all fit.
    expect(actionLines([1, 2, 3, 4].map(plain)).map((line) => line.id)).toEqual([
      "1NitsaSkill3",
      "2NitsaSkill3",
      "3NitsaSkill3",
      "4NitsaSkill3",
    ]);
    // One on two targets takes three lines: the oldest still fits.
    const two = { ...onTargets(2), atUs: 3 };
    expect(actionLines([plain(1), plain(2), two, plain(4)])).toHaveLength(4);
    // One on many targets takes the six lines by itself, wherever it is.
    const many = { ...onTargets(7), atUs: 4 };
    expect(ACTION_LINES).toBe(6);
    expect(actionLines([plain(1), plain(2), plain(3), many]).map((line) => line.id)).toEqual([
      "4NitsaSkill3",
    ]);
    expect(
      actionLines([plain(1), { ...many, atUs: 2 }, plain(3), plain(4)]).map((line) => line.id),
    ).toEqual(["3NitsaSkill3", "4NitsaSkill3"]);
    expect(actionLines([])).toEqual([]);
  });

  it("sums an earlier fight up in one line", () => {
    expect(earlierLine(fight({ index: 2, endedAtUs: 22.4 * SECOND }), 99 * SECOND)).toBe(
      "Fight 2 · 0:12 · 412,300",
    );
  });
});

import { describe, expect, it } from "vitest";
import {
  ACTION_LINES,
  actionLine,
  actionLines,
  activeUs,
  amount,
  clock,
  earlierLine,
  lastedUs,
  meterRows,
  perSecond,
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
      { name: "Zankou", damage: 102_300, hits: 30 },
      { name: "Nitsa", damage: 310_000, hits: 11 },
    ],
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

describe("the damage meter", () => {
  it("lists who dealt the damage, largest share first", () => {
    expect(meterRows(fight())).toEqual([
      { name: "Nitsa", damage: "310,000", share: 310_000 / 412_300, percent: "75%" },
      { name: "Zankou", damage: "102,300", share: 102_300 / 412_300, percent: "25%" },
    ]);
  });

  it("leaves out who dealt nothing, and stops at a team's four", () => {
    expect(meterRows(fight({ damage: 0, dealt: [{ name: "Nitsa", damage: 0, hits: 0 }] }))).toEqual(
      [],
    );
    const dealt = [5, 1, 4, 2, 3].map((damage) => ({ name: `c${damage}`, damage, hits: 1 }));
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

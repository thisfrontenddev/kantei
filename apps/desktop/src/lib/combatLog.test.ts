import { describe, expect, it } from "vitest";
import {
  actionLine,
  amount,
  clock,
  earlierLine,
  lastedUs,
  meterRows,
  perSecond,
} from "./combatLog";
import type { FightView } from "./types";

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
  it("words an action with its hits and damage", () => {
    const action = { atUs: 1, character: "Nitsa", section: "Skill3", hits: 3, damage: 128_678 };
    expect(actionLine(action)).toMatchObject({
      who: "Nitsa",
      section: "Skill3",
      hits: "3 hits",
      damage: "128,678",
    });
    expect(actionLine({ ...action, hits: 1, damage: 9 })).toMatchObject({
      hits: "1 hit",
      damage: "9",
    });
  });

  it("shows nothing for an action that has not hit, and ? for an unknown character", () => {
    expect(
      actionLine({ atUs: 1, character: null, section: "FrontEvade", hits: 0, damage: 0 }),
    ).toMatchObject({ who: "?", section: "FrontEvade", hits: "", damage: "" });
  });

  it("sums an earlier fight up in one line", () => {
    expect(earlierLine(fight({ index: 2, endedAtUs: 22.4 * SECOND }), 99 * SECOND)).toBe(
      "Fight 2 · 0:12 · 412,300",
    );
  });
});

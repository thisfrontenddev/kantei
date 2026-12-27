import { describe, expect, it } from "vitest";
import { combatLabel, fightSeconds } from "./combat";
import type { CombatStatus, Fight } from "./types";

const SECOND = 1_000_000;

function fight(overrides: Partial<Fight> = {}): Fight {
  return {
    startedAtUs: 100 * SECOND,
    startedBy: "stateCall",
    endedAtUs: null,
    endedBy: null,
    hitReports: 0,
    firstHitUs: null,
    lastHitUs: null,
    ...overrides,
  };
}

const none: CombatStatus = { current: null, last: null, fights: 0, startedByHits: 0 };

describe("fightSeconds", () => {
  it("runs to now while the fight is on and to its end afterwards", () => {
    expect(fightSeconds(fight(), 112.5 * SECOND)).toBe(12.5);
    expect(fightSeconds(fight({ endedAtUs: 110 * SECOND }), 500 * SECOND)).toBe(10);
  });

  it("never goes negative when clocks disagree", () => {
    expect(fightSeconds(fight(), 99 * SECOND)).toBe(0);
  });
});

describe("combatLabel", () => {
  it("says nothing happened before the first fight", () => {
    expect(combatLabel(none, 0)).toEqual({
      inCombat: false,
      text: "Out of combat",
      detail: "No fight seen since this capture started.",
    });
  });

  it("counts the seconds of the fight in progress", () => {
    const label = combatLabel({ ...none, current: fight({ hitReports: 1 }) }, 112.9 * SECOND);
    expect(label.inCombat).toBe(true);
    expect(label.text).toBe("In combat · 12 s");
    expect(label.detail).toBe("The game told its server a fight started. 1 hit report so far.");
  });

  it("says when a fight is only inferred from hits", () => {
    const label = combatLabel(
      { ...none, current: fight({ startedBy: "hits", hitReports: 3 }) },
      101 * SECOND,
    );
    expect(label.detail).toContain("has not declared a fight");
    expect(label.detail).toContain("3 hit reports");
  });

  it("summarizes the last fight once it is over", () => {
    const last = fight({ endedAtUs: 110.05 * SECOND, endedBy: "stateCall", hitReports: 48 });
    const label = combatLabel({ current: null, last, fights: 2, startedByHits: 0 }, 900 * SECOND);
    expect(label).toEqual({
      inCombat: false,
      text: "Out of combat · 2 fights",
      detail: "The last fight lasted 10.1 s with 48 hit reports.",
    });
  });
});

import { describe, expect, it } from "vitest";
import { fightHeading, inputText, logLine, offset, shares } from "./combatLog";
import type { FightLog, InputEntry } from "./types";

const SECOND = 1_000_000;

function press(overrides: Partial<InputEntry> = {}): InputEntry {
  return {
    kind: "input",
    atUs: 10 * SECOND,
    key: "LMB",
    action: "Basic attack",
    heldUs: 80_000,
    ...overrides,
  };
}

function fight(overrides: Partial<FightLog> = {}): FightLog {
  return {
    index: 3,
    startedAtUs: 10 * SECOND,
    endedAtUs: null,
    place: null,
    hits: 41,
    damage: 412_300,
    dealt: [
      { name: "Zankou", damage: 102_300, hits: 30 },
      { name: "Nitsa", damage: 310_000, hits: 11 },
    ],
    entries: [],
    dropped: 0,
    ...overrides,
  };
}

describe("key presses", () => {
  it("tells a tap from a hold, and a key still down", () => {
    expect(inputText(press(), 0)).toBe("Basic attack · 0.08 s");
    expect(inputText(press({ heldUs: 820_000 }), 0)).toBe("Basic attack · held 0.82 s");
    expect(inputText(press({ heldUs: null }), 10.5 * SECOND)).toBe("Basic attack · down 0.50 s");
    expect(inputText(press({ key: "Q", action: null }), 0)).toBe("Key · 0.08 s");
  });
});

describe("log lines", () => {
  it("times each line from the start of its fight", () => {
    expect(offset(11.42 * SECOND, 10 * SECOND)).toBe("+1.42");
    expect(offset(9.65 * SECOND, 10 * SECOND)).toBe("-0.35");
  });

  it("words a key press, a skill call and a hit", () => {
    const start = 10 * SECOND;
    expect(logLine(press({ atUs: 9.9 * SECOND }), start, 0)).toMatchObject({
      time: "-0.10",
      lead: "LMB",
      text: "Basic attack · 0.08 s",
    });
    expect(
      logLine(
        { kind: "skill", atUs: start, part: 7, character: null, section: null, animation: 299507 },
        start,
        0,
      ),
    ).toMatchObject({ lead: "?", text: "animation 299507" });
    expect(
      logLine(
        {
          kind: "hit",
          atUs: start + SECOND,
          attacker: "Nitsa",
          target: "enemy 1",
          damage: 128_678,
          after: "Skill3",
          defeated: true,
          byPlayer: true,
        },
        start,
        0,
      ),
    ).toMatchObject({
      time: "+1.00",
      lead: "Nitsa",
      text: "→ enemy 1 ✕",
      figure: "128,678",
      note: "Skill3",
      quiet: false,
    });
  });
});

describe("fight headings", () => {
  it("counts a running fight to now and an ended one to its end", () => {
    expect(fightHeading(fight(), 22.44 * SECOND)).toBe("Fight 3 · 12.4 s · 41 hits · 412,300");
    expect(fightHeading(fight({ endedAtUs: 15 * SECOND, hits: 1, damage: 9 }), 99 * SECOND)).toBe(
      "Fight 3 · 5.0 s · 1 hit · 9",
    );
  });

  it("lists who dealt the damage, largest share first", () => {
    expect(shares(fight())).toBe("Nitsa 75% · Zankou 25%");
    expect(shares(fight({ damage: 0, dealt: [] }))).toBe("");
  });
});

import { describe, expect, it } from "vitest";
import {
  breaksOf,
  buffEndText,
  buffRows,
  buffsOf,
  castsOf,
  discords,
  endText,
  type Hit,
  isGuessedEnd,
  longestWait,
  quietSwitches,
  quietText,
  reactionBetween,
  reactionOf,
  reactionsOf,
  slotOf,
  stopsOf,
  turnsOf,
  typesText,
} from "./fightMap";
import { elementColor, elementIcon, teamColors } from "./pictures";
import type { FightBuff, FightEntry, FightSummary } from "./types";

const S = 1_000_000;
const END = 100 * S;
const FIGHT = { startedAtUs: 0, endedAtUs: END } as FightSummary;
const ELEMENTS: Record<string, string> = {
  Zankou: "Incantation",
  Daffodill: "Chaos",
  Blackbird: "Psyche",
  Nitsa: "Cosmos",
};
const element = (name: string) => ELEMENTS[name] ?? null;

function hit(at: number, overrides: Partial<Hit> = {}): Hit {
  return {
    atUs: at * S,
    kind: "hit",
    attacker: "Zankou",
    target: "Bird",
    damage: 100,
    effect: "GE_Player_Zankou_Melee1_Damage",
    dealtBy: "Wildfire",
    after: null,
    defeated: false,
    byPlayer: true,
    ...overrides,
  };
}

const call = (at: number, character: string, section: string, ability: string | null = null) =>
  ({ atUs: at * S, kind: "skill", character, section, ability }) as FightEntry;

const scorch = (at: number, damage = 5) =>
  hit(at, { effect: "Buff_Reaction_5_new_1036", element: 3, damage });
const nova = (at: number) =>
  hit(at, { effect: "Buff_Reaction_4_new", element: 7, attacker: "Blackbird", damage: 50 });
const run = (entries: FightEntry[], hits: Hit[]) =>
  reactionsOf(turnsOf(FIGHT, entries, END), hits, element, END);

function buff(at: number, overrides: Partial<FightBuff> = {}): FightEntry {
  return {
    atUs: at * S,
    kind: "buff",
    part: 409,
    character: "Zankou",
    id: 51,
    class: "Buff_Sample_Zankou_EmberEdge",
    name: "Ember Edge",
    desc: "Crit DMG up.",
    durationUs: 15 * S,
    stacks: 1,
    endedUs: null,
    ...overrides,
  };
}

describe("buffs", () => {
  it("are bars for the team, with how each end is known", () => {
    const spans = buffsOf(
      [
        // On since before the fight, removed in it.
        buff(-5, { endedUs: 10 * S }),
        // Not removed in the fight: its duration says when it ran out.
        buff(20, { id: 52, stacks: 3 }),
        // Lasts until removed, and was not: on to the end.
        buff(30, { id: 53, durationUs: null }),
        // Its duration runs past the end of the fight.
        buff(90, { id: 54 }),
        // Removed after the fight ended.
        buff(95, { id: 55, endedUs: 120 * S }),
        // On a character off the field: still the team's.
        buff(41, { id: 57, character: "Nimo", endedUs: 50 * S }),
        // Put on again at 50 s: its duration counts from then.
        buff(43, { id: 60, refreshedUs: 50 * S }),
        // Its character left the view with it on: most likely still on.
        buff(44, { id: 61, durationUs: null, goneUs: 60 * S }),
        // An inner effect the game does not show, one on an enemy, and one
        // that came after the fight: left out.
        buff(40, { id: 56, name: null, class: "GE_CoolDownBase" }),
        buff(42, { id: 59, character: null }),
        buff(101, { id: 58 }),
        // Over before the fight, in the seconds that lead to it: left out.
        buff(-1.8, { id: 62, endedUs: -0.8 * S }),
        buff(-20, { id: 63 }),
      ],
      0,
      END,
    );
    expect(spans.map((span) => [span.fromUs / S, span.toUs / S, span.end, span.stacks])).toEqual([
      [-5, 10, "seen", 1],
      [20, 35, "duration", 3],
      [30, 100, "fight", 1],
      [90, 100, "fight", 1],
      [95, 100, "fight", 1],
      [41, 50, "seen", 1],
      [43, 65, "duration", 1],
      [44, 100, "gone", 1],
    ]);
    expect(spans[0]?.who).toBe("Zankou");
    expect(spans[0]?.desc).toBe("Crit DMG up.");
  });

  it("say how the end is known, and mark the guess", () => {
    const [seen, guessed, open, gone] = buffsOf(
      [
        buff(0, { endedUs: 10 * S }),
        buff(20, { id: 52 }),
        buff(30, { id: 53, durationUs: null }),
        buff(40, { id: 54, durationUs: null, goneUs: 72.5 * S }),
      ],
      0,
      END,
    );
    expect(seen && buffEndText(seen)).toBe("Its removal was seen");
    expect(guessed && buffEndText(guessed)).toBe(
      "Most likely after 15 s, its duration: the removal was not seen",
    );
    expect(open && buffEndText(open)).toBe("On at the fight's end");
    expect(gone && buffEndText(gone, 0)).toBe(
      "Not seen after 1:12.5, when Zankou left the view: most likely still on",
    );
    expect([seen, guessed, open, gone].map((span) => span && isGuessedEnd(span))).toEqual([
      false,
      true,
      false,
      true,
    ]);
  });

  it("give one row to each buff on each character", () => {
    const { rows } = buffRows(
      buffsOf(
        [
          buff(10, { id: 70, endedUs: 18 * S }),
          buff(10, { id: 71, character: "Nitsa", endedUs: 18 * S }),
          buff(30, { id: 72, endedUs: 38 * S }),
        ],
        0,
        END,
      ),
      0,
    );
    expect(rows.map((row) => [row.who, row.name, row.spans.length])).toEqual([
      ["Zankou", "Ember Edge", 2],
      ["Nitsa", "Ember Edge", 1],
    ]);
    expect(new Set(rows.map((row) => row.key)).size).toBe(2);
  });

  it("keep the rows of the buffs on for the longest, in the order they came", () => {
    const entries = Array.from({ length: 8 }, (_, index) =>
      buff(index, {
        id: 60 + index,
        name: `Buff ${index}`,
        durationUs: (index + 1) * S,
        endedUs: (index + 1 + index) * S,
      }),
    );
    // One name twice: the row holds both.
    entries.push(buff(50, { id: 70, name: "Buff 7", endedUs: 60 * S }));
    const { rows, more } = buffRows(buffsOf(entries, 0, END), 0);
    expect(rows.map((row) => row.name)).toEqual([
      "Buff 2",
      "Buff 3",
      "Buff 4",
      "Buff 5",
      "Buff 6",
      "Buff 7",
    ]);
    expect(rows[5]?.spans).toHaveLength(2);
    expect(more).toBe(2);
  });
});

describe("abilities", () => {
  it("come from the ability, else the effect, else the section", () => {
    expect(slotOf(hit(0, { ability: "GA_Zankou_Skill" }))).toBe("Skill");
    expect(slotOf(hit(0, { effect: "GE_Player_Zankou_DotUltraDamage" }))).toBe("UltraSkill");
    expect(slotOf(hit(0, { effect: "GE_Player_Zankou_Branch1_Damage" }))).toBe("Melee");
    expect(slotOf(hit(0, { effect: null, after: "QTE" }))).toBe("QTE");
    expect(slotOf(hit(0, { effect: null }))).toBeNull();
  });

  it("are none for reactions and Break damage", () => {
    expect(slotOf(scorch(0))).toBeNull();
    expect(slotOf(hit(0, { effect: "Buff_Tenacity_damage" }))).toBeNull();
  });
});

describe("who is on the field", () => {
  it("changes when another character starts something", () => {
    const turns = turnsOf(FIGHT, [call(1, "Zankou", "Melee1"), call(10, "Nitsa", "Melee1")], END);
    expect(turns).toEqual([
      { who: "Zankou", fromUs: 0, toUs: 10 * S, support: false },
      { who: "Nitsa", fromUs: 10 * S, toUs: END, support: false },
    ]);
  });

  it("ignores the one that leaves, its late calls, and help from off the field", () => {
    const turns = turnsOf(
      FIGHT,
      [
        call(1, "Zankou", "Melee1"),
        call(10, "Daffodill", "QTE", "GA_Daffodill_QTE"),
        call(10.2, "Zankou", "Melee2"),
        call(12, "Zankou", "DissolveMontage"),
        call(15, "Elyms", "SkillB", "GA_Elyms_XieTongSkillB"),
      ],
      END,
    );
    expect(turns.map((turn) => [turn.who, turn.support])).toEqual([
      ["Zankou", false],
      ["Daffodill", true],
    ]);
  });

  it("falls back on whom the game reported hits under", () => {
    const hits = [hit(1), hit(5, { attacker: "Blackbird", reportedBy: "Zankou" })];
    expect(turnsOf(FIGHT, hits, END).map((turn) => turn.who)).toEqual(["Zankou"]);
  });
});

describe("reactions", () => {
  it("are the same for two elements whichever comes first", () => {
    expect(reactionBetween("Incantation", "Chaos")).toBe("Scorch");
    expect(reactionBetween("Chaos", "Incantation")).toBe("Scorch");
    expect(reactionBetween("Chaos", "Chaos")).toBeNull();
    expect(reactionBetween("Chaos", null)).toBeNull();
    expect(reactionOf({ effect: "GE_ActorReaction_1_1019_Damage" })).toBe("Blossom");
  });

  it("keep their direction, their hits and how they ended", () => {
    const hits = Array.from({ length: 15 }, (_, index) => scorch(11 + index));
    const [one, ...more] = run([call(1, "Zankou", "Melee1"), call(10, "Daffodill", "QTE")], hits);
    expect(more).toEqual([]);
    expect(one).toMatchObject({
      name: "Scorch",
      fromUs: 10 * S,
      toUs: 25 * S,
      switch: { from: "Zankou", to: "Daffodill" },
      sure: true,
      damage: 75,
      length: "seen",
    });
    if (one) expect(endText(one, END)).toBe("Ran out after 15 s");
    expect(typesText(one?.hits ?? [])).toBe("Incantation");
  });

  it("take their length from the game's text when they deal no damage", () => {
    const [one] = run([call(1, "Daffodill", "Melee1"), call(10, "Blackbird", "QTE")], []);
    expect(one).toMatchObject({ name: "Nova", toUs: 15 * S, length: "text", damage: 0 });
  });

  it("need their damage to be seen after a switch without a Support Skill", () => {
    const entries = [call(1, "Daffodill", "Melee1"), call(10, "Zankou", "Appear")];
    expect(run(entries, [])).toEqual([]);
    expect(run(entries, [scorch(11)])).toMatchObject([
      { switch: { from: "Daffodill", to: "Zankou" }, sure: false },
    ]);
  });

  it("say when no switch was seen", () => {
    expect(run([call(1, "Zankou", "Melee1")], [scorch(40)])).toMatchObject([
      { fromUs: 40 * S, switch: null },
    ]);
  });

  it("count two bursts of Nova as two", () => {
    const entries = [call(1, "Daffodill", "Melee1"), call(10, "Blackbird", "QTE")];
    const both = run(entries, [nova(15), nova(15.1), nova(20)]);
    expect(both.map((one) => one.hits.length)).toEqual([2, 1]);
  });

  it("make Discord while Nova and Scorch are both on", () => {
    const entries = [
      call(1, "Zankou", "Melee1"),
      call(10, "Daffodill", "QTE"),
      call(18, "Blackbird", "QTE"),
    ];
    const hits = [...Array.from({ length: 15 }, (_, index) => scorch(11 + index)), nova(23)];
    expect(discords(run(entries, hits))).toEqual([{ fromUs: 18 * S, toUs: 23 * S }]);
  });
});

describe("the map", () => {
  it("accounts for every point of damage", () => {
    const hits = [
      hit(1),
      hit(1.5),
      hit(9),
      scorch(10, 7),
      hit(12, { effect: "Buff_Tenacity_damage", damage: 900 }),
      nova(14),
    ];
    const sum = (all: { damage: number }[]) => all.reduce((total, one) => total + one.damage, 0);
    expect(sum(castsOf(hits)) + sum(breaksOf(hits)) + sum(run([], hits))).toBe(sum(hits));
  });

  it("starts a new cast after a pause and for another attack", () => {
    const hits = [hit(1), hit(1.5), hit(4), hit(4.2, { dealtBy: "Moonfall" })];
    expect(castsOf(hits).map((cast) => cast.hits.length)).toEqual([2, 1, 1]);
  });

  it("joins circles that would cover each other, and loses nothing", () => {
    const casts = castsOf([hit(1), hit(3), hit(50)]);
    const stops = stopsOf(casts, 100, (atUs) => (atUs / S) * 5);
    expect(stops.map((stop) => stop.casts.length)).toEqual([2, 1]);
    expect(stops.map((stop) => stop.damage)).toEqual([200, 100]);
  });

  it("joins an emptied Break bar with the damage that follows", () => {
    const emptied = { taken: 1, hits: 1, left: 0, max: 40, emptied: true };
    const hits = [
      hit(5, { breakBar: emptied }),
      hit(5.4, { effect: "Buff_Tenacity_damage", damage: 900 }),
      hit(30, { breakBar: emptied }),
    ];
    expect(breaksOf(hits)).toEqual([
      { atUs: 5 * S, targets: ["Bird"], damage: 900, by: ["Zankou"] },
      { atUs: 30 * S, targets: ["Bird"], damage: 0, by: [] },
    ]);
  });

  it("leaves cutscenes out of the longest wait", () => {
    const hits = [hit(1), hit(11), hit(16)];
    const hidden = [{ fromUs: 2 * S, toUs: 9 * S }];
    expect(longestWait(hits, hidden, 0)).toEqual({ fromUs: 11 * S, lengthUs: 5 * S });
    expect(longestWait([hit(1)], [], 0)).toBeNull();
  });
});

describe("switches that set nothing off", () => {
  const who = { Zankou: "Incantation", Daffodill: "Chaos", Blackbird: "Psyche", Nitsa: "Psyche" };
  const element = (name: string) => (who as Record<string, string>)[name] ?? null;
  const turn = (who: string, from: number, to: number, support = false) => ({
    who,
    fromUs: from * S,
    toUs: to * S,
    support,
  });

  it("are told apart from the ones that did, with the reason", () => {
    const turns = [
      turn("Zankou", 0, 10),
      turn("Daffodill", 10, 20, true),
      turn("Blackbird", 20, 30),
      turn("Nitsa", 30, 40),
      turn("Zankou", 40, 50),
    ];
    const reactions = reactionsOf(turns, [], element, 50 * S);
    expect(reactions.map((one) => one.name)).toEqual(["Scorch"]);
    const quiet = quietSwitches(turns, reactions, element);
    expect(quiet.map((one) => [one.atUs / S, one.could])).toEqual([
      [20, "Nova"],
      [30, null],
      [40, null],
    ]);
    const why = quiet.map((one) => quietText(one, element));
    expect(why[0]).toContain("Chaos and Psyche make Nova, but it did not come");
    expect(why[1]).toBe("Both are Psyche. Two of the same element do not react.");
    expect(why[2]).toBe("Psyche and Incantation do not react with each other.");
  });
});

describe("colours", () => {
  it("are the element's", () => {
    const colors = teamColors(["Zankou", "Daffodill", "Blackbird"]);
    expect(colors.get("Zankou")).toBe(elementColor("Incantation"));
    expect(colors.get("Daffodill")).toBe(elementColor("Chaos"));
    expect(colors.get("Blackbird")).toBe(elementColor("Psyche"));
  });

  it("are shades for characters who share an element", () => {
    const colors = teamColors(["Nitsa", "Blackbird", "Zankou"]);
    expect(colors.get("Blackbird")).toBe(elementColor("Psyche"));
    expect(new Set(colors.values()).size).toBe(3);
    // Whatever the order they come in.
    expect(teamColors(["Blackbird", "Zankou", "Nitsa"])).toEqual(colors);
  });

  it("have a sign for every element a character has", () => {
    for (const element of ["Cosmos", "Anima", "Incantation", "Chaos", "Psyche", "Lakshana"]) {
      expect(elementIcon(element), element).not.toBeNull();
    }
    expect(elementIcon("Mental")).toBeNull();
  });
});

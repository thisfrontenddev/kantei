// A made-up fight that repeats, for working on the overlay in a plain
// browser (`?window=overlay`). Never used inside the Tauri shell.

import type { CombatLogView, FightLog, InputEntry, LogEntry, OverlayState, Status } from "./types";

const SECOND = 1_000_000;
/** One round: two seconds of calm, a twelve-second fight, six seconds of calm. */
const ROUND_US = 20 * SECOND;
const FIGHT_FROM_US = 2 * SECOND;
const FIGHT_US = 12 * SECOND;

const KEYS: [string, string | null][] = [
  ["LMB", "Basic attack"],
  ["RMB", "Dodge"],
  ["L Shift", "Dodge"],
  ["E", "Skill"],
  ["R", "Ultimate"],
  ["Q", null],
  ["1", "Switch"],
  ["2", "Switch"],
  ["3", "Switch"],
  ["4", "Switch"],
  ["Space", null],
];

type Step =
  | { at: number; kind: "input"; key: string; held: number }
  | { at: number; kind: "skill"; character: string; section: string }
  | { at: number; kind: "hit"; attacker: string; target: string; damage: number; after: string };

/** Seconds from the start of the fight. */
const SCRIPT: Step[] = [
  { at: -0.4, kind: "input", key: "LMB", held: 0.07 },
  { at: -0.35, kind: "skill", character: "Zankou", section: "Melee1" },
  { at: 0, kind: "hit", attacker: "Zankou", target: "enemy 1", damage: 2_179, after: "Melee1" },
  { at: 0.5, kind: "input", key: "LMB", held: 0.92 },
  { at: 0.56, kind: "skill", character: "Zankou", section: "Branch1" },
  { at: 1.1, kind: "hit", attacker: "Zankou", target: "enemy 1", damage: 3_906, after: "Branch1" },
  { at: 1.3, kind: "hit", attacker: "enemy 1", target: "Zankou", damage: 412, after: "" },
  { at: 2.2, kind: "input", key: "E", held: 0.09 },
  { at: 2.26, kind: "skill", character: "Zankou", section: "PowerSkill1" },
  {
    at: 2.8,
    kind: "hit",
    attacker: "Zankou",
    target: "enemy 1",
    damage: 14_004,
    after: "PowerSkill1",
  },
  { at: 3.6, kind: "input", key: "2", held: 0.06 },
  { at: 3.7, kind: "skill", character: "Nitsa", section: "AppearMelee" },
  {
    at: 4.1,
    kind: "hit",
    attacker: "Nitsa",
    target: "enemy 2",
    damage: 4_509,
    after: "AppearMelee",
  },
  { at: 5.0, kind: "input", key: "L Shift", held: 0.05 },
  { at: 5.05, kind: "skill", character: "Nitsa", section: "FrontEvade" },
  { at: 6.0, kind: "input", key: "E", held: 0.08 },
  { at: 6.05, kind: "skill", character: "Nitsa", section: "Skill1" },
  { at: 6.6, kind: "hit", attacker: "Nitsa", target: "enemy 2", damage: 43_933, after: "Skill1" },
  { at: 7.4, kind: "input", key: "E", held: 0.08 },
  { at: 7.45, kind: "skill", character: "Nitsa", section: "Skill2" },
  { at: 8.0, kind: "hit", attacker: "Nitsa", target: "enemy 2", damage: 38_120, after: "Skill2" },
  { at: 8.9, kind: "input", key: "E", held: 0.1 },
  { at: 8.95, kind: "skill", character: "Nitsa", section: "Skill3" },
  { at: 10.2, kind: "hit", attacker: "Nitsa", target: "enemy 2", damage: 128_678, after: "Skill3" },
  { at: 10.6, kind: "input", key: "R", held: 0.11 },
  { at: 10.7, kind: "skill", character: "Nitsa", section: "UltraSkill" },
  {
    at: 11.5,
    kind: "hit",
    attacker: "Nitsa",
    target: "enemy 1",
    damage: 96_240,
    after: "UltraSkill",
  },
];

function entry(step: Step, startUs: number, nowUs: number): LogEntry {
  const atUs = startUs + step.at * SECOND;
  if (step.kind === "input") {
    const [, action] = KEYS.find(([name]) => name === step.key) ?? [step.key, null];
    const released = atUs + step.held * SECOND <= nowUs;
    return {
      kind: "input",
      atUs,
      key: step.key,
      action,
      heldUs: released ? step.held * SECOND : null,
    };
  }
  if (step.kind === "skill") {
    return {
      kind: "skill",
      atUs,
      part: 1,
      character: step.character,
      section: step.section,
      animation: 1,
    };
  }
  return {
    kind: "hit",
    atUs,
    attacker: step.attacker,
    target: step.target,
    damage: step.damage,
    after: step.after || null,
    defeated: step.damage === 96_240,
    byPlayer: !step.attacker.startsWith("enemy"),
  };
}

function fightAt(index: number, startUs: number, nowUs: number, withEntries: boolean): FightLog {
  const entries = SCRIPT.filter((step) => startUs + step.at * SECOND <= nowUs).map((step) =>
    entry(step, startUs, nowUs),
  );
  const dealt = new Map<string, { damage: number; hits: number }>();
  for (const line of entries) {
    if (line.kind !== "hit" || !line.byPlayer) continue;
    const sum = dealt.get(line.attacker) ?? { damage: 0, hits: 0 };
    dealt.set(line.attacker, { damage: sum.damage + line.damage, hits: sum.hits + 1 });
  }
  const totals = [...dealt].map(([name, sum]) => ({ name, ...sum }));
  const ended = nowUs >= startUs + FIGHT_US;
  return {
    index,
    startedAtUs: startUs,
    endedAtUs: ended ? startUs + FIGHT_US : null,
    place: { kind: "openWorld" },
    hits: totals.reduce((sum, one) => sum + one.hits, 0),
    damage: totals.reduce((sum, one) => sum + one.damage, 0),
    dealt: totals,
    entries: withEntries ? entries.slice(-16) : [],
    dropped: 0,
  };
}

/** The overlay's state at `nowUs`, `sinceUs` being when the preview opened. */
export function mockOverlayState(
  status: Status,
  sinceUs: number,
  nowUs: number,
  movable: boolean,
): OverlayState {
  const elapsed = nowUs - sinceUs;
  const round = Math.floor(elapsed / ROUND_US);
  const fights: FightLog[] = [];
  for (let index = Math.max(0, round - 2); index <= round; index++) {
    const startUs = sinceUs + index * ROUND_US + FIGHT_FROM_US;
    if (startUs <= nowUs) fights.push(fightAt(index + 1, startUs, nowUs, false));
  }
  const newest = fights.at(-1);
  if (newest) {
    fights[fights.length - 1] = fightAt(newest.index, newest.startedAtUs, nowUs, true);
  }
  const latest = fights.at(-1);
  const presses = (latest?.entries ?? []).filter(
    (line): line is InputEntry => line.kind === "input",
  );
  const log: CombatLogView = {
    keys: KEYS.map(([name, action]) => {
      const down = presses.find((press) => press.key === name && press.heldUs === null);
      return { name, action, downSinceUs: down?.atUs ?? null };
    }),
    presses: presses.slice(-6),
    fights,
  };
  const current = latest && latest.endedAtUs === null ? latest : null;
  const last = [...fights].reverse().find((fight) => fight.endedAtUs !== null) ?? null;
  const asFight = (fight: FightLog) => ({
    startedAtUs: fight.startedAtUs,
    startedBy: "stateCall" as const,
    endedAtUs: fight.endedAtUs,
    endedBy: fight.endedAtUs === null ? null : ("stateCall" as const),
    hitReports: fight.hits,
    firstHitUs: fight.startedAtUs,
    lastHitUs: fight.endedAtUs,
  });
  return {
    status: {
      ...status,
      mode: "live",
      filtering: true,
      gamePids: [4242],
      combat: {
        current: current ? asFight(current) : null,
        last: last ? asFight(last) : null,
        fights: fights.filter((fight) => fight.endedAtUs !== null).length,
        startedByHits: 0,
      },
      recording: current ? "fight-preview.mkv" : null,
      location: { place: { kind: "openWorld" }, sinceUs },
    },
    log,
    shown: true,
    movable,
    nowUs,
  };
}

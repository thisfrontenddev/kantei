// A made-up fight that repeats, for working on the overlay in a plain
// browser (`?window=overlay`). Never used inside the Tauri shell.

import type {
  ActionView,
  CombatLogView,
  FightView,
  OverlayDrag,
  OverlayState,
  Status,
} from "./types";

const SECOND = 1_000_000;
/** One round: two seconds of calm, a twelve-second fight, six seconds of calm. */
const ROUND_US = 20 * SECOND;
const FIGHT_FROM_US = 2 * SECOND;
const FIGHT_US = 12 * SECOND;

/** The keys the app reads, in its order. */
const KEYS = [
  "LMB",
  "RMB",
  "Shift",
  "E",
  "Q",
  "1",
  "2",
  "3",
  "4",
  "Space",
  "T",
  "G",
  "W",
  "A",
  "S",
  "D",
];

type Step =
  | { at: number; kind: "key"; key: string; held: number }
  | { at: number; kind: "skill"; character: string; label: string }
  /** A hit by whoever acted last, on the first enemy unless it names another. */
  | { at: number; kind: "hit"; damage: number; target?: string };

/** Seconds from the start of the fight. */
const SCRIPT: Step[] = [
  { at: -0.4, kind: "key", key: "LMB", held: 0.15 },
  { at: -0.35, kind: "skill", character: "Zankou", label: "Melee1" },
  { at: 0, kind: "hit", damage: 2_179 },
  { at: 0.5, kind: "key", key: "LMB", held: 0.92 },
  { at: 0.56, kind: "skill", character: "Zankou", label: "Branch1" },
  { at: 1.1, kind: "hit", damage: 3_906 },
  { at: 1.25, kind: "hit", damage: 3_871 },
  { at: 1.4, kind: "hit", damage: 3_940 },
  { at: 2.2, kind: "key", key: "E", held: 0.2 },
  { at: 2.26, kind: "skill", character: "Zankou", label: "PowerSkill1" },
  { at: 2.8, kind: "hit", damage: 14_004 },
  { at: 2.95, kind: "hit", damage: 13_870 },
  { at: 3.1, kind: "hit", damage: 14_122 },
  { at: 3.25, kind: "hit", damage: 13_991 },
  { at: 3.6, kind: "key", key: "2", held: 0.2 },
  { at: 3.7, kind: "skill", character: "Nitsa", label: "AppearMelee" },
  { at: 4.1, kind: "hit", damage: 4_509 },
  { at: 4.3, kind: "key", key: "3", held: 0.2 },
  { at: 4.35, kind: "skill", character: "Elyms", label: "AppearMelee" },
  { at: 4.55, kind: "hit", damage: 6_120 },
  { at: 4.65, kind: "hit", damage: 6_480 },
  { at: 4.8, kind: "key", key: "4", held: 0.2 },
  { at: 4.85, kind: "skill", character: "Shinku", label: "AppearMelee" },
  { at: 5.05, kind: "hit", damage: 21_804 },
  { at: 5.2, kind: "key", key: "2", held: 0.2 },
  { at: 5.25, kind: "skill", character: "Nitsa", label: "AppearMelee" },
  { at: 5.45, kind: "hit", damage: 4_655 },
  { at: 5.6, kind: "key", key: "Shift", held: 0.25 },
  { at: 5.65, kind: "skill", character: "Nitsa", label: "FrontEvade" },
  { at: 6.0, kind: "key", key: "E", held: 0.2 },
  { at: 6.05, kind: "skill", character: "Nitsa", label: "Skill1" },
  { at: 6.6, kind: "hit", damage: 43_933 },
  { at: 7.4, kind: "key", key: "E", held: 0.2 },
  { at: 7.45, kind: "skill", character: "Nitsa", label: "Skill2" },
  // One action on two enemies: the meter lists what each took.
  { at: 8.0, kind: "hit", damage: 19_060 },
  { at: 8.05, kind: "hit", damage: 17_415, target: "Octowpus 2" },
  { at: 8.2, kind: "hit", damage: 19_060 },
  { at: 8.25, kind: "hit", damage: 17_415, target: "Octowpus 2" },
  { at: 8.9, kind: "key", key: "E", held: 0.2 },
  { at: 8.95, kind: "skill", character: "Nitsa", label: "Skill3" },
  { at: 10.2, kind: "hit", damage: 128_678 },
  { at: 10.3, kind: "key", key: "W", held: 1.1 },
  { at: 10.5, kind: "key", key: "LMB", held: 0.25 },
  { at: 10.6, kind: "key", key: "Q", held: 0.3 },
  { at: 10.7, kind: "skill", character: "Nitsa", label: "UltraSkill" },
  { at: 11.5, kind: "hit", damage: 96_240 },
];

/**
 * Moments to hold the preview's clock at, from when it opened, so a state
 * can be looked at without waiting for it: late in the third fight, with
 * the ultimate's key down, and two seconds after that fight.
 */
export const MOCK_IN_FIGHT_US = 2 * ROUND_US + FIGHT_FROM_US + 10.65 * SECOND;
export const MOCK_AFTER_FIGHT_US = 2 * ROUND_US + FIGHT_FROM_US + FIGHT_US + 2 * SECOND;

/** How many of the newest fight's actions the app sends. */
const VIEW_ACTIONS = 4;
/** How many fights it sends. */
const VIEW_FIGHTS = 3;

function fightAt(index: number, startUs: number, nowUs: number, newest: boolean): FightView {
  const actions: ActionView[] = [];
  const dealt = new Map<string, { damage: number; hits: number }>();
  let firstHitUs: number | null = null;
  let lastHitUs: number | null = null;
  for (const step of SCRIPT) {
    const atUs = startUs + step.at * SECOND;
    if (atUs > nowUs) break;
    if (step.kind === "skill") {
      actions.push({
        atUs,
        character: step.character,
        label: step.label,
        damage: 0,
        hits: 0,
        targets: [],
      });
      continue;
    }
    const action = actions.at(-1);
    if (step.kind !== "hit" || !action?.character) continue;
    firstHitUs ??= atUs;
    lastHitUs = atUs;
    action.hits += 1;
    action.damage += step.damage;
    const name = step.target ?? "Octowpus";
    const target = action.targets.find((known) => known.name === name);
    if (target) target.damage += step.damage;
    else action.targets.push({ name, damage: step.damage });
    const sum = dealt.get(action.character) ?? { damage: 0, hits: 0 };
    dealt.set(action.character, { damage: sum.damage + step.damage, hits: sum.hits + 1 });
  }
  const totals = [...dealt].map(([name, sum]) => ({
    name,
    ...sum,
    rolled: sum.hits,
    critical: Math.round(sum.hits * 0.64),
  }));
  const hitsSoFar = totals.reduce((sum, one) => sum + one.hits, 0);
  const left = 40 - ((hitsSoFar * 1.7) % 40);
  return {
    index,
    startedAtUs: startUs,
    endedAtUs: nowUs >= startUs + FIGHT_US ? startUs + FIGHT_US : null,
    hits: totals.reduce((sum, one) => sum + one.hits, 0),
    damage: totals.reduce((sum, one) => sum + one.damage, 0),
    dealt: totals,
    firstHitUs,
    pausedUs: 0,
    pausedSinceUs: null,
    pausedBeforeHitUs: 0,
    lastHitUs,
    pausedAfterHitUs: 0,
    breakBar:
      hitsSoFar > 0 ? { target: "Octowpus", left, max: 40, broken: hitsSoFar % 24 === 23 } : null,
    breaks: Math.floor((hitsSoFar * 1.7) / 40),
    // The app sends an action once it has hit something.
    actions: newest ? actions.filter((action) => action.hits > 0).slice(-VIEW_ACTIONS) : [],
  };
}

/** Which keys are down at `nowUs`: the script's presses of the round that is on. */
function keysAt(roundStartUs: number, nowUs: number): CombatLogView["keys"] {
  const fightStartUs = roundStartUs + FIGHT_FROM_US;
  const down = new Set<string>();
  for (const step of SCRIPT) {
    if (step.kind !== "key") continue;
    const atUs = fightStartUs + step.at * SECOND;
    if (atUs <= nowUs && nowUs < atUs + step.held * SECOND) down.add(step.key);
  }
  return KEYS.map((name) => ({ name, down: down.has(name) }));
}

/** The overlay's state at `nowUs`, `sinceUs` being when the preview opened. */
export function mockOverlayState(
  status: Status,
  sinceUs: number,
  nowUs: number,
  movable: boolean,
  drag: OverlayDrag | null,
): OverlayState {
  const round = Math.floor((nowUs - sinceUs) / ROUND_US);
  const fights: FightView[] = [];
  for (let index = Math.max(0, round - VIEW_FIGHTS + 1); index <= round; index++) {
    const startUs = sinceUs + index * ROUND_US + FIGHT_FROM_US;
    if (startUs <= nowUs) fights.push(fightAt(index + 1, startUs, nowUs, false));
  }
  const newest = fights.at(-1);
  if (newest) fights[fights.length - 1] = fightAt(newest.index, newest.startedAtUs, nowUs, true);

  const latest = fights.at(-1);
  const current = latest && latest.endedAtUs === null ? latest : null;
  const last = [...fights].reverse().find((fight) => fight.endedAtUs !== null) ?? null;
  const asFight = (fight: FightView) => ({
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
      // The made-up game is heard all the time.
      lastPacketUs: nowUs,
      combat: {
        current: current ? asFight(current) : null,
        last: last ? asFight(last) : null,
        fights: fights.filter((fight) => fight.endedAtUs !== null).length,
        startedByHits: 0,
      },
      recording: current ? "fight-preview.mp4" : null,
      location: { place: { kind: "openWorld" }, sinceUs },
    },
    log: { keys: keysAt(sinceUs + round * ROUND_US, nowUs), fights },
    shown: true,
    movable,
    drag: movable ? drag : null,
    nowUs,
  };
}

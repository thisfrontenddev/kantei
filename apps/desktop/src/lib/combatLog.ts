// Wording and figures of the overlay's damage meter.

import type { ActionView, FightView } from "./types";

const whole = new Intl.NumberFormat("en-US");

/** A damage figure as the game writes one: `128,678`. */
export function amount(value: number): string {
  return whole.format(Math.round(value));
}

/** A length of time as minutes and seconds: `0:12`, `3:05`. */
export function clock(us: number): string {
  const seconds = Math.max(0, Math.floor(us / 1_000_000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/** How long a fight lasted: to its end, or to `nowUs` while it is on. */
export function lastedUs(
  fight: Pick<FightView, "startedAtUs" | "endedAtUs">,
  nowUs: number,
): number {
  return Math.max(0, (fight.endedAtUs ?? nowUs) - fight.startedAtUs);
}

/**
 * What the rate reads of a fight: one the overlay is given, a stored one or
 * a saved log, which lacks what was not kept yet when it was written.
 */
export type RatedFight = Pick<FightView, "startedAtUs" | "endedAtUs" | "damage"> &
  Partial<
    Pick<
      FightView,
      | "pausedUs"
      | "pausedSinceUs"
      | "firstHitUs"
      | "pausedBeforeHitUs"
      | "lastHitUs"
      | "pausedAfterHitUs"
    >
  > & {
    /** A saved log's lines, oldest first. */
    entries?: readonly { atUs: number; kind: string; byPlayer?: boolean; shown?: boolean }[];
    /** How many lines a very long log lost from its front. */
    dropped?: number;
  };

/** Where the clock of the rate starts, and the hidden time that came before. */
interface RateStart {
  /** The first hit the player's characters dealt, or null before it. */
  atUs: number | null;
  hiddenBeforeUs: number;
}

function rateStart(fight: RatedFight): RateStart {
  if (fight.firstHitUs != null) {
    return { atUs: fight.firstHitUs, hiddenBeforeUs: fight.pausedBeforeHitUs ?? 0 };
  }
  if (fight.firstHitUs === null && fight.damage <= 0) return { atUs: null, hiddenBeforeUs: 0 };
  // Saved before the first hit was kept (null with damage dealt is such a
  // log after the app read it back): look for it in the log's lines.
  // Without them, or with the first of them lost, count the whole fight.
  if (!fight.entries || fight.dropped) return { atUs: fight.startedAtUs, hiddenBeforeUs: 0 };
  const first = fight.entries.find((entry) => entry.kind === "hit" && entry.byPlayer);
  if (!first) return { atUs: null, hiddenBeforeUs: 0 };
  const atUs = Math.max(first.atUs, fight.startedAtUs);
  const changes = fight.entries.filter((entry) => entry.kind === "interface");
  // A fight that began with the interface hidden has no line for that hide:
  // its first change is the return, or there is none at all.
  const hiddenAtStart = changes[0] ? changes[0].shown === true : (fight.pausedUs ?? 0) > 0;
  let hiddenSinceUs = hiddenAtStart ? fight.startedAtUs : null;
  let hiddenBeforeUs = 0;
  for (const change of changes) {
    if (change.atUs >= atUs) break;
    if (!change.shown) hiddenSinceUs ??= change.atUs;
    else if (hiddenSinceUs !== null) {
      hiddenBeforeUs += change.atUs - hiddenSinceUs;
      hiddenSinceUs = null;
    }
  }
  if (hiddenSinceUs !== null) hiddenBeforeUs += atUs - hiddenSinceUs;
  return { atUs, hiddenBeforeUs };
}

/** Where the clock of the rate ends, and the hidden time that came after. */
interface RateEnd {
  atUs: number;
  hiddenAfterUs: number;
}

/**
 * Now, while the fight is on. Once it is over, the last hit the player's
 * characters dealt: the game's "leave" call comes some time after it, and
 * that wait would weigh on a short fight. A record from before the last hit
 * was kept runs to the fight's end.
 */
function rateEnd(fight: RatedFight, startUs: number, nowUs: number): RateEnd {
  if (fight.endedAtUs === null) return { atUs: nowUs, hiddenAfterUs: 0 };
  if (fight.lastHitUs == null) return { atUs: fight.endedAtUs, hiddenAfterUs: 0 };
  return { atUs: Math.max(fight.lastHitUs, startUs), hiddenAfterUs: fight.pausedAfterHitUs ?? 0 };
}

/**
 * The part of a fight its rate counts: from the first hit the player's
 * characters dealt, as the game can declare a fight long before it, to their
 * last once the fight is over, as the game declares its end some time after
 * that; and only while the game showed its interface. An ultimate's
 * cinematic hides that and nothing is dealt meanwhile. Nothing before the
 * first hit.
 */
export function activeUs(fight: RatedFight, nowUs: number): number {
  const { atUs, hiddenBeforeUs } = rateStart(fight);
  if (atUs === null) return 0;
  const end = rateEnd(fight, atUs, nowUs);
  const hiddenUs = Math.max(0, (fight.pausedUs ?? 0) - hiddenBeforeUs - end.hiddenAfterUs);
  const hiddenNow =
    fight.pausedSinceUs == null ? 0 : Math.max(0, end.atUs - Math.max(fight.pausedSinceUs, atUs));
  return Math.max(0, end.atUs - atUs - hiddenUs - hiddenNow);
}

/**
 * Damage per second over the fight's active time. Less than a second counts
 * as one: a first hit is not a rate. Before that hit there is none, and this
 * is 0.
 */
export function perSecond(fight: RatedFight, nowUs: number): number {
  return fight.damage / Math.max(1, activeUs(fight, nowUs) / 1_000_000);
}

/** The rate as the meter writes it: `46,456/s`, or a dash before the first hit. */
export function rateText(fight: RatedFight, nowUs: number): string {
  if (rateStart(fight).atUs === null) return "–/s";
  return `${amount(perSecond(fight, nowUs))}/s`;
}

export interface MeterRow {
  name: string;
  damage: string;
  /** Part of the fight's damage, 0 to 1: the length of the bar. */
  share: number;
  /** The same in words: `75%`. */
  percent: string;
  /** How many of its hits were critical, `64% crit`; absent when none rolled. */
  crit?: string;
}

/** A Break bar's value: `62.5`, `70`. */
export function breakAmount(value: number): string {
  return String(Number(value.toFixed(value < 10 ? 2 : 1)));
}

export interface BreakLine {
  target: string;
  /** `62.5 / 70`, or `Broken`. */
  text: string;
  /** What is left of the bar, 0 to 1. */
  share: number;
  broken: boolean;
}

/** The Break bar of the enemy hit last, for the meter. */
export function breakLine(fight: FightView): BreakLine | null {
  const bar = fight.breakBar;
  if (!bar) return null;
  if (bar.broken) return { target: bar.target, text: "Broken", share: 0, broken: true };
  const max = bar.max ?? 0;
  return {
    target: bar.target,
    text: max > 0 ? `${breakAmount(bar.left)} / ${breakAmount(max)}` : breakAmount(bar.left),
    share: max > 0 ? Math.min(1, Math.max(0, bar.left / max)) : 1,
    broken: false,
  };
}

/** How many characters the meter lists: a team. */
export const METER_ROWS = 4;

/** Who dealt the fight's damage, largest first. */
export function meterRows(fight: FightView): MeterRow[] {
  return [...fight.dealt]
    .filter((dealt) => dealt.damage > 0)
    .sort((a, b) => b.damage - a.damage)
    .slice(0, METER_ROWS)
    .map((dealt) => {
      const share = fight.damage > 0 ? Math.min(1, dealt.damage / fight.damage) : 0;
      const rolled = dealt.rolled ?? 0;
      return {
        name: dealt.name,
        damage: amount(dealt.damage),
        share,
        percent: `${Math.round(share * 100)}%`,
        ...(rolled > 0
          ? { crit: `${Math.round(((dealt.critical ?? 0) / rolled) * 100)}% crit` }
          : {}),
      };
    });
}

export interface TargetLine {
  name: string;
  damage: string;
}

export interface ActionLine {
  /** Stable enough for a list key. */
  id: string;
  /** Who acted; `?` until the game has said whose call it was. */
  who: string;
  label: string;
  /** Everything it dealt, or nothing for an action that has not hit. */
  damage: string;
  /**
   * What each target took, when it damaged more than one: with a single
   * target the total says it all.
   */
  targets: TargetLine[];
  /** `+2 more` when there are more targets than are listed, or nothing. */
  more: string;
}

/** How many targets an action lists before it says how many more there are. */
export const TARGET_LINES = 4;
/**
 * How many lines the meter spends on actions, their targets included. An
 * action with its targets takes at most six.
 */
export const ACTION_LINES = 6;

export function actionLine(action: ActionView): ActionLine {
  const several = action.targets.length > 1;
  const hidden = action.targets.length - TARGET_LINES;
  return {
    id: `${action.atUs}${action.character ?? ""}${action.label}`,
    who: action.character ?? "?",
    label: action.label,
    damage: action.hits > 0 ? amount(action.damage) : "",
    targets: several
      ? action.targets
          .slice(0, TARGET_LINES)
          .map((target) => ({ name: target.name, damage: amount(target.damage) }))
      : [],
    more: several && hidden > 0 ? `+${hidden} more` : "",
  };
}

/**
 * The latest actions that fit the meter, oldest first. The newest is always
 * there; an earlier one only while it and everything after it fit in
 * [ACTION_LINES], so a hit on many targets pushes older actions out rather
 * than making the meter taller.
 */
export function actionLines(actions: ActionView[]): ActionLine[] {
  const lines: ActionLine[] = [];
  let used = 0;
  for (const action of [...actions].reverse()) {
    const line = actionLine(action);
    const takes = 1 + line.targets.length + (line.more ? 1 : 0);
    if (lines.length > 0 && used + takes > ACTION_LINES) break;
    lines.unshift(line);
    used += takes;
  }
  return lines;
}

/** An earlier fight in one line: `Fight 2 · 0:12 · 412,300`. */
export function earlierLine(fight: FightView, nowUs: number): string {
  return `Fight ${fight.index} · ${clock(lastedUs(fight, nowUs))} · ${amount(fight.damage)}`;
}

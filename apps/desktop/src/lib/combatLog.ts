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
export function lastedUs(fight: FightView, nowUs: number): number {
  return Math.max(0, (fight.endedAtUs ?? nowUs) - fight.startedAtUs);
}

/**
 * The part of a fight during which the game showed its interface. An
 * ultimate's cinematic hides it and nothing is dealt meanwhile, so that time
 * is left out.
 */
export function activeUs(fight: FightView, nowUs: number): number {
  const end = fight.endedAtUs ?? nowUs;
  const hiddenNow = fight.pausedSinceUs == null ? 0 : Math.max(0, end - fight.pausedSinceUs);
  return Math.max(0, lastedUs(fight, nowUs) - (fight.pausedUs ?? 0) - hiddenNow);
}

/**
 * Damage per second over the fight's active time. Less than a second counts
 * as one: a first hit is not a rate.
 */
export function perSecond(fight: FightView, nowUs: number): number {
  return fight.damage / Math.max(1, activeUs(fight, nowUs) / 1_000_000);
}

export interface MeterRow {
  name: string;
  damage: string;
  /** Part of the fight's damage, 0 to 1: the length of the bar. */
  share: number;
  /** The same in words: `75%`. */
  percent: string;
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
      return {
        name: dealt.name,
        damage: amount(dealt.damage),
        share,
        percent: `${Math.round(share * 100)}%`,
      };
    });
}

export interface ActionLine {
  /** Stable enough for a list key. */
  id: string;
  /** Who acted; `?` until the game has said whose call it was. */
  who: string;
  section: string;
  /** `3 hits`, or nothing for an action that has not hit. */
  hits: string;
  /** The damage of those hits, or nothing. */
  damage: string;
}

export function actionLine(action: ActionView): ActionLine {
  return {
    id: `${action.atUs}${action.character ?? ""}${action.section}`,
    who: action.character ?? "?",
    section: action.section,
    hits: action.hits > 0 ? `${action.hits} hit${action.hits === 1 ? "" : "s"}` : "",
    damage: action.hits > 0 ? amount(action.damage) : "",
  };
}

/** An earlier fight in one line: `Fight 2 · 0:12 · 412,300`. */
export function earlierLine(fight: FightView, nowUs: number): string {
  return `Fight ${fight.index} · ${clock(lastedUs(fight, nowUs))} · ${amount(fight.damage)}`;
}

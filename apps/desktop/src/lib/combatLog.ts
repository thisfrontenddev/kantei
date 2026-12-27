// Wording of the overlay's fight log and key display.

import type { FightLog, InputEntry, LogEntry } from "./types";

/** A basic attack held this long reads as held, not tapped (mirrors HOLD_US in the engine). */
export const HOLD_US = 300_000;

const whole = new Intl.NumberFormat("en-US");

export function amount(value: number): string {
  return whole.format(Math.round(value));
}

/** Seconds with two decimals: `0.82`. */
export function seconds(us: number): string {
  return (us / 1_000_000).toFixed(2);
}

/** When an entry happened, from the fight's start: `+1.42`, or `-0.35` for what led to it. */
export function offset(atUs: number, startedAtUs: number): string {
  const us = atUs - startedAtUs;
  return `${us < 0 ? "-" : "+"}${seconds(Math.abs(us))}`;
}

/** How long a key was, or has been, down. */
export function heldFor(entry: InputEntry, nowUs: number): number {
  return entry.heldUs ?? Math.max(0, nowUs - entry.atUs);
}

/** A key press in words: `Basic attack · held 0.82 s`. */
export function inputText(entry: InputEntry, nowUs: number): string {
  const held = heldFor(entry, nowUs);
  const time = `${seconds(held)} s`;
  const what = entry.action ?? "Key";
  if (entry.heldUs === null) return `${what} · down ${time}`;
  return held >= HOLD_US ? `${what} · held ${time}` : `${what} · ${time}`;
}

export interface LogLine {
  /** Stable enough for a list key. */
  id: string;
  time: string;
  kind: LogEntry["kind"];
  /** Key cap, or who acted. */
  lead: string;
  text: string;
  /** Right-aligned figure: the damage of a hit. */
  figure: string | null;
  /** Small trailing note: the section a hit is listed under. */
  note: string | null;
  /** Not the player's damage: a hit taken, or a removal by the game. */
  quiet: boolean;
}

export function logLine(entry: LogEntry, startedAtUs: number, nowUs: number): LogLine {
  const time = offset(entry.atUs, startedAtUs);
  switch (entry.kind) {
    case "input":
      return {
        id: `i${entry.atUs}${entry.key}`,
        time,
        kind: "input",
        lead: entry.key,
        text: inputText(entry, nowUs),
        figure: null,
        note: null,
        quiet: false,
      };
    case "skill":
      return {
        id: `s${entry.atUs}${entry.part}${entry.animation}`,
        time,
        kind: "skill",
        lead: entry.character ?? "?",
        text: entry.section ?? `animation ${entry.animation}`,
        figure: null,
        note: null,
        quiet: false,
      };
    case "hit":
      return {
        id: `h${entry.atUs}${entry.attacker}${entry.target}${entry.damage}`,
        time,
        kind: "hit",
        lead: entry.attacker,
        text: `→ ${entry.target}${entry.defeated ? " ✕" : ""}`,
        figure: amount(entry.damage),
        note: entry.after,
        quiet: !entry.byPlayer,
      };
  }
}

/** A fight's heading: `Fight 3 · 12.4 s · 41 hits · 412,300`. */
export function fightHeading(fight: FightLog, nowUs: number): string {
  const lasted = ((fight.endedAtUs ?? nowUs) - fight.startedAtUs) / 1_000_000;
  const hits = `${fight.hits} hit${fight.hits === 1 ? "" : "s"}`;
  return `Fight ${fight.index} · ${Math.max(0, lasted).toFixed(1)} s · ${hits} · ${amount(fight.damage)}`;
}

/** Who dealt the fight's damage, largest first: `Nitsa 75% · Zankou 25%`. */
export function shares(fight: FightLog): string {
  if (fight.damage <= 0) return "";
  return [...fight.dealt]
    .sort((a, b) => b.damage - a.damage)
    .map((dealt) => `${dealt.name} ${Math.round((dealt.damage / fight.damage) * 100)}%`)
    .join(" · ");
}

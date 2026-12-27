// The Fights page's figures: a stored fight's timeline broken down by
// character, attack, enemy and time.

import { amount, clock, perSecond } from "./combatLog";
import type { FightEntry, FightHit, FightSummary, FightView, RereadReport } from "./types";

const SECOND = 1_000_000;

/** When a fight ended; its start for the few whose end was never seen. */
export function endUs(fight: FightSummary): number {
  return fight.endedAtUs ?? fight.startedAtUs;
}

/**
 * Damage per second, of the whole team or of one character's `damage`, on
 * the clock the overlay's meter uses. Null when nothing was dealt.
 */
export function rate(fight: FightSummary, damage = fight.damage): number | null {
  if (damage <= 0) return null;
  const view: FightView = { ...fight, damage, actions: [] };
  return perSecond(view, endUs(fight));
}

/** A rate as text, with a dash for none. */
export function rateAmount(value: number | null): string {
  return value === null ? "–" : amount(value);
}

/** A share of the whole: `42%`, `<1%`. */
export function percent(part: number, whole: number): string {
  if (part <= 0 || whole <= 0) return "0%";
  const share = (part / whole) * 100;
  return share < 1 ? "<1%" : `${Math.round(share)}%`;
}

/** The hits by the player's characters, in the order they came. */
export function playerHits(entries: readonly FightEntry[]): (FightHit & { atUs: number })[] {
  return entries.filter((entry) => entry.kind === "hit").filter((hit) => hit.byPlayer);
}

/** What the game calls the damage, else the section the attacker was in. */
export function attackName(hit: FightHit): string {
  return hit.dealtBy ?? hit.after ?? "Unknown attack";
}

export interface AttackRow {
  attacker: string;
  attack: string;
  damage: number;
  hits: number;
  average: number;
  biggest: number;
}

/** Each character's attacks, most damage first. */
export function attackRows(hits: readonly FightHit[]): AttackRow[] {
  const rows = new Map<string, AttackRow>();
  for (const hit of hits) {
    const attack = attackName(hit);
    const key = `${hit.attacker}\n${attack}`;
    let row = rows.get(key);
    if (!row) {
      row = { attacker: hit.attacker, attack, damage: 0, hits: 0, average: 0, biggest: 0 };
      rows.set(key, row);
    }
    row.damage += hit.damage;
    row.hits += 1;
    row.average = row.damage / row.hits;
    row.biggest = Math.max(row.biggest, hit.damage);
  }
  return [...rows.values()].sort((a, b) => b.damage - a.damage);
}

export interface EnemyRow {
  name: string;
  damage: number;
  hits: number;
  defeated: boolean;
  /** What it was hit by, most damage first. */
  attacks: AttackRow[];
}

/** The enemies the player's characters hit, most damage first. */
export function enemyRows(hits: readonly FightHit[]): EnemyRow[] {
  const byEnemy = new Map<string, FightHit[]>();
  for (const hit of hits) {
    const its = byEnemy.get(hit.target);
    if (its) its.push(hit);
    else byEnemy.set(hit.target, [hit]);
  }
  return [...byEnemy]
    .map(([name, its]) => ({
      name,
      damage: its.reduce((sum, hit) => sum + hit.damage, 0),
      hits: its.length,
      defeated: its.some((hit) => hit.defeated),
      attacks: attackRows(its),
    }))
    .sort((a, b) => b.damage - a.damage);
}

/** A stretch of time, in microseconds since the fight's start. */
export interface Span {
  fromUs: number;
  toUs: number;
}

/** When the game had hidden its own interface, within the fight. */
export function hiddenSpans(fight: FightSummary, entries: readonly FightEntry[]): Span[] {
  const lengthUs = endUs(fight) - fight.startedAtUs;
  const changes = entries.filter((entry) => entry.kind === "interface");
  // A fight that began with the interface hidden has no line for that hide:
  // its first change is the return, or there is none.
  const hiddenAtStart = changes[0] ? changes[0].shown : (fight.pausedUs ?? 0) > 0;
  let since = hiddenAtStart ? 0 : null;
  const spans: Span[] = [];
  const close = (toUs: number) => {
    const span = { fromUs: Math.max(0, since ?? 0), toUs: Math.min(lengthUs, toUs) };
    if (since !== null && span.toUs > span.fromUs) spans.push(span);
    since = null;
  };
  for (const change of changes) {
    const atUs = change.atUs - fight.startedAtUs;
    if (change.shown) close(atUs);
    else since ??= atUs;
  }
  close(lengthUs);
  return spans;
}

/** Widths a chart column can stand for. */
const BUCKETS_US = [0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300].map((s) => s * SECOND);
/** Most columns a chart draws. */
const MAX_COLUMNS = 60;

export interface DamageColumn extends Span {
  /** Damage by character, in the order of `names`. */
  damage: number[];
  total: number;
}

export interface DamageOverTime {
  bucketUs: number;
  columns: DamageColumn[];
}

/** Damage by time and character: `names` gives the characters' order. */
export function damageOverTime(
  fight: FightSummary,
  hits: readonly (FightHit & { atUs: number })[],
  names: readonly string[],
): DamageOverTime {
  // A hit can be confirmed a moment after the fight's end.
  const lastUs = Math.max(endUs(fight), hits.at(-1)?.atUs ?? 0);
  const lengthUs = Math.max(1, lastUs - fight.startedAtUs);
  const bucketUs =
    BUCKETS_US.find((width) => lengthUs / width <= MAX_COLUMNS) ??
    Math.ceil(lengthUs / MAX_COLUMNS / SECOND) * SECOND;
  const columns: DamageColumn[] = Array.from(
    { length: Math.ceil(lengthUs / bucketUs) },
    (_, index) => ({
      fromUs: index * bucketUs,
      toUs: Math.min(lengthUs, (index + 1) * bucketUs),
      damage: names.map(() => 0),
      total: 0,
    }),
  );
  for (const hit of hits) {
    const index = Math.floor((hit.atUs - fight.startedAtUs) / bucketUs);
    const column = columns[Math.min(columns.length - 1, Math.max(0, index))];
    const who = names.indexOf(hit.attacker);
    if (!column) continue;
    if (who >= 0) column.damage[who] = (column.damage[who] ?? 0) + hit.damage;
    column.total += hit.damage;
  }
  return { bucketUs, columns };
}

/** Round times for an axis of `lengthUs`, from 0, at most `most` steps apart. */
export function timeTicks(lengthUs: number, most = 8): number[] {
  const steps = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600].map((s) => s * SECOND);
  const step = steps.find((width) => lengthUs / width <= most) ?? Math.ceil(lengthUs / most);
  const ticks: number[] = [];
  for (let at = 0; at <= lengthUs; at += step) ticks.push(at);
  return ticks;
}

/** A length of a few seconds: `0.5 s`, `2 s`. */
export function secondsText(us: number): string {
  const seconds = us / SECOND;
  return `${Number(seconds.toFixed(2))} s`;
}

export type TimelineFilter = "all" | "input" | "skill" | "hit";

/** The lines of a timeline one filter shows. "Hits" keeps the enemies' too. */
export function timelineLines(
  entries: readonly FightEntry[],
  filter: TimelineFilter,
): readonly FightEntry[] {
  return filter === "all" ? entries : entries.filter((entry) => entry.kind === filter);
}

/** The first line at or after `atUs`; the last one when there is none. */
export function lineAt(lines: readonly FightEntry[], atUs: number): number {
  const index = lines.findIndex((line) => line.atUs >= atUs);
  return index < 0 ? Math.max(0, lines.length - 1) : index;
}

/** The enemy that took the most, and how many more there were. */
export function mainEnemy(fight: FightSummary): { name: string; others: number } | null {
  const [first, ...others] = fight.enemies;
  return first ? { name: first.name, others: others.length } : null;
}

/** The local day a fight was on: `Today`, `Yesterday` or the date with its weekday. */
export function dayLabel(atUs: number, nowUs: number): string {
  const day = new Date(atUs / 1_000);
  const today = new Date(nowUs / 1_000);
  const same = (a: Date, b: Date) => a.toDateString() === b.toDateString();
  if (same(day, today)) return "Today";
  const before = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (same(day, before)) return "Yesterday";
  return day.toLocaleDateString("en-GB", {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
  });
}

const count = (value: number, one: string) => `${amount(value)} ${one}${value === 1 ? "" : "s"}`;

/** What reading one fight again came to. */
export function rereadText(report: RereadReport, id: number): string | null {
  const read = report.read.find((one) => one.id === id);
  if (read) {
    if (read.hitsBefore === read.hitsAfter && read.damageBefore === read.damageAfter) {
      return "Read again: the same hits and damage as before. Names may have changed.";
    }
    return `Read again: ${count(read.hitsAfter, "hit")} and ${amount(read.damageAfter)} damage, before ${count(read.hitsBefore, "hit")} and ${amount(read.damageBefore)}.`;
  }
  const failed = report.failed.find((one) => one.id === id);
  return failed ? `Not read again: ${failed.reason}.` : null;
}

/** What reading every fight again came to. */
export function rereadAllText(report: RereadReport): string {
  const changed = report.read.filter(
    (one) => one.hitsBefore !== one.hitsAfter || one.damageBefore !== one.damageAfter,
  ).length;
  const read = `${count(report.read.length, "fight")} read again, ${amount(changed)} with other figures than before.`;
  if (report.failed.length === 0) return read;
  return `${read} ${amount(report.failed.length)} left as they were.`;
}

/** `0:12` for a chart's axis and tooltip, with tenths for a fight of seconds. */
export function chartTime(us: number, bucketUs: number): string {
  if (bucketUs >= SECOND) return clock(us);
  return `${clock(us)}.${String(Math.floor((us % SECOND) / 10_000)).padStart(2, "0")}`;
}

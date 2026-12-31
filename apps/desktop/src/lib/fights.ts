// The Fights page's figures: a stored fight's timeline broken down by
// character, attack, enemy and time.

import { amount, breakAmount, perSecond } from "./combatLog";
import {
  type Hit,
  isBreakDamage,
  type ReactionName,
  reactionOf,
  SLOT_NAMES,
  type Slot,
  slotOf,
} from "./fightMap";
import { formatClock } from "./format";
import { placeLabel } from "./overlay";
import type {
  BreakTaken,
  FightEntry,
  FightHit,
  FightSummary,
  RereadReport,
  ShownVideo,
  StoredFight,
} from "./types";

const SECOND = 1_000_000;

/** When a fight ended; its start for the few whose end was never seen. */
export function endUs(fight: FightSummary): number {
  return fight.endedAtUs ?? fight.startedAtUs;
}

/**
 * Damage per second, of the whole team or of one character's `damage`, on
 * the clock the overlay's meter uses. Null when nothing was dealt, and when
 * the end was never seen: over what time is not known then.
 */
export function rate(fight: FightSummary, damage = fight.damage): number | null {
  if (damage <= 0 || fight.endedAtUs === null) return null;
  return perSecond({ ...fight, damage }, endUs(fight));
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
  const reaction = reactionOf(hit);
  if (reaction) return reaction;
  if (isBreakDamage(hit)) return "Break damage";
  return hit.dealtBy ?? hit.after ?? "Unknown attack";
}

const HOUR_US = 3_600_000_000;

/** What "Show in Explorer" did, for the line under a fight's buttons. */
export function shownText(shown: ShownVideo): string {
  if (shown.small === null) {
    return `No small copy to send was made: ${shown.problem ?? "no reason given"}.`;
  }
  const size = `${(shown.smallBytes / 1_048_576).toFixed(1)} MB`;
  return shown.made
    ? `Made a small copy to send, ${size}: ${shown.small}.`
    : `The small copy to send is ${shown.small}, ${size}.`;
}

/** What will become of a fight's video, for the line next to its buttons. */
export function videoFate(
  fight: { locked: boolean; videoKeptUntilUs: number | null },
  nowUs: number,
): string {
  if (fight.locked) return "Its video is kept";
  if (fight.videoKeptUntilUs === null) return "Videos are kept for good";
  const hours = Math.floor((fight.videoKeptUntilUs - nowUs) / HOUR_US);
  if (hours < 1) return "Its video is deleted within the hour";
  if (hours < 24) return `Its video is deleted in ${hours} ${hours === 1 ? "hour" : "hours"}`;
  const days = Math.floor(hours / 24);
  return `Its video is deleted in ${days} ${days === 1 ? "day" : "days"}`;
}

/** The choices for how long videos are kept, in days; null keeps them for good. */
export const KEEP_DAYS: readonly (number | null)[] = [1, 3, 7, 14, 30, null];

export function keepDaysName(days: number | null): string {
  if (days === null) return "Never";
  return days === 1 ? "After 1 day" : `After ${days} days`;
}

/** Critical hits among the hits that rolled for one. */
export interface Rolls {
  rolled: number;
  critical: number;
}

/** `64%` of the hits that rolled were critical; a dash when none rolled. */
export function critText({ rolled, critical }: Rolls): string {
  return rolled > 0 ? `${Math.round((critical / rolled) * 100)}%` : "–";
}

/** The same in words that do not make much of a few hits: `6 of 8`, then `64%`. */
export function critCount(rolls: Rolls): string {
  if (rolls.rolled === 0 || rolls.rolled >= 20) return critText(rolls);
  return `${rolls.critical} of ${rolls.rolled}`;
}

function roll(into: Rolls, hit: FightHit) {
  if (hit.critical === undefined) return;
  into.rolled += 1;
  if (hit.critical) into.critical += 1;
}

/** What a hit did to a Break bar: `Break -0.9 to 68.18 of 70`. */
export function breakText(bar: BreakTaken): string {
  const of = bar.max === null ? "" : ` of ${breakAmount(bar.max)}`;
  const shared = bar.hits > 1 ? ` (with ${bar.hits - 1} more)` : "";
  const taken = bar.taken === null ? "Break" : `Break -${breakAmount(bar.taken)}${shared}`;
  return bar.emptied
    ? `${taken}, bar emptied: Broken`
    : `${taken} to ${breakAmount(bar.left)}${of}`;
}

/** What a skill call did, in the player's words, as far as its section says. */
export function callText(section: string | null): string {
  if (!section) return "started something unnamed";
  if (/^Appear/.test(section)) return "came in";
  if (section === "DissolveMontage") return "left";
  if (!/Melee|Branch|Skill|QTE/.test(section)) return `started ${section}`;
  const slot = slotOf({ effect: null, after: section } as FightHit);
  const number = /\d+$/.exec(section)?.[0];
  if (!slot) return `started ${section}`;
  if (slot === "QTE") return "came in with the Support Skill";
  const name = /Branch/.test(section) ? "held basic attack" : SLOT_NAMES[slot].toLowerCase();
  return number ? `used ${name} (${number})` : `used ${name}`;
}

/** What was taken from Break bars, as a table cell; a dash for nothing. */
export function breakTakenText(taken: number): string {
  return taken > 0 ? breakAmount(taken) : "–";
}

export interface AttackRow extends Rolls {
  attacker: string;
  attack: string;
  /** The ability or the reaction it belongs to, for its picture. */
  slot: Slot | null;
  reaction: ReactionName | null;
  damage: number;
  hits: number;
  average: number;
  biggest: number;
  /** What its hits took from Break bars, and how many emptied one. */
  breakTaken: number;
  emptied: number;
}

/** Each character's attacks, most damage first. */
export function attackRows(hits: readonly FightHit[]): AttackRow[] {
  const rows = new Map<string, AttackRow>();
  for (const hit of hits) {
    const attack = attackName(hit);
    const key = `${hit.attacker}\n${attack}`;
    let row = rows.get(key);
    if (!row) {
      row = {
        attacker: hit.attacker,
        attack,
        slot: slotOf(hit),
        reaction: reactionOf(hit),
        damage: 0,
        hits: 0,
        average: 0,
        biggest: 0,
        rolled: 0,
        critical: 0,
        breakTaken: 0,
        emptied: 0,
      };
      rows.set(key, row);
    }
    roll(row, hit);
    row.breakTaken += hit.breakBar?.taken ?? 0;
    if (hit.breakBar?.emptied) row.emptied += 1;
    row.damage += hit.damage;
    row.hits += 1;
    row.average = row.damage / row.hits;
    row.biggest = Math.max(row.biggest, hit.damage);
  }
  return [...rows.values()].sort((a, b) => b.damage - a.damage);
}

export interface EnemyRow extends Rolls {
  name: string;
  damage: number;
  hits: number;
  defeated: boolean;
  /** What was taken from its Break bar, and how many times it was emptied. */
  breakTaken: number;
  emptied: number;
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
    .map(([name, its]) => {
      const attacks = attackRows(its);
      const sum = (pick: (row: AttackRow) => number) =>
        attacks.reduce((total, row) => total + pick(row), 0);
      return {
        name,
        damage: its.reduce((total, hit) => total + hit.damage, 0),
        hits: its.length,
        defeated: its.some((hit) => hit.defeated),
        rolled: sum((row) => row.rolled),
        critical: sum((row) => row.critical),
        breakTaken: sum((row) => row.breakTaken),
        emptied: sum((row) => row.emptied),
        attacks,
      };
    })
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

/** Round times for an axis of `lengthUs`, from 0, at most `most` steps apart. */
export function timeTicks(lengthUs: number, most = 8): number[] {
  const steps = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600].map((s) => s * SECOND);
  const step = steps.find((width) => lengthUs / width <= most) ?? Math.ceil(lengthUs / most);
  const ticks: number[] = [];
  for (let at = 0; at <= lengthUs; at += step) ticks.push(at);
  return ticks;
}

export type TimelineFilter = "all" | "input" | "skill" | "hit" | "buff";

/**
 * The lines of a timeline one filter shows. "Hits" keeps the enemies' too.
 * The buffs the game does not name (its cooldowns and counters) are left
 * out: `nte log` lists them.
 */
export function timelineLines(
  entries: readonly FightEntry[],
  filter: TimelineFilter,
): readonly FightEntry[] {
  const shown = entries.filter((entry) => entry.kind !== "buff" || entry.name !== null);
  if (filter === "all") return shown;
  return shown.filter((entry) => entry.kind === filter);
}

/** The first line at or after `atUs`; the last one when there is none. */
export function lineAt(lines: readonly FightEntry[], atUs: number): number {
  const index = lines.findIndex((line) => line.atUs >= atUs);
  return index < 0 ? Math.max(0, lines.length - 1) : index;
}

/** The place's own name, for a place that has one; the open world has none. */
function named(fight: FightSummary): string | null {
  const { place } = fight;
  if (!place || place.kind === "openWorld") return null;
  return place.name || placeLabel({ place, sinceUs: 0 });
}

/** A moment of a fight: `0:31.4`. */
export function moment(us: number): string {
  const tenths = Math.max(0, Math.round(us / 100_000));
  const seconds = String(Math.floor((tenths / 10) % 60)).padStart(2, "0");
  return `${Math.floor(tenths / 600)}:${seconds}.${tenths % 10}`;
}

/** When a fight was, short: `Today 08:09`, `25 Dec 21:14`. */
export function whenText(atUs: number, nowUs: number): string {
  const day = dayLabel(atUs, nowUs);
  const year = String(new Date(nowUs / 1_000).getFullYear());
  // "Friday, 25 December 2026" -> "25 Dec"
  const short = day
    .replace(/^\w+, /, "")
    .replace(` ${year}`, "")
    .replace(/^(\d+ [A-Z][a-z]{2})[a-z]*/, "$1");
  return `${short} ${formatClock(atUs).slice(0, 5)}`;
}

/** What to call a fight in a list: its one enemy, or where its many were. */
export function fightName(fight: FightSummary): string {
  const count = fight.enemies.length;
  if (count === 0) return "No damage dealt";
  if (count === 1) return fight.enemies[0]?.name ?? "";
  return named(fight) ?? `${count} enemies`;
}

/** How a fight went, in one line: `Nestbound Bird defeated in 1m 08s`. */
export function outcome(fight: FightSummary, length: string): string {
  const count = fight.enemies.length;
  const defeated = fight.enemies.filter((enemy) => enemy.defeated).length;
  const when = fight.endedAtUs === null ? ", end not seen" : ` in ${length}`;
  if (count === 0) return `No damage dealt${when}`;
  if (count === 1) {
    const name = fight.enemies[0]?.name ?? "";
    return defeated === 1 ? `${name} defeated${when}` : `${name} not defeated${when}`;
  }
  const place = named(fight);
  const which =
    defeated < count ? `${defeated} of ${count}` : count === 2 ? "both" : `all ${count}`;
  if (defeated === 0)
    return `${place ? `${place}: ` : ""}none of ${count} enemies defeated${when}`.replace(
      /^n/,
      "N",
    );
  const all = `${which} enemies defeated${when}`;
  return place ? `${place}: ${all}` : `${all[0]?.toUpperCase()}${all.slice(1)}`;
}

/** What two fights must share to be compared: where they were, or whom they were against. */
function matchOf(fight: FightSummary): string | null {
  const { place, enemies } = fight;
  if (enemies.length === 0) return null;
  if (enemies.length === 1) return `enemy ${enemies[0]?.name}`;
  if (place && place.kind !== "openWorld") return `place ${JSON.stringify(place)}`;
  return `enemies ${enemies
    .map((enemy) => enemy.name.replace(/ \d+$/, ""))
    .sort()
    .join("\n")}`;
}

export interface Compared {
  id: number;
  startedAtUs: number;
  rate: number;
}

/** The other stored fights like this one, best rate first. */
export function fightsLike(
  fight: FightSummary,
  id: number,
  stored: readonly StoredFight[],
): Compared[] {
  const match = matchOf(fight);
  if (match === null) return [];
  return stored
    .filter((one) => one.id !== id && matchOf(one.fight) === match)
    .flatMap((one) => {
      const its = rate(one.fight);
      return its === null ? [] : [{ id: one.id, startedAtUs: one.fight.startedAtUs, rate: its }];
    })
    .sort((a, b) => b.rate - a.rate);
}

/** How a fight's rate does next to the others like it. */
export function verdict(own: number | null, others: readonly Compared[]): string | null {
  if (own === null) return null;
  const best = others[0];
  if (!best) return "Your first stored fight like this one";
  const count = others.length + 1;
  const apart = Math.round(Math.abs(own / best.rate - 1) * 100);
  const by = apart === 0 ? "level with" : `${apart}% ${own > best.rate ? "above" : "below"}`;
  return own > best.rate
    ? `Your best of ${count} fights like this one, ${by} the next best`
    : `${by[0]?.toUpperCase()}${by.slice(1)} your best of ${count} fights like this one`;
}

/** What the player's characters took from enemies. */
export function damageTaken(entries: readonly FightEntry[], team: readonly string[]) {
  const taken = entries
    .filter((entry): entry is Hit => entry.kind === "hit")
    .filter((hit) => !hit.byPlayer && team.includes(hit.target));
  return { damage: taken.reduce((sum, hit) => sum + hit.damage, 0), hits: taken.length };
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

/**
 * That some stored fights are not in the list; null when all are. Of a locked
 * one the video may not be known, so old videos stay for it.
 */
export function unreadableText(unreadable: number, locked: number): string | null {
  if (unreadable === 0) return null;
  const left =
    unreadable === 1
      ? "1 stored fight cannot be read and is not in this list. It is kept as it is."
      : `${amount(unreadable)} stored fights cannot be read and are not in this list. They are kept as they are.`;
  if (locked === 0) return left;
  return unreadable === 1
    ? `${left} It is locked, so old videos that could be its are not deleted.`
    : `${left} Old videos that could belong to a locked one are not deleted.`;
}

/**
 * What a fight's record does not say of its hits, and what can be done about
 * it; null when nothing is missing.
 *
 * Mostly the version that stored it did not read this yet, but the record
 * does not say so: a hit that did not roll says nothing about being critical,
 * one that took nothing from a Break bar has no Break data, and some damage
 * has no known ability and no element. So this counts only when none of the
 * hits has an ability or an element, which were added last.
 */
export function lacksText(entries: readonly FightEntry[], hasCapture: boolean): string | null {
  const hits = playerHits(entries);
  if (hits.length === 0) return null;
  if (hits.some((hit) => hit.ability !== undefined || hit.element !== undefined)) return null;
  const rolls = hits.some((hit) => hit.critical !== undefined || hit.breakBar !== undefined);
  const missing = rolls
    ? "no ability or element of its hits"
    : "no critical hits, Break data, abilities or elements";
  const next = hasCapture
    ? 'If an older version stored it, "Read again" can add them.'
    : "Its capture is not there any more, so they cannot be added.";
  return `This fight's record has ${missing}. ${next}`;
}

const count = (value: number, one: string) => `${amount(value)} ${one}${value === 1 ? "" : "s"}`;

/** What reading one fight again came to. */
export function rereadText(report: RereadReport, id: number): string | null {
  const read = report.read.find((one) => one.id === id);
  if (read) {
    const kept =
      read.kept === 0
        ? ""
        : ` ${count(read.kept, "hit")} kept stored critical, Break, ability or element data that the capture no longer gives.`;
    if (read.hitsBefore === read.hitsAfter && read.damageBefore === read.damageAfter) {
      return `Read again: the same hits and damage as before. Names may have changed.${kept}`;
    }
    return `Read again: ${count(read.hitsAfter, "hit")} and ${amount(read.damageAfter)} damage, before ${count(read.hitsBefore, "hit")} and ${amount(read.damageBefore)}.${kept}`;
  }
  const failed = report.failed.find((one) => one.id === id);
  return failed ? `Not read again: ${failed.reason}.` : null;
}

/** What reading every fight again came to. */
export function rereadAllText(report: RereadReport): string {
  const changed = report.read.filter(
    (one) => one.hitsBefore !== one.hitsAfter || one.damageBefore !== one.damageAfter,
  ).length;
  const kept = report.read.filter((one) => one.kept > 0).length;
  const read = `${count(report.read.length, "fight")} read again, ${amount(changed)} with other figures than before.`;
  const parts = [read];
  if (kept > 0)
    parts.push(`${amount(kept)} kept stored hit data that the capture no longer gives.`);
  if (report.failed.length > 0) parts.push(`${amount(report.failed.length)} left as they were.`);
  return parts.join(" ");
}

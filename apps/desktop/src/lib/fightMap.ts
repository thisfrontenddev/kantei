// The Line map of a stored fight: who was on the field, what they cast, and
// which Esper Cycle reactions they set off. All of it is worked out from the
// fight's record; "The Fights page" in docs/decisions.md says how.

import { moment } from "./fights";
import type { FightBuff, FightEntry, FightHit, FightSummary } from "./types";

const SECOND = 1_000_000;

export type Hit = FightHit & { atUs: number };

/** The four abilities the game has a picture and a key for. */
export type Slot = "Melee" | "Skill" | "UltraSkill" | "QTE";

export const SLOT_NAMES: Record<Slot, string> = {
  Melee: "Basic attack",
  Skill: "Skill",
  UltraSkill: "Ultimate",
  QTE: "Support Skill",
};

/** Which ability a hit belongs to; null for what no ability deals. */
export function slotOf(hit: FightHit): Slot | null {
  if (reactionOf(hit) || isBreakDamage(hit)) return null;
  const name = hit.ability ?? hit.effect ?? hit.after;
  if (!name) return null;
  if (/QTE/.test(name)) return "QTE";
  if (/Ultra/.test(name)) return "UltraSkill";
  if (/Skill/.test(name)) return "Skill";
  return "Melee";
}

/** The damage a Broken enemy takes for being Broken. */
export const isBreakDamage = (hit: FightHit): boolean =>
  hit.effect !== null && /^Buff_Tenacity_damage$/i.test(hit.effect);

/** The names of the numbers the game gives its elements. */
const ELEMENTS: Record<number, string> = {
  0: "Normal",
  1: "Cosmos",
  2: "Anima",
  3: "Incantation",
  4: "Chaos",
  5: "Psyche",
  6: "Lakshana",
  7: "Mental",
  8: "True",
};

export function elementName(element: number | undefined): string | null {
  return element === undefined ? null : (ELEMENTS[element] ?? null);
}

export type ReactionName = "Scorch" | "Nova" | "Blossom" | "Hexed" | "Remora" | "Stain";

interface Rule {
  elements: readonly [string, string];
  /** How long the game's text says it lasts; null for one that does not say. */
  lastsUs: number | null;
  /** How long after its start its damage can still come. */
  reachUs: number;
  /** All of its damage comes at once, so later damage is another one's. */
  bursts?: true;
}

/** The game's two-element reactions (`nte kit` prints their texts). */
export const REACTIONS: Record<ReactionName, Rule> = {
  Scorch: {
    elements: ["Incantation", "Chaos"],
    lastsUs: 15 * SECOND,
    // The last of its hits comes up to a tick after the 15 s.
    reachUs: 16 * SECOND,
  },
  Nova: { elements: ["Chaos", "Psyche"], lastsUs: 5 * SECOND, reachUs: 6.5 * SECOND, bursts: true },
  Blossom: { elements: ["Cosmos", "Anima"], lastsUs: null, reachUs: 6 * SECOND },
  Hexed: { elements: ["Anima", "Incantation"], lastsUs: 12 * SECOND, reachUs: 0 },
  Remora: { elements: ["Lakshana", "Cosmos"], lastsUs: 5 * SECOND, reachUs: 0 },
  Stain: { elements: ["Psyche", "Lakshana"], lastsUs: 12 * SECOND, reachUs: 0 },
};

/** The reaction two elements make, whichever comes first. */
export function reactionBetween(a: string | null, b: string | null): ReactionName | null {
  if (!a || !b || a === b) return null;
  for (const [name, { elements }] of Object.entries(REACTIONS)) {
    if (elements.includes(a) && elements.includes(b)) return name as ReactionName;
  }
  return null;
}

/** The reaction whose damage a hit is, by the effect that dealt it. */
export function reactionOf(hit: Pick<FightHit, "effect">): ReactionName | null {
  const effect = hit.effect ?? "";
  if (/^(Buff|GE)_Reaction_5_/.test(effect)) return "Scorch";
  if (/^(Buff|GE)_Reaction_4_/.test(effect)) return "Nova";
  if (/^GE_ActorReaction_1_/.test(effect)) return "Blossom";
  return null;
}

/** A character's time on the field, from its switch in to the next. */
export interface Turn {
  who: string;
  fromUs: number;
  toUs: number;
  /** It came in casting its Support Skill: an Esper Cycle was set off. */
  support: boolean;
}

/** A skill call this soon after a switch can still be the previous character's. */
const GRACE_US = 1 * SECOND;

/**
 * Who was on the field when. The game client starts sections for the
 * character that is played, with three exceptions: the one that leaves
 * dissolves, a call or two of its comes late, and some characters take part
 * from off the field ("XieTong" in the game's files).
 */
export function turnsOf(fight: FightSummary, entries: readonly FightEntry[], endUs: number) {
  const turns: Turn[] = [];
  const enter = (who: string, atUs: number, arrives: boolean, support: boolean) => {
    const last = turns.at(-1);
    if (last?.who === who) {
      last.support ||= support;
      return;
    }
    if (last && !arrives && atUs - last.fromUs < GRACE_US) return;
    const fromUs = last ? Math.max(last.fromUs, atUs) : fight.startedAtUs;
    if (last) last.toUs = fromUs;
    turns.push({ who, fromUs, toUs: endUs, support });
  };
  const calls = entries.filter((entry) => entry.kind === "skill");
  if (calls.some((call) => call.character !== null)) {
    for (const call of calls) {
      if (call.character === null || call.atUs > endUs) continue;
      if (call.section === "DissolveMontage" || call.ability?.includes("XieTong")) continue;
      const support = call.section === "QTE" || (call.ability?.includes("QTE") ?? false);
      const arrives = support || (call.section?.startsWith("Appear") ?? false);
      enter(call.character, call.atUs, arrives, support);
    }
    return turns;
  }
  // No skill calls: the game reports hits under the character on the field.
  for (const entry of entries) {
    if (entry.kind !== "hit" || !entry.byPlayer || slotOf(entry) === null) continue;
    enter(entry.reportedBy ?? entry.attacker, entry.atUs, false, false);
  }
  return turns;
}

/** One use of an ability, as far as its hits tell: they came close together. */
export interface Cast {
  who: string;
  slot: Slot;
  fromUs: number;
  toUs: number;
  damage: number;
  hits: Hit[];
}

/** Hits of one attack further apart than this are two casts. */
const CAST_GAP_US = 1.2 * SECOND;
/** Damage over time never pauses: a cast is told anew after this long. */
const CAST_LONGEST_US = 4 * SECOND;

export function castsOf(hits: readonly Hit[]): Cast[] {
  const casts: Cast[] = [];
  const open = new Map<string, Cast>();
  for (const hit of hits) {
    const slot = slotOf(hit);
    if (!slot) continue;
    const key = `${hit.attacker}\n${slot}\n${hit.dealtBy}`;
    const cast = open.get(key);
    if (cast && hit.atUs - cast.toUs <= CAST_GAP_US && hit.atUs - cast.fromUs <= CAST_LONGEST_US) {
      cast.toUs = hit.atUs;
      cast.damage += hit.damage;
      cast.hits.push(hit);
      continue;
    }
    const made: Cast = {
      who: hit.attacker,
      slot,
      fromUs: hit.atUs,
      toUs: hit.atUs,
      damage: hit.damage,
      hits: [hit],
    };
    open.set(key, made);
    casts.push(made);
  }
  return casts.sort((a, b) => a.fromUs - b.fromUs);
}

/** One buff on a character of the team, as long as it was on. */
export interface BuffSpan {
  /** What the game calls it. */
  name: string;
  who: string;
  class: string | null;
  desc: string | null;
  /** When it was put on: before the fight's start for one on since before. */
  fromUs: number;
  /** Where its bar ends: its removal, the end of its duration, or the fight's. */
  toUs: number;
  /** How long it lasts by itself; null for one that lasts until removed. */
  durationUs: number | null;
  stacks: number | null;
  /** When its character left the view with it still on; null when not. */
  goneUs: number | null;
  /**
   * How the end is known: `seen` when the server removed it then, `duration`
   * when only its duration says so (a guess), `gone` when its character left
   * the view with it on (a guess: the bar runs to the fight's end), `fight`
   * when it was on at the fight's end.
   */
  end: "seen" | "duration" | "gone" | "fight";
}

/**
 * The buffs of a fight that the map shows: those the game names, on a
 * character, on the field or not, that were on during the fight. The inner
 * effects of the game (cooldowns, counters) have no name and stay off the
 * map; so do buffs on the enemies.
 */
export function buffsOf(
  entries: readonly FightEntry[],
  startedAtUs: number,
  endUs: number,
): BuffSpan[] {
  const spans: BuffSpan[] = [];
  for (const entry of entries) {
    if (entry.kind !== "buff" || entry.name === null || entry.character === null) continue;
    if (entry.atUs >= endUs) continue;
    const span = spanOf(entry, entry.name, entry.character, endUs);
    // One that was over before the fight started, in the seconds that
    // lead to it, was not on in it.
    if (span.toUs <= startedAtUs) continue;
    spans.push(span);
  }
  return spans;
}

function spanOf(entry: FightBuff, name: string, who: string, endUs: number): BuffSpan {
  let end: BuffSpan["end"] = "fight";
  let toUs = endUs;
  const goneUs = entry.goneUs ?? null;
  // Put on again, its duration counts from then.
  const sinceUs = entry.refreshedUs ?? entry.atUs;
  if (entry.endedUs !== null && entry.endedUs <= endUs) {
    end = "seen";
    toUs = Math.max(entry.atUs, entry.endedUs);
  } else if (
    entry.endedUs === null &&
    entry.durationUs !== null &&
    sinceUs + entry.durationUs < endUs
  ) {
    end = "duration";
    toUs = Math.max(entry.atUs, sinceUs + entry.durationUs);
  } else if (entry.endedUs === null && goneUs !== null && goneUs < endUs) {
    end = "gone";
  }
  return {
    name,
    who,
    class: entry.class,
    desc: entry.desc ?? null,
    fromUs: entry.atUs,
    toUs,
    durationUs: entry.durationUs,
    stacks: entry.stacks,
    goneUs,
    end,
  };
}

/** The buffs of one name on one character: one row of the map. */
export interface BuffRow {
  key: string;
  name: string;
  who: string;
  spans: BuffSpan[];
}

/** The map shows this many buffs at most: the ones on for the longest. */
export const MAX_BUFF_ROWS = 6;

/**
 * The rows of the map's buffs: one for each name on each character, in the
 * order they first came on. When there are more than [`MAX_BUFF_ROWS`], the
 * ones on for the longest during the fight are kept, and `more` counts the
 * rest.
 */
export function buffRows(
  spans: readonly BuffSpan[],
  startedAtUs: number,
): { rows: BuffRow[]; more: number } {
  const byKey = new Map<string, BuffRow>();
  for (const span of spans) {
    const key = `${span.who}\n${span.name}`;
    const row = byKey.get(key) ?? { key, name: span.name, who: span.who, spans: [] };
    row.spans.push(span);
    byKey.set(key, row);
  }
  const on = (row: BuffRow) =>
    row.spans.reduce((sum, span) => sum + span.toUs - Math.max(span.fromUs, startedAtUs), 0);
  const kept = [...byKey.values()]
    .sort((a, b) => on(b) - on(a))
    .slice(0, MAX_BUFF_ROWS)
    .sort((a, b) => (a.spans[0]?.fromUs ?? 0) - (b.spans[0]?.fromUs ?? 0));
  return { rows: kept, more: byKey.size - kept.length };
}

/** How long a buff lasts by itself: "15 s", or "Until removed". */
export function lastsText(span: BuffSpan): string {
  if (span.durationUs === null) return "Until removed";
  return `${Math.round(span.durationUs / SECOND)} s`;
}

/** Whether a buff's end is worked out, not seen. */
export const isGuessedEnd = (span: BuffSpan): boolean =>
  span.end === "duration" || span.end === "gone";

/** How a buff's end is known, with a guess marked as one. */
export function buffEndText(span: BuffSpan, startedAtUs = 0): string {
  if (span.end === "seen") return "Its removal was seen";
  if (span.end === "duration") {
    return `Most likely after ${lastsText(span)}, its duration: the removal was not seen`;
  }
  if (span.end === "gone" && span.goneUs !== null) {
    const left = moment(span.goneUs - startedAtUs);
    return `Not seen after ${left}, when ${span.who} left the view: most likely still on`;
  }
  return "On at the fight's end";
}

/** One reaction on the enemy. */
export interface Reaction {
  name: ReactionName;
  fromUs: number;
  toUs: number;
  /** The switch that set it off; null when none was seen. */
  switch: { from: string; to: string } | null;
  /** That switch came with a Support Skill, which only an Esper Cycle casts. */
  sure: boolean;
  hits: Hit[];
  damage: number;
  /**
   * `seen` when its damage shows how long it lasted; `text` when only the
   * game's description does.
   */
  length: "seen" | "text";
}

interface Switch {
  atUs: number;
  from: string;
  to: string;
  reaction: ReactionName;
  support: boolean;
}

/**
 * The reactions of a fight. A switch between two elements that react sets one
 * off for certain when the character that comes in casts its Support Skill.
 * Some come in without one: then the reaction counts only when its damage
 * follows. Damage without such a switch is a reaction nobody was seen to set
 * off, such as one a passive applies again.
 */
export function reactionsOf(
  turns: readonly Turn[],
  hits: readonly Hit[],
  elementOf: (name: string) => string | null,
  endUs: number,
): Reaction[] {
  const switches: Switch[] = [];
  turns.forEach((turn, index) => {
    const before = turns[index - 1];
    const reaction = before && reactionBetween(elementOf(before.who), elementOf(turn.who));
    if (!before || !reaction) return;
    switches.push({
      atUs: turn.fromUs,
      from: before.who,
      to: turn.who,
      reaction,
      support: turn.support,
    });
  });

  const reactions: Reaction[] = [];
  for (const name of Object.keys(REACTIONS) as ReactionName[]) {
    const { reachUs, lastsUs, bursts } = REACTIONS[name];
    const own = switches.filter((one) => one.reaction === name);
    const its = hits.filter((hit) => reactionOf(hit) === name);
    const started: Reaction[] = [];
    const start = (atUs: number, by: Switch | null) => {
      const made: Reaction = {
        name,
        fromUs: atUs,
        toUs: atUs,
        switch: by && { from: by.from, to: by.to },
        sure: by?.support ?? false,
        hits: [],
        damage: 0,
        length: "text",
      };
      started.push(made);
      return made;
    };
    const used = new Set<Switch>();
    let latest: Reaction | undefined;
    // Certain ones first come first: walk switches and hits together.
    let next = 0;
    const take = (untilUs: number) => {
      for (let one = own[next]; one && one.atUs <= untilUs; one = own[++next]) {
        if (!one.support) continue;
        used.add(one);
        latest = start(one.atUs, one);
      }
    };
    for (const hit of its) {
      take(hit.atUs);
      const firstUs = latest?.hits[0]?.atUs;
      const over = bursts && firstUs !== undefined && hit.atUs - firstUs > SECOND;
      if (!latest || over || hit.atUs - latest.fromUs > reachUs) {
        const by = own.findLast(
          (one) => !used.has(one) && one.atUs <= hit.atUs && hit.atUs - one.atUs <= reachUs,
        );
        if (by) used.add(by);
        latest = start(by?.atUs ?? hit.atUs, by ?? null);
      }
      latest.hits.push(hit);
      latest.damage += hit.damage;
    }
    take(endUs);
    started.sort((a, b) => a.fromUs - b.fromUs);
    started.forEach((reaction, index) => {
      const lastHitUs = reaction.hits.at(-1)?.atUs;
      reaction.length = lastHitUs === undefined ? "text" : "seen";
      const until = started[index + 1]?.fromUs ?? endUs;
      const asTold = reaction.fromUs + (lastsUs ?? SECOND);
      reaction.toUs = Math.max(
        reaction.fromUs,
        Math.min(lastHitUs ?? asTold, Math.max(until, lastHitUs ?? 0)),
      );
    });
    reactions.push(...started);
  }
  return reactions.sort((a, b) => a.fromUs - b.fromUs);
}

/** A switch between two characters that set no reaction off. */
export interface Quiet {
  atUs: number;
  from: string;
  to: string;
  /** What their elements could have made; null when they do not react. */
  could: ReactionName | null;
}

export function quietSwitches(
  turns: readonly Turn[],
  reactions: readonly Reaction[],
  elementOf: (name: string) => string | null,
): Quiet[] {
  return turns.slice(1).flatMap((turn, index) => {
    const from = turns[index]?.who;
    if (!from) return [];
    const its = (one: Reaction) =>
      one.fromUs === turn.fromUs && one.switch?.from === from && one.switch.to === turn.who;
    if (reactions.some(its)) return [];
    const could = reactionBetween(elementOf(from), elementOf(turn.who));
    return [{ atUs: turn.fromUs, from, to: turn.who, could }];
  });
}

/** Why a switch set nothing off, as far as the capture and the rules tell. */
export function quietText(quiet: Quiet, elementOf: (name: string) => string | null): string {
  const [from, to] = [elementOf(quiet.from), elementOf(quiet.to)];
  if (!from || !to) return "The element of one of them is not known.";
  if (from === to) return `Both are ${from}. Two of the same element do not react.`;
  if (!quiet.could) return `${from} and ${to} do not react with each other.`;
  return `${from} and ${to} make ${quiet.could}, but it did not come: no Support Skill was seen. Most likely the Cycle gauge was not full.`;
}

/** Why a reaction is not there any more, in words. */
export function endText(reaction: Reaction, endUs: number): string {
  const { lastsUs } = REACTIONS[reaction.name];
  const lasted = reaction.toUs - reaction.fromUs;
  const seconds = lastsUs === null ? "" : `${lastsUs / SECOND} s`;
  if (reaction.length === "text") {
    if (reaction.toUs >= endUs - SECOND / 2) return "The fight ended first";
    return lastsUs === null ? "Not seen" : `After ${seconds}, by the game's text`;
  }
  if (reaction.name === "Nova") return "Burst";
  if (lastsUs !== null && reaction.switch && lasted >= lastsUs - 1.5 * SECOND) {
    return `Ran out after ${seconds}`;
  }
  if (reaction.toUs >= endUs - 1.5 * SECOND) return "The fight ended first";
  return "Its last hit";
}

/** The damage types of some hits: `Incantation`, `Mental and Chaos`; null when not read. */
export function typesText(hits: readonly FightHit[]): string | null {
  const names = new Set<string>();
  for (const hit of hits) {
    const name = elementName(hit.element);
    if (name) names.add(name);
  }
  return names.size > 0 ? [...names].join(" and ") : null;
}

/** When Nova and Scorch were on the enemy together, which the game calls Discord. */
export function discords(reactions: readonly Reaction[]): { fromUs: number; toUs: number }[] {
  const of = (name: ReactionName) => reactions.filter((one) => one.name === name && one.switch);
  return of("Nova").flatMap((nova) =>
    of("Scorch").flatMap((scorch) => {
      const fromUs = Math.max(nova.fromUs, scorch.fromUs);
      const toUs = Math.min(nova.toUs, scorch.toUs);
      return toUs > fromUs ? [{ fromUs, toUs }] : [];
    }),
  );
}

/** An enemy's Break bar running out, and the damage being Broken did. */
export interface Break {
  atUs: number;
  targets: string[];
  damage: number;
  /** Whom that damage counts for. */
  by: string[];
}

/** The game deals Break damage within this long of the bar running out. */
const BREAK_US = 1.5 * SECOND;

export function breaksOf(hits: readonly Hit[]): Break[] {
  const breaks: Break[] = [];
  for (const hit of hits) {
    const damage = isBreakDamage(hit) ? hit.damage : 0;
    if (!hit.breakBar?.emptied && !isBreakDamage(hit)) continue;
    const last = breaks.at(-1);
    let one = last && hit.atUs - last.atUs <= BREAK_US ? last : undefined;
    if (!one) {
      one = { atUs: hit.atUs, targets: [], damage: 0, by: [] };
      breaks.push(one);
    }
    one.damage += damage;
    if (!one.targets.includes(hit.target)) one.targets.push(hit.target);
    if (damage > 0 && !one.by.includes(hit.attacker)) one.by.push(hit.attacker);
  }
  return breaks;
}

/** Some casts drawn as one circle, because there is no room for each. */
export interface Stop {
  who: string;
  /** The ability that dealt the most of it. */
  slot: Slot;
  casts: Cast[];
  damage: number;
  x: number;
  r: number;
}

export const STOP_RADIUS = { min: 10, max: 23 };

/**
 * Circles for one character's line: their area grows with their damage, and
 * two that would cover each other become one.
 */
export function stopsOf(casts: readonly Cast[], most: number, x: (atUs: number) => number): Stop[] {
  const radius = (damage: number) =>
    STOP_RADIUS.min +
    (STOP_RADIUS.max - STOP_RADIUS.min) * Math.sqrt(Math.min(1, damage / Math.max(1, most)));
  const make = (group: Cast[]): Stop => {
    const damage = group.reduce((sum, cast) => sum + cast.damage, 0);
    const main = group.reduce((a, b) => (b.damage > a.damage ? b : a));
    return {
      who: main.who,
      slot: main.slot,
      casts: group,
      damage,
      x: x(main.fromUs),
      r: radius(damage),
    };
  };
  const stops: Stop[] = [];
  for (const cast of casts) {
    let stop = make([cast]);
    for (let last = stops.at(-1); last; last = stops.at(-1)) {
      if (Math.abs(stop.x - last.x) >= (last.r + stop.r) * 0.8) break;
      stops.pop();
      stop = make([...last.casts, ...stop.casts]);
    }
    stops.push(stop);
  }
  return stops;
}

/** The longest wait between two of the player's hits, cutscenes left out. */
export function longestWait(
  hits: readonly Hit[],
  hidden: readonly { fromUs: number; toUs: number }[],
  startedAtUs: number,
): { fromUs: number; lengthUs: number } | null {
  let longest: { fromUs: number; lengthUs: number } | null = null;
  for (let index = 1; index < hits.length; index++) {
    const from = (hits[index - 1]?.atUs ?? 0) - startedAtUs;
    const to = (hits[index]?.atUs ?? 0) - startedAtUs;
    const away = hidden.reduce(
      (sum, span) => sum + Math.max(0, Math.min(to, span.toUs) - Math.max(from, span.fromUs)),
      0,
    );
    const lengthUs = to - from - away;
    if (lengthUs > (longest?.lengthUs ?? 0)) longest = { fromUs: Math.max(0, from), lengthUs };
  }
  return longest;
}

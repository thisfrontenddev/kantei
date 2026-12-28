// Finding a stored fight: the search field's words and amounts, and the
// filters under it. Every one narrows what the others leave.

import { rate } from "./fights";
import type { FightSummary, StoredFight } from "./types";

export type ResultFilter = "any" | "all" | "some";
export type WhenFilter = "any" | "today" | "week" | "month";
export type VideoFilter = "any" | "video" | "locked";
export type FightSort = "newest" | "rate" | "damage";

export interface FightQuery {
  /** Words (characters, enemies, places) and amounts of total damage: `zankou 1M+`. */
  text: string;
  /** All of these dealt damage in it. */
  characters: string[];
  enemy: string | null;
  place: string | null;
  /** Total damage of at least this. */
  damage: number;
  result: ResultFilter;
  when: WhenFilter;
  video: VideoFilter;
  sort: FightSort;
}

export const NO_QUERY: FightQuery = {
  text: "",
  characters: [],
  enemy: null,
  place: null,
  damage: 0,
  result: "any",
  when: "any",
  video: "any",
  sort: "newest",
};

/** Whether a query leaves anything out; its order does not. */
export const narrows = (query: FightQuery): boolean =>
  query.text.trim() !== "" ||
  query.characters.length > 0 ||
  query.enemy !== null ||
  query.place !== null ||
  query.damage > 0 ||
  query.result !== "any" ||
  query.when !== "any" ||
  query.video !== "any";

export interface Asked {
  words: string[];
  /** Total damage, both ends included; null when no amount was typed. */
  damage: { from: number; to: number } | null;
}

const NUMBER = "(\\d[\\d.,]*)([km])?";
const AMOUNT = new RegExp(`^([<>]=?)?${NUMBER}([+-])?$`);
const RANGE = new RegExp(`^${NUMBER}-${NUMBER}$`);

function amountOf(digits: string, unit: string | undefined): number {
  // "1,000,000" is a million, "1,5" is one and a half.
  const plain = /^\d{1,3}(,\d{3})+(\.\d+)?$/.test(digits)
    ? digits.replaceAll(",", "")
    : digits.replace(",", ".");
  return Number.parseFloat(plain) * (unit === "m" ? 1e6 : unit === "k" ? 1e3 : 1);
}

const fold = (text: string) =>
  text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

/**
 * What the search field asks for. An amount is total damage: `1M` and `1M+`
 * are a million or more, `<500K` is less, `1M-2M` is between.
 */
export function readSearch(text: string): Asked {
  const words: string[] = [];
  let from = 0;
  let to = Number.POSITIVE_INFINITY;
  let some = false;
  const joined = fold(text)
    .replace(/([<>]=?)\s+(?=\d)/g, "$1")
    .replace(/(\d)\s+([km]\b)/g, "$1$2");
  for (const token of joined.split(/\s+/).filter(Boolean)) {
    const range = RANGE.exec(token);
    if (range?.[1] && range[3]) {
      // "1-2M" is from one million, not from one.
      const ends = [amountOf(range[1], range[2] ?? range[4]), amountOf(range[3], range[4])];
      from = Math.max(from, Math.min(...ends));
      to = Math.min(to, Math.max(...ends));
      some = true;
      continue;
    }
    const amount = AMOUNT.exec(token);
    if (!amount?.[2]) {
      words.push(token);
      continue;
    }
    const [, sign, digits, unit, after] = amount;
    const value = amountOf(digits, unit);
    // A bare small number is an amount still being typed.
    if (!sign && !unit && !after && value < 1_000) continue;
    if (sign === "<") to = Math.min(to, value - 1);
    else if (sign === "<=" || after === "-") to = Math.min(to, value);
    else from = Math.max(from, sign === ">" ? value + 1 : value);
    some = true;
  }
  return { words, damage: some ? { from, to } : null };
}

/** An enemy's name without the number that tells it from others of its kind. */
const kindOf = (name: string) => name.replace(/ \d+$/, "");

/** What kind of place it was in: `Anomaly Hunt`, `Open world`. */
export function placeKind(fight: FightSummary): string | null {
  const { place } = fight;
  if (!place) return null;
  if (place.kind === "openWorld") return "Open world";
  return place.category ?? place.name ?? place.id;
}

const placeName = ({ place }: FightSummary) =>
  place && place.kind !== "openWorld" ? (place.name ?? "") : "";

/** Midnight at the start of the day `days` before today. */
function dayStartUs(nowUs: number, days: number): number {
  const now = new Date(nowUs / 1_000);
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() - days).getTime() * 1_000;
}

const DAYS_BACK: Record<Exclude<WhenFilter, "any">, number> = { today: 0, week: 6, month: 29 };

/** The fights a query leaves, in its order. `fights` come newest first. */
export function findFights(
  fights: readonly StoredFight[],
  query: FightQuery,
  nowUs: number,
): StoredFight[] {
  const { words, damage } = readSearch(query.text);
  const sinceUs = query.when === "any" ? null : dayStartUs(nowUs, DAYS_BACK[query.when]);
  const found = fights.filter(({ fight, locked }) => {
    if (fight.damage < query.damage) return false;
    if (damage && (fight.damage < damage.from || fight.damage > damage.to)) return false;
    if (sinceUs !== null && fight.startedAtUs < sinceUs) return false;
    if (query.video === "video" && !fight.video) return false;
    if (query.video === "locked" && !locked) return false;
    if (query.enemy && !fight.enemies.some((one) => kindOf(one.name) === query.enemy)) return false;
    if (query.place && placeKind(fight) !== query.place) return false;
    if (query.result !== "any") {
      if (fight.enemies.length === 0) return false;
      const all = fight.enemies.every((one) => one.defeated);
      if (all !== (query.result === "all")) return false;
    }
    const names = fight.dealt.map((one) => one.name);
    if (!query.characters.every((name) => names.includes(name))) return false;
    if (words.length === 0) return true;
    const said = fold(
      [
        "",
        ...names,
        ...fight.enemies.map((one) => one.name),
        placeName(fight),
        placeKind(fight) ?? "",
      ].join(" "),
    );
    return words.every((word) => said.includes(` ${word}`));
  });
  if (query.sort === "damage") found.sort((a, b) => b.fight.damage - a.fight.damage);
  if (query.sort === "rate") {
    const rates = new Map(found.map((one) => [one.id, rate(one.fight) ?? 0]));
    found.sort((a, b) => (rates.get(b.id) ?? 0) - (rates.get(a.id) ?? 0));
  }
  return found;
}

/** What there is to filter by, the most seen first. */
export function choicesOf(fights: readonly StoredFight[]) {
  const ranked = (pick: (fight: FightSummary) => (string | null)[]) => {
    const seen = new Map<string, number>();
    for (const { fight } of fights) {
      for (const name of new Set(pick(fight))) {
        if (name) seen.set(name, (seen.get(name) ?? 0) + 1);
      }
    }
    return [...seen].sort((a, b) => b[1] - a[1]).map(([name]) => name);
  };
  return {
    characters: ranked((fight) => fight.dealt.map((one) => one.name)),
    enemies: ranked((fight) => fight.enemies.map((one) => kindOf(one.name))).sort(),
    places: ranked((fight) => [placeKind(fight)]),
  };
}

const round = (value: number) =>
  value >= 1e6
    ? `${Number((value / 1e6).toFixed(2))}M`
    : value >= 1e3
      ? `${Number((value / 1e3).toFixed(1))}K`
      : String(value);

/** How a typed amount was understood: `total damage 1M or more`. */
export function askedDamage(text: string): string | null {
  const { damage } = readSearch(text);
  if (!damage) return null;
  const { from, to } = damage;
  if (to === Number.POSITIVE_INFINITY) return `total damage ${round(from)} or more`;
  // "<500K" is kept as 499,999: say it as it was typed.
  const below = round(to % 10 === 9 ? to + 1 : to);
  return from > 0 ? `total damage ${round(from)} to ${below}` : `total damage up to ${below}`;
}

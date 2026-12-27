// Pure helpers for the Pulls page. The counting itself is done by the engine
// (crates/nte-engine/src/pulls.rs); this file only shapes it for display.

import type { PullEntry, PullRules, PullSummary, RewardKind, SRankPull } from "./types";

export type KindFilter = "all" | "character" | "arc" | "other";
export type RankFilter = "any" | "S" | "A" | "B";

export interface PullFilter {
  selector: number | null;
  kind: KindFilter;
  rank: RankFilter;
}

function kindMatches(kind: RewardKind, filter: KindFilter): boolean {
  if (filter === "all") return true;
  if (filter === "other") return kind === "item" || kind === "cosmetic";
  return kind === filter;
}

/** Entries of one kind of board that pass the kind and rank filters, order kept. */
export function filterEntries(entries: readonly PullEntry[], filter: PullFilter): PullEntry[] {
  return entries.filter(
    (entry) =>
      entry.selector === filter.selector &&
      kindMatches(entry.kind, filter.kind) &&
      (filter.rank === "any" || entry.rank === filter.rank),
  );
}

/** A line of the history table: an entry, or a note that entries may be missing. */
export type HistoryRow =
  { type: "entry"; key: string; entry: PullEntry } | { type: "gap"; key: string; atEnd: boolean };

/**
 * One board's entries (newest first) as table rows. A place where entries may
 * be missing gets its own row, whether or not the entries around it pass the
 * filters: a filtered list must not look more complete than it is.
 */
export function historyRows(
  boardEntries: readonly PullEntry[],
  filter: Pick<PullFilter, "kind" | "rank">,
): HistoryRow[] {
  const rows: HistoryRow[] = [];
  boardEntries.forEach((entry, index) => {
    // Counted from the oldest, so a row keeps its key as newer pulls arrive.
    const position = boardEntries.length - 1 - index;
    const shown =
      kindMatches(entry.kind, filter.kind) && (filter.rank === "any" || entry.rank === filter.rank);
    if (shown) rows.push({ type: "entry", key: `e${position}`, entry });
    if (!entry.gapBefore) return;
    const atEnd = position === 0;
    const last = rows.at(-1);
    // With the entries between filtered out, two notes in a row say no more than one.
    if (last?.type === "gap") last.atEnd ||= atEnd;
    else rows.push({ type: "gap", key: `g${position}`, atEnd });
  });
  return rows;
}

/** How much of the game's history is known here, and what would complete it. */
export interface SyncStatus {
  /** Nothing is known to be missing. */
  complete: boolean;
  /** What to open in game to fill in what is missing; null when nothing is. */
  advice: string | null;
}

export function syncStatus(
  summary: Pick<PullSummary, "gaps" | "olderMayExist" | "nextPage" | "lastPage">,
): SyncStatus {
  const complete = summary.gaps === 0 && !summary.olderMayExist;
  if (complete) return { complete, advice: null };
  const { nextPage, lastPage } = summary;
  let advice: string | null = null;
  if (nextPage !== null && lastPage !== null && lastPage > nextPage) {
    advice = `Open pages ${nextPage} to ${lastPage} of the history in game while a capture runs.`;
  } else if (nextPage !== null && lastPage === null) {
    advice = `Open the history in game from page ${nextPage} onwards while a capture runs.`;
  } else if (nextPage !== null) {
    advice = `Open page ${nextPage} of the history in game while a capture runs.`;
  }
  return { complete, advice };
}

/** How an entry was earned, in the game's words. */
export function originLabel(entry: Pick<PullEntry, "origin" | "roll">): string {
  switch (entry.origin) {
    case "dice":
      return `Dice ${entry.roll}`;
    case "pointsGift":
      return "Points Gift";
    case "chaseReward":
      return "Chase Reward";
    default:
      return `Unknown (${entry.roll})`;
  }
}

export interface PityStatus {
  /** Rolls left before the guarantee, at most. */
  remaining: number;
  /** The board's rate has gone up (the rule's "Modified" state). */
  rateUp: boolean;
  /** Progress towards the guarantee, 0 to 1. */
  fraction: number;
}

export function pityStatus(rollsSinceS: number, rules: PullRules): PityStatus {
  return {
    remaining: Math.max(0, rules.guarantee - rollsSinceS),
    rateUp: rollsSinceS >= rules.rateUpAfter,
    fraction: Math.min(1, rollsSinceS / rules.guarantee),
  };
}

/** Rolls left until the next Points Gift. */
export function pointsGiftIn(rollsSinceGift: number, rules: PullRules): number {
  return Math.max(0, rules.pointsGiftEvery - rollsSinceGift);
}

/** How the game's own counter stands to the one counted from the history. */
export type GameCheck =
  /** Both say the same. */
  | "same"
  /** The count is only a minimum, and the game's number is at or above it. */
  | "historyIncomplete"
  /** They differ, and the history was read after the login that gave the game's number. */
  | "rolledSince"
  /** They differ, and that login came after the history was last read. */
  | "historyBehind"
  /** They differ, with nothing to say which is newer. */
  | "differs";

export function checkAgainstGame(
  counted: { value: number; atLeast: boolean },
  game: number,
  times: { loginAtUs: number; historyReadAtUs: number | null },
): GameCheck {
  if (counted.value === game && !counted.atLeast) return "same";
  if (counted.atLeast && counted.value <= game) return "historyIncomplete";
  if (times.historyReadAtUs === null) return "differs";
  return times.historyReadAtUs > times.loginAtUs ? "rolledSince" : "historyBehind";
}

/** The check in words, to follow "The game's own counter said N at login (time): ". */
export function gameCheckText(check: GameCheck): string {
  switch (check) {
    case "same":
      return "the same as counted here.";
    case "historyIncomplete":
      return "that is the full count; the stored history is incomplete.";
    case "rolledSince":
      return "the history was read later, so the difference is probably rolls made after that login.";
    case "historyBehind":
      return "that login is newer than the stored history. Open page 1 of the history in game to catch up.";
    default:
      return "the two disagree; entries may be missing from the stored history.";
  }
}

/**
 * Mean dice rolls per S-rank character, over the stretches the history holds
 * in full. Null when there is none.
 */
export function averageRolls(pulls: readonly SRankPull[]): { mean: number; count: number } | null {
  const complete = pulls.filter((pull) => !pull.open && pull.origin === "dice");
  if (complete.length === 0) return null;
  const total = complete.reduce((sum, pull) => sum + pull.rolls, 0);
  return { mean: total / complete.length, count: complete.length };
}

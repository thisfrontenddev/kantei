import { describe, expect, it } from "vitest";
import { createMockBackend } from "./mock";
import {
  averageRolls,
  checkAgainstGame,
  filterEntries,
  gameCheckText,
  historyRows,
  originLabel,
  pityStatus,
  pointsGiftIn,
  syncStatus,
} from "./pulls";
import type { PullEntry, PullRules, SRankPull } from "./types";

const RULES: PullRules = { guarantee: 90, rateUpAfter: 70, pointsGiftEvery: 10 };

function entry(patch: Partial<PullEntry>): PullEntry {
  return {
    selector: 8,
    page: 1,
    slot: 1,
    gapBefore: false,
    roll: 3,
    origin: "dice",
    reward: "fork_sample",
    name: null,
    rank: "B",
    kind: "arc",
    quantity: 1,
    bonus: [],
    bonusNames: [],
    pool: "CardPool_Character",
    banner: "Lottery_Sample",
    bannerName: null,
    timeUs: 0,
    time: "2026-01-01 00:00:00",
    ...patch,
  };
}

function sPull(rolls: number, patch: Partial<SRankPull> = {}): SRankPull {
  return {
    time: "2026-01-01 00:00:00",
    timeUs: 0,
    banner: "Lottery_Sample",
    bannerName: null,
    reward: "1000",
    name: null,
    origin: "dice",
    rolls,
    open: false,
    ...patch,
  };
}

describe("filterEntries", () => {
  const entries = [
    entry({ reward: "a" }),
    entry({ reward: "b", kind: "character", rank: "S" }),
    entry({ reward: "c", kind: "item", rank: "A" }),
    entry({ reward: "d", kind: "cosmetic", rank: null }),
    entry({ reward: "e", selector: 4, kind: "character", rank: "S" }),
  ];
  const ids = (list: PullEntry[]) => list.map((item) => item.reward).join("");

  it("keeps one kind of board, in order", () => {
    expect(ids(filterEntries(entries, { selector: 8, kind: "all", rank: "any" }))).toBe("abcd");
    expect(ids(filterEntries(entries, { selector: 4, kind: "all", rank: "any" }))).toBe("e");
  });

  it("filters by kind and rank", () => {
    expect(ids(filterEntries(entries, { selector: 8, kind: "character", rank: "any" }))).toBe("b");
    expect(ids(filterEntries(entries, { selector: 8, kind: "other", rank: "any" }))).toBe("cd");
    expect(ids(filterEntries(entries, { selector: 8, kind: "all", rank: "A" }))).toBe("c");
    expect(ids(filterEntries(entries, { selector: 8, kind: "arc", rank: "S" }))).toBe("");
  });
});

describe("historyRows", () => {
  // Newest first; entries may be missing below "b", below "d" and below "e".
  const entries = [
    entry({ reward: "a" }),
    entry({ reward: "b", gapBefore: true }),
    entry({ reward: "c", kind: "character", rank: "S" }),
    entry({ reward: "d", gapBefore: true }),
    entry({ reward: "e", gapBefore: true }),
  ];
  const shape = (rows: ReturnType<typeof historyRows>) =>
    rows
      .map((row) => (row.type === "entry" ? row.entry.reward : row.atEnd ? "END" : "GAP"))
      .join(" ");

  it("puts a note where entries may be missing", () => {
    expect(shape(historyRows(entries, { kind: "all", rank: "any" }))).toBe("a b GAP c d GAP e END");
    expect(shape(historyRows(entries.slice(0, 1), { kind: "all", rank: "any" }))).toBe("a");
  });

  it("keeps the notes when the entries around them are filtered out", () => {
    // "d" and "e" are hidden: their two notes become one, at the end.
    expect(shape(historyRows(entries, { kind: "character", rank: "any" }))).toBe("GAP c END");
  });

  it("keys rows by their place from the oldest, so new pulls do not rename them", () => {
    const before = historyRows(entries, { kind: "all", rank: "any" }).map((row) => row.key);
    const after = historyRows([entry({ reward: "new" }), ...entries], { kind: "all", rank: "any" });
    expect(after.slice(1).map((row) => row.key)).toEqual(before);
    expect(new Set(after.map((row) => row.key)).size).toBe(after.length);
  });
});

describe("syncStatus", () => {
  const known = { gaps: 0, olderMayExist: true, nextPage: 81, lastPage: 475 };

  it("says which pages to open", () => {
    expect(syncStatus(known)).toEqual({
      complete: false,
      advice: "Open pages 81 to 475 of the history in game while a capture runs.",
    });
    expect(syncStatus({ ...known, lastPage: 81 }).advice).toBe(
      "Open page 81 of the history in game while a capture runs.",
    );
    // The game has not said how many pages there are.
    expect(syncStatus({ ...known, lastPage: null }).advice).toBe(
      "Open the history in game from page 81 onwards while a capture runs.",
    );
  });

  it("is complete only when nothing can be missing", () => {
    const complete = { gaps: 0, olderMayExist: false, nextPage: null, lastPage: null };
    expect(syncStatus(complete)).toEqual({ complete: true, advice: null });
    expect(syncStatus({ ...complete, gaps: 1, nextPage: 4 })).toEqual({
      complete: false,
      advice: "Open the history in game from page 4 onwards while a capture runs.",
    });
  });
});

describe("originLabel", () => {
  it("names each origin", () => {
    expect(originLabel({ origin: "dice", roll: 4 })).toBe("Dice 4");
    expect(originLabel({ origin: "pointsGift", roll: 0 })).toBe("Points Gift");
    expect(originLabel({ origin: "chaseReward", roll: -1 })).toBe("Chase Reward");
    expect(originLabel({ origin: "unknown", roll: 9 })).toBe("Unknown (9)");
  });
});

describe("pityStatus", () => {
  it("counts down to the guarantee", () => {
    expect(pityStatus(2, RULES)).toEqual({ remaining: 88, rateUp: false, fraction: 2 / 90 });
    expect(pityStatus(69, RULES).rateUp).toBe(false);
    expect(pityStatus(70, RULES).rateUp).toBe(true);
    // More rolls than the rule allows (an incomplete history) never goes negative.
    expect(pityStatus(120, RULES)).toEqual({ remaining: 0, rateUp: true, fraction: 1 });
  });
});

describe("pointsGiftIn", () => {
  it("counts down to the next gift", () => {
    expect(pointsGiftIn(6, RULES)).toBe(4);
    expect(pointsGiftIn(0, RULES)).toBe(10);
    expect(pointsGiftIn(14, RULES)).toBe(0);
  });
});

describe("averageRolls", () => {
  it("ignores stretches the history does not hold in full", () => {
    expect(averageRolls([sPull(52, { open: true }), sPull(17), sPull(29)])).toEqual({
      mean: 23,
      count: 2,
    });
    expect(averageRolls([sPull(52, { open: true })])).toBeNull();
    expect(averageRolls([])).toBeNull();
  });
});

describe("checkAgainstGame", () => {
  const login = { loginAtUs: 1_000, historyReadAtUs: 2_000 };
  const exact = (value: number) => ({ value, atLeast: false });

  it("recognises agreement", () => {
    expect(checkAgainstGame(exact(2), 2, login)).toBe("same");
  });

  it("takes the game's number when the history is incomplete", () => {
    expect(checkAgainstGame({ value: 12, atLeast: true }, 40, login)).toBe("historyIncomplete");
    expect(checkAgainstGame({ value: 12, atLeast: true }, 12, login)).toBe("historyIncomplete");
  });

  it("explains a difference by which of the two is newer", () => {
    expect(checkAgainstGame(exact(5), 2, login)).toBe("rolledSince");
    expect(checkAgainstGame(exact(2), 5, { loginAtUs: 3_000, historyReadAtUs: 2_000 })).toBe(
      "historyBehind",
    );
    expect(checkAgainstGame(exact(2), 5, { loginAtUs: 3_000, historyReadAtUs: null })).toBe(
      "differs",
    );
    // A minimum above the game's number is a difference too.
    expect(checkAgainstGame({ value: 9, atLeast: true }, 2, login)).toBe("rolledSince");
  });

  it("has words for every outcome", () => {
    const checks = [
      "same",
      "historyIncomplete",
      "rolledSince",
      "historyBehind",
      "differs",
    ] as const;
    expect(new Set(checks.map(gameCheckText)).size).toBe(checks.length);
  });
});

describe("mock pull report", () => {
  it("is internally consistent", async () => {
    const report = await createMockBackend().pullReport(null);
    const summary = report.history.summaries[0];
    if (!summary) throw new Error("the mock report has no summary");
    const entries = report.history.entries;
    expect(summary.entries).toBe(entries.length);
    expect(summary.diceRolls).toBe(entries.filter((item) => item.origin === "dice").length);
    expect(summary.pointsGifts).toBe(entries.filter((item) => item.origin === "pointsGift").length);
    const sCount = entries.filter((item) => item.kind === "character" && item.rank === "S").length;
    expect(summary.sCharacters).toHaveLength(sCount);
    expect(summary.sCharacters[0]?.open).toBe(true);
    // Newest first, and no stretch longer than the guarantee.
    expect(entries[0]?.timeUs).toBeGreaterThan(entries.at(-1)?.timeUs ?? 0);
    expect(Math.max(...summary.sCharacters.map((pull) => pull.rolls))).toBeLessThanOrEqual(
      report.rules.guarantee,
    );
    // The stored history: part of what the game lists, with the pages to open.
    expect(report.sessionId).toBeNull();
    expect(summary.lastPage).toBe(summary.inGamePages);
    expect(summary.nextPage).toBe(Math.floor(entries.length / 5) + 1);
    expect(entries.at(-1)?.gapBefore).toBe(true);
    expect(syncStatus(summary).advice).toMatch(/^Open pages \d+ to \d+ /);
    // One capture on its own carries no count from the game.
    const capture = await createMockBackend().pullReport(3);
    expect(capture.sessionId).toBe(3);
    expect(capture.history.summaries[0]?.inGamePages).toBeNull();
  });
});

// A made-up pull history for the browser preview. Names are deliberately fake
// ("Sample ...") so a screenshot of the preview is never mistaken for real data.

import type {
  GameBoard,
  PullEntry,
  PullOrigin,
  PullReport,
  PullSummary,
  RewardKind,
} from "./types";

const RULES = { guarantee: 90, rateUpAfter: 70, pointsGiftEvery: 10 };
const SELECTOR = 8;
/** Dice rolls each S-rank character takes, oldest first; the first stretch starts off-page. */
const S_GAPS = [31, 64, 12, 75];
const ROLLS_AFTER_LAST_S = 23;
const START_US = Date.UTC(2026, 0, 5, 9, 0, 0) * 1_000;
const BATCH_GAP_US = 7 * 3_600 * 1_000_000;

function timeText(timeUs: number): string {
  return new Date(timeUs / 1_000).toISOString().slice(0, 19).replace("T", " ");
}

/** Rolls the pretend game counts from before its history begins. */
const ROLLS_BEFORE_HISTORY = 412;

/** Pages the pretend game lists beyond the ones the preview "stored". */
const PAGES_NOT_STORED = 8;

/** What a first start has: no pull was ever seen. */
export function emptyPullReport(): PullReport {
  return {
    sessionId: null,
    source: null,
    capturedAtUs: null,
    history: {
      pages: 0,
      repeatedPages: 0,
      unreadablePages: 0,
      missingPages: [],
      entries: [],
      summaries: [],
    },
    gameBoards: [],
    rules: RULES,
  };
}

/**
 * The stored history (`session` null) or one capture's pages. The entries are
 * the same; only the stored history knows the game's count.
 */
export function createMockPullReport(session: number | null = null): PullReport {
  let seed = 0x50554c;
  const random = () => {
    seed = (Math.imul(seed, 1_664_525) + 1_013_904_223) >>> 0;
    return seed / 0x1_0000_0000;
  };

  const oldestFirst: PullEntry[] = [];
  const summary: PullSummary = {
    selector: SELECTOR,
    label: "Limited boards",
    entries: 0,
    diceRolls: 0,
    pointsGifts: 0,
    chaseRewards: 0,
    sCharacters: [],
    rollsSinceS: 0,
    rollsSinceSOpen: true,
    // The history starts part-way through a stretch of ten.
    rollsSincePointsGift: 4,
    rollsSincePointsGiftOpen: true,
    gaps: 0,
    olderMayExist: true,
    inGamePages: null,
    inGamePagesAtUs: null,
    nextPage: null,
    lastPage: null,
    syncedAtUs: null,
  };

  const add = (
    origin: PullOrigin,
    roll: number,
    kind: RewardKind,
    rank: string | null,
    reward: string,
    name: string,
    quantity = 1,
  ) => {
    const timeUs = START_US + Math.floor(summary.diceRolls / 10) * BATCH_GAP_US;
    const board = summary.sCharacters.length < 2 ? "A" : "B";
    oldestFirst.push({
      selector: SELECTOR,
      page: null,
      slot: 0,
      // The oldest entry: the pretend game lists more below it.
      gapBefore: oldestFirst.length === 0,
      roll,
      origin,
      reward,
      name,
      rank,
      kind,
      quantity,
      bonus: origin === "dice" && roll === 6 ? ["Sample_ticket"] : [],
      bonusNames: origin === "dice" && roll === 6 ? ["Sample Piece"] : [],
      pool: "CardPool_Sample",
      banner: `Lottery_Sample${board}`,
      bannerName: `Sample Board ${board}`,
      timeUs,
      time: timeText(timeUs),
    });
    summary.entries += 1;
  };

  const rollDice = (sCharacter: number | null) => {
    const roll = 1 + Math.floor(random() * 6);
    summary.diceRolls += 1;
    summary.rollsSinceS += 1;
    summary.rollsSincePointsGift += 1;
    if (sCharacter !== null) {
      add("dice", roll, "character", "S", `19${sCharacter}0`, `Sample Character S${sCharacter}`);
      const entry = oldestFirst.at(-1);
      if (entry) {
        summary.sCharacters.push({
          time: entry.time,
          timeUs: entry.timeUs,
          banner: entry.banner,
          bannerName: entry.bannerName,
          reward: entry.reward,
          name: entry.name,
          origin: "dice",
          rolls: summary.rollsSinceS,
          open: summary.rollsSinceSOpen,
        });
      }
      summary.rollsSinceS = 0;
      summary.rollsSinceSOpen = false;
      add("chaseReward", -1, "item", "S", "Sample_ticket", "Sample Piece", 30);
      summary.chaseRewards += 1;
    } else {
      const pick = random();
      if (pick < 0.12) add("dice", roll, "character", "A", "1901", "Sample Character A");
      else if (pick < 0.24) add("dice", roll, "arc", "A", "fork_sample_a", "Sample Arc A");
      else if (pick < 0.3) add("dice", roll, "cosmetic", null, "Fashion_sample", "Sample Outfit");
      else if (pick < 0.4) add("dice", roll, "item", "A", "Sample_ticket_02", "Sample Shard", 5);
      else add("dice", roll, "arc", "B", "fork_sample_b", "Sample Arc B");
    }
    if (summary.rollsSincePointsGift >= RULES.pointsGiftEvery) {
      add("pointsGift", 0, "arc", "A", "fork_sample_a", "Sample Arc A");
      summary.pointsGifts += 1;
      summary.rollsSincePointsGift = 0;
      summary.rollsSincePointsGiftOpen = false;
    }
  };

  S_GAPS.forEach((gap, index) => {
    for (let roll = 1; roll < gap; roll++) rollDice(null);
    rollDice(index + 1);
  });
  for (let roll = 0; roll < ROLLS_AFTER_LAST_S; roll++) rollDice(null);

  const entries = oldestFirst.reverse();
  entries.forEach((entry, index) => {
    entry.page = Math.floor(index / 5) + 1;
    entry.slot = (index % 5) + 1;
  });

  summary.nextPage = Math.floor(entries.length / 5) + 1;
  const gameBoards: GameBoard[] = [];
  if (session === null) {
    const syncedAtUs = (entries[0]?.timeUs ?? START_US) + 3_600 * 1_000_000;
    // The pretend game logged in ten minutes before its history was opened.
    const seenAtUs = syncedAtUs - 600 * 1_000_000;
    const board = { seenAtUs, seenAt: timeText(seenAtUs) };
    gameBoards.push(
      {
        ...board,
        pool: "CardPool_Sample",
        label: summary.label,
        selector: SELECTOR,
        rollsSinceS: summary.rollsSinceS,
        rollsSincePointsGift: summary.rollsSincePointsGift,
        totalRolls: summary.diceRolls + ROLLS_BEFORE_HISTORY,
      },
      {
        ...board,
        pool: "CardPool_SamplePermanent",
        label: "Permanent board",
        selector: null,
        rollsSinceS: 40,
        rollsSincePointsGift: 9,
        totalRolls: 529,
      },
    );
    summary.inGamePages = Math.ceil(entries.length / 5) + PAGES_NOT_STORED;
    summary.inGamePagesAtUs = syncedAtUs;
    summary.lastPage = summary.inGamePages;
    summary.syncedAtUs = syncedAtUs;
  }

  return {
    sessionId: session,
    source: session === null ? null : "(simulated capture)",
    capturedAtUs: session === null ? null : START_US,
    history: {
      pages: Math.ceil(entries.length / 5),
      repeatedPages: 0,
      unreadablePages: 0,
      missingPages: [],
      entries,
      summaries: [summary],
    },
    gameBoards,
    rules: RULES,
  };
}

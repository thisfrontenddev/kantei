// What the header and the Settings page say about drift reports: where the
// game's traffic did not match what Kantei knows. Kept apart from the pages
// so the wording can be tested.

import type { DriftReport } from "./types";

/** The kinds that have a report, each once, in the order of the reports. */
export function driftKinds(reports: DriftReport[]): string[] {
  const titles: string[] = [];
  for (const report of reports) {
    if (!titles.includes(report.title)) titles.push(report.title);
  }
  return titles;
}

/**
 * The header's line about drift, or null when there is nothing to say or
 * when a fight is on: a changed call is not news while the player fights.
 * Short, so that it fits the header of the smallest window; the kinds are
 * in the tooltip.
 */
export function driftLine(reports: DriftReport[], inCombat: boolean): string | null {
  if (reports.length === 0 || inCombat) return null;
  return "Traffic changed";
}

/** The tooltip of that line: how many reports of which kinds, and where to look. */
export function driftDetail(reports: DriftReport[]): string {
  const kinds = driftKinds(reports);
  const count = reports.length === 1 ? "1 report" : `${reports.length} reports`;
  return `The game's traffic no longer matches what this build reads: ${count} (${kinds.join(", ")}). Settings lists them.`;
}

/** One sentence on how often and with which versions a report was seen. */
export function driftSeenLine(report: DriftReport): string {
  const times = report.count === 1 ? "once" : `${report.count} times`;
  const game = report.gameVersion
    ? `game client ${report.gameVersion}`
    : "game client version not in the traffic";
  return `Seen ${times} with Kantei ${report.kanteiVersion} and game data ${report.gameDataVersion}; ${game}.`;
}

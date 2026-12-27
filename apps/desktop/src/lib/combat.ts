import type { CombatStatus, Fight } from "./types";

/** Seconds a fight has lasted: to its end, or to `nowUs` while it is on. */
export function fightSeconds(fight: Fight, nowUs: number): number {
  return Math.max(0, ((fight.endedAtUs ?? nowUs) - fight.startedAtUs) / 1_000_000);
}

export interface CombatLabel {
  inCombat: boolean;
  text: string;
  /** Longer explanation, for a tooltip. */
  detail: string;
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** What the header says about combat during a capture. */
export function combatLabel(combat: CombatStatus, nowUs: number): CombatLabel {
  const fight = combat.current;
  if (fight) {
    const source =
      fight.startedBy === "stateCall"
        ? "The game told its server a fight started."
        : "Hits are being reported, but the game has not declared a fight.";
    return {
      inCombat: true,
      text: `In combat · ${Math.floor(fightSeconds(fight, nowUs))} s`,
      detail: `${source} ${plural(fight.hitReports, "hit report")} so far.`,
    };
  }
  if (!combat.last) {
    return {
      inCombat: false,
      text: "Out of combat",
      detail: "No fight seen since this capture started.",
    };
  }
  const seconds = fightSeconds(combat.last, nowUs).toFixed(1);
  return {
    inCombat: false,
    text: `Out of combat · ${plural(combat.fights, "fight")}`,
    detail: `The last fight lasted ${seconds} s with ${plural(combat.last.hitReports, "hit report")}.`,
  };
}

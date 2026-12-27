import { combatLabel } from "./combat";
import type { Location, Status } from "./types";

/** Where the player is, in a few words. */
export function placeLabel(location: Location | null): string {
  if (!location) return "Location not known yet";
  const place = location.place;
  if (place.kind === "openWorld") return "Open world";
  const parts = [place.name ?? place.id];
  if (place.category) parts.push(place.category);
  // What the number means in Beyond the Rails is not known.
  parts.push(`${place.category === "Beyond the Rails" ? "level" : "difficulty"} ${place.level}`);
  return parts.join(" · ");
}

/** Why the location is what it is, for a tooltip. */
export function placeDetail(location: Location | null): string {
  if (!location) {
    return "The game says where you are at login and when you enter or leave an instance. None of those has been seen since the game started.";
  }
  if (location.place.kind === "openWorld") return "The game server says you are in no instance.";
  return `The game server says you are in the instance ${location.place.id}.`;
}

export type OverlayTone = "combat" | "calm" | "waiting" | "off";

/** What the overlay shows. */
export interface OverlayView {
  tone: OverlayTone;
  headline: string;
  /** Second line: the location, or why there is nothing to show. */
  place: string;
  /** A fight is being recorded to video. */
  recording: boolean;
}

export function overlayView(status: Status | null, nowUs: number): OverlayView {
  if (status?.mode !== "live") {
    return {
      tone: "off",
      headline: "Not capturing",
      place: "Combat and location need a running capture",
      recording: false,
    };
  }
  if (status.filtering && status.gamePids.length === 0) {
    return {
      tone: "waiting",
      headline: "Waiting for the game",
      place: placeLabel(status.location),
      recording: false,
    };
  }
  const combat = combatLabel(status.combat, nowUs);
  return {
    tone: combat.inCombat ? "combat" : "calm",
    headline: combat.text,
    place: placeLabel(status.location),
    recording: status.recording !== null,
  };
}

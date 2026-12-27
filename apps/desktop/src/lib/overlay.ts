import { clock } from "./combatLog";
import type { Location, Status } from "./types";

/** Where the player is, in a few words. */
export function placeLabel(location: Location | null): string {
  if (!location) return "Location not known yet";
  const place = location.place;
  if (place.kind === "openWorld") return "Open world";
  const parts = [place.name ?? place.id];
  if (place.category) parts.push(place.category);
  if (place.kind === "activity") return parts.join(" · ");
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
  if (location.place.kind === "activity") {
    return `The game server marks the part of the open world you are in as ${location.place.id}.`;
  }
  return `The game server says you are in the instance ${location.place.id}.`;
}

/** The same in as few words as the overlay has room for: without what the instance is for. */
export function placeShort(location: Location | null): string {
  if (!location) return "Location unknown";
  const place = location.place;
  if (place.kind === "openWorld") return "Open world";
  if (place.kind === "activity") return place.name ?? place.id;
  const number = `${place.category === "Beyond the Rails" ? "level" : "difficulty"} ${place.level}`;
  return `${place.name ?? place.id} · ${number}`;
}

/** How long the game can send and receive nothing before that is worth saying. */
const SILENT_US = 10_000_000;

/**
 * The game runs but none of its traffic arrives: it is not connected, or the
 * capture listens on a network connection the game does not use.
 */
export function hearsNothing(status: Status, nowUs: number): boolean {
  if (status.mode !== "live" || !status.filtering || status.gamePids.length === 0) return false;
  if (status.lastPacketUs === undefined) return false;
  const since = Math.max(status.lastPacketUs ?? 0, status.startedAtUs ?? 0);
  return nowUs - since >= SILENT_US;
}

export type OverlayTone = "combat" | "calm" | "waiting" | "off";

/** What the overlay's status line shows. */
export interface OverlayView {
  tone: OverlayTone;
  headline: string;
  /** Where the player is; empty when there is no capture to know it from. */
  place: string;
  /** A fight is being recorded to video. */
  recording: boolean;
}

export function overlayView(status: Status | null, nowUs: number): OverlayView {
  if (status?.mode !== "live") {
    return { tone: "off", headline: "Not capturing", place: "", recording: false };
  }
  if (status.filtering && status.gamePids.length === 0) {
    return {
      tone: "waiting",
      headline: "Waiting for the game",
      place: placeShort(status.location),
      recording: false,
    };
  }
  if (hearsNothing(status, nowUs)) {
    return {
      tone: "waiting",
      headline: "No game traffic",
      place: placeShort(status.location),
      recording: status.recording !== null,
    };
  }
  const fight = status.combat.current;
  return {
    tone: fight ? "combat" : "calm",
    headline: fight ? `In combat ${clock(nowUs - fight.startedAtUs)}` : "Out of combat",
    place: placeShort(status.location),
    recording: status.recording !== null,
  };
}

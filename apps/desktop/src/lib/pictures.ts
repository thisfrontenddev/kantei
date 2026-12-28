// The game's own pictures of characters, abilities and Esper Cycle effects,
// and each character's colour. `nte tables --icons` writes the folder they
// come from.

import characters from "../assets/game/characters.json";
import type { ReactionName, Slot } from "./fightMap";

const FILES = import.meta.glob<string>("../assets/game/*.png", {
  eager: true,
  query: "?url",
  import: "default",
});
const picture = (id: string): string | null => FILES[`../assets/game/${id}.png`] ?? null;

interface Character {
  id: string;
  /** What the game's files call the character: `BlackBird`. */
  key: string;
  element: string | null;
}
const CHARACTERS: Record<string, Character> = characters;

export const elementOf = (name: string): string | null => CHARACTERS[name]?.element ?? null;

export function faceOf(name: string): string | null {
  const character = CHARACTERS[name];
  return character ? picture(character.id) : null;
}

export function abilityIcon(name: string, slot: Slot): string | null {
  const character = CHARACTERS[name];
  return character ? picture(`GA_${character.key}_${slot}`) : null;
}

/** The game has a picture for three of them, and one more for Zankou's own Scorch. */
const REACTION_PICTURES: Partial<Record<ReactionName, string>> = {
  Remora: "Buff_Reaction_3_new",
  Nova: "Buff_Reaction_4_new",
  Scorch: "Buff_Reaction_5_new",
  Stain: "Buff_Reaction_6_new",
};

export function reactionIcon(name: ReactionName): string | null {
  const id = REACTION_PICTURES[name];
  return id ? picture(id) : null;
}

/** What the game's files call the elements whose signs were copied. */
const ELEMENT_IDS: Record<string, string> = {
  Cosmos: "COSMOS",
  Anima: "NATURE",
  Incantation: "INCANTATION",
  Chaos: "CHAOS",
  Psyche: "PSYCHE",
  Lakshana: "LAKSHANA",
};

/** The sign of an element: null for a damage type that is none, such as Mental. */
export function elementIcon(element: string | null): string | null {
  const id = element && ELEMENT_IDS[element];
  return id ? picture(`CHARACTER_ELEMENT_TYPE_${id}`) : null;
}

/**
 * The elements' colours, from the game's own signs. Chaos and Psyche are moved
 * a little apart: the game's violet and blue look the same to colour-blind
 * eyes (checked pair by pair with the dataviz palette validator).
 */
const ELEMENT_COLORS: Record<string, string> = {
  Cosmos: "#e9eedd",
  Anima: "#2fcf9f",
  Incantation: "#f43c5c",
  Chaos: "#9a55f0",
  Psyche: "#2fb4f0",
  Lakshana: "#ecd83a",
};
const NO_ELEMENT = "#8f8f8f";

/** `color` with this share of `other` in it. */
function mix(color: string, other: string, share: number): string {
  const part = (hex: string, at: number) => Number.parseInt(hex.slice(at, at + 2), 16);
  const mixed = [1, 3, 5].map((at) =>
    Math.round(part(color, at) * (1 - share) + part(other, at) * share)
      .toString(16)
      .padStart(2, "0"),
  );
  return `#${mixed.join("")}`;
}

export const elementColor = (element: string | null): string =>
  (element && ELEMENT_COLORS[element]) || NO_ELEMENT;

/** An element's colour, dark enough for white text on it. */
export const elementFill = (element: string | null): string =>
  mix(
    elementColor(element),
    "#000000",
    element === "Cosmos" || element === "Lakshana" ? 0.6 : 0.45,
  );

/** A character's colour: their element's. */
export const colorOf = (name: string): string => elementColor(elementOf(name));

/**
 * The colours of the characters of one fight. Those who share an element get
 * shades of its colour, in the order of their names.
 */
export function teamColors(names: readonly string[]): Map<string, string> {
  const shades: ((color: string) => string)[] = [
    (color) => color,
    (color) => mix(color, "#ffffff", 0.5),
    (color) => mix(color, "#000000", 0.4),
  ];
  const seen = new Map<string | null, number>();
  const colors = new Map<string, string>();
  for (const name of [...new Set(names)].sort()) {
    const element = elementOf(name);
    const count = seen.get(element) ?? 0;
    seen.set(element, count + 1);
    colors.set(name, (shades[count % shades.length] ?? ((color) => color))(colorOf(name)));
  }
  return colors;
}

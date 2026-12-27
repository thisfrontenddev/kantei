// How the overlay draws the watched keys: in one row, or where they sit on
// a QWERTY keyboard. Chosen apart from the look (lib/hudStyle.ts); the keys
// widget carries the choice as `data-keys`, and styles.css does the rest.

import type { KeyView } from "./types";

export const KEY_LAYOUTS = ["row", "cluster", "board", "labels"] as const;
export type KeyLayout = (typeof KEY_LAYOUTS)[number];

export const KEY_LAYOUT_NAMES: Record<KeyLayout, string> = {
  /** The keys with a known action, one after the other. */
  row: "Row",
  /** Those same keys where a keyboard has them, the mouse beside it. */
  cluster: "Keyboard: used keys",
  /** The whole left-hand block, movement keys included; unread keys are faint. */
  board: "Keyboard: left hand",
  /** The used keys in place, each with what it does under it. */
  labels: "Keyboard: with actions",
};

export const DEFAULT_KEY_LAYOUT: KeyLayout = "board";

const STORAGE_KEY = "nte.overlay.keys";

function asLayout(value: string | null): KeyLayout | null {
  return KEY_LAYOUTS.find((layout) => layout === value) ?? null;
}

/**
 * The layout to draw: `?keys=` in the page's address when it names one (for
 * previews), else the stored choice, else the default.
 */
export function pickKeyLayout(search: string, stored: string | null): KeyLayout {
  return (
    asLayout(new URLSearchParams(search).get("keys")) ?? asLayout(stored) ?? DEFAULT_KEY_LAYOUT
  );
}

export function loadKeyLayout(): KeyLayout {
  let stored: string | null = null;
  try {
    stored = window.localStorage.getItem(STORAGE_KEY);
  } catch {
    // No storage: the address or the default.
  }
  return pickKeyLayout(window.location.search, stored);
}

export function saveKeyLayout(layout: KeyLayout): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, layout);
  } catch {
    // No storage: the choice lasts until the app closes.
  }
}

/** The keys the row shows, in its order: those with a known action. */
export const ROW_KEYS = ["LMB", "RMB", "Shift", "E", "Q", "1", "2", "3", "4"] as const;

/** The row's keys out of everything the app reads, in the row's order. */
export function rowKeys(keys: KeyView[]): KeyView[] {
  const row: KeyView[] = [];
  for (const name of ROW_KEYS) {
    const key = keys.find((one) => one.name === name);
    if (key) row.push(key);
  }
  return row;
}

/** The names of the keys that are down. */
export function downKeys(keys: KeyView[]): Set<string> {
  return new Set(keys.filter((key) => key.down).map((key) => key.name));
}

/** A key on a drawn keyboard. Places and widths are in key widths. */
export interface Cap {
  /** The key's name as the app reports it, which is also what is written on it. */
  name: string;
  /** Its left edge, from the keyboard's left edge. */
  x: number;
  w: number;
}

/** A word under one key or a run of keys. */
export interface Caption {
  text: string;
  x: number;
  w: number;
}

export interface BoardRow {
  caps: Cap[];
  captions: Caption[];
}

/** A keyboard-like layout: rows of keys, and the mouse drawn beside them. */
export interface Board {
  rows: BoardRow[];
  /** What the left and right mouse buttons do, when the layout says so. */
  mouse: [string, string] | null;
}

const cap = (name: string, x: number, w = 1): Cap => ({ name, x, w });

/*
 * Where a keyboard has its keys: the number row starts one key in, each
 * letter row a little further right than the one above, and the left Shift
 * is two and a quarter keys wide at the very left.
 */
const NUMBERS = [cap("1", 1), cap("2", 2), cap("3", 3), cap("4", 4)];
const SHIFT = cap("Shift", 0, 2.25);

/** Of the row of Q, the keys with a known action. The row of A has none and is left out. */
const SKILLS = [cap("Q", 1.5), cap("E", 3.5)];

const plain = (caps: Cap[]): BoardRow => ({ caps, captions: [] });

export const BOARDS: Record<Exclude<KeyLayout, "row">, Board> = {
  cluster: { rows: [NUMBERS, SKILLS, [SHIFT]].map(plain), mouse: null },
  board: {
    rows: [
      NUMBERS,
      [cap("Q", 1.5), cap("W", 2.5), cap("E", 3.5), cap("R", 4.5), cap("T", 5.5)],
      [cap("A", 1.75), cap("S", 2.75), cap("D", 3.75), cap("F", 4.75), cap("G", 5.75)],
      // The space bar is a row lower on a keyboard; here it shares Shift's.
      [SHIFT, cap("Space", 3.25, 3.5)],
    ].map(plain),
    mouse: null,
  },
  labels: {
    rows: [
      { caps: NUMBERS, captions: [{ text: "Switch", x: 1, w: 4 }] },
      {
        caps: SKILLS,
        captions: [
          { text: "Ult", x: 1.5, w: 1 },
          { text: "Skill", x: 3.5, w: 1 },
        ],
      },
      { caps: [SHIFT], captions: [{ text: "Dodge", x: 0, w: 2.25 }] },
    ],
    mouse: ["Attack", "Dodge"],
  },
};

/** How many key widths wide a board is. */
export function boardColumns(board: Board): number {
  return Math.max(...board.rows.flatMap((row) => row.caps.map((one) => one.x + one.w)));
}

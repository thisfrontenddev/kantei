// The overlay's look. One markup, five styles: the page's root carries the
// chosen one as `data-style`, and styles.css does the rest.

export const HUD_STYLES = ["a", "b", "c", "d", "e"] as const;
export type HudStyle = (typeof HUD_STYLES)[number];

export const HUD_STYLE_NAMES: Record<HudStyle, string> = {
  /** Text and thin bars straight on the picture, like the game's own interface. */
  a: "Floating",
  /** The same on soft dark plates that blur what is behind them. */
  b: "Glass",
  /** Like the game's objectives list: an accent line and a shade that fades out. */
  c: "Tracker",
  /** Like the game's boss banner: slanted dark plates with a red-orange edge. */
  d: "Banner",
  /** The least possible. */
  e: "Minimal",
};

export const DEFAULT_HUD_STYLE: HudStyle = "d";

const STORAGE_KEY = "nte.overlay.style";

function asStyle(value: string | null): HudStyle | null {
  return HUD_STYLES.find((style) => style === value) ?? null;
}

/**
 * The style to draw: `?style=` in the page's address when it names one (for
 * previews), else the stored choice, else the default.
 */
export function pickStyle(search: string, stored: string | null): HudStyle {
  return asStyle(new URLSearchParams(search).get("style")) ?? asStyle(stored) ?? DEFAULT_HUD_STYLE;
}

export function loadStyle(): HudStyle {
  let stored: string | null = null;
  try {
    stored = window.localStorage.getItem(STORAGE_KEY);
  } catch {
    // No storage: the address or the default.
  }
  return pickStyle(window.location.search, stored);
}

export function saveStyle(style: HudStyle): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, style);
  } catch {
    // No storage: the choice lasts until the app closes.
  }
}

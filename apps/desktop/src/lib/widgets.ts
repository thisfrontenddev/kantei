// Where the overlay's widgets sit. Pure geometry, in the overlay page's own
// pixels: the page is exactly as large as the game's window.

/** Widgets stay this far inside the game's window on every side. */
export const SAFE_AREA = 10;

export interface Point {
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

/**
 * A widget's place, kept relative to the part of the window it sits in, so
 * it keeps hugging the same edge when the game's window changes size.
 */
export interface Anchor {
  h: "left" | "center" | "right";
  v: "top" | "middle" | "bottom";
  /**
   * Pixels from that edge. For "center", how far the widget's centre is
   * right of the window's; for "middle", how far its top is below the
   * window's centre line, so a widget that gets taller grows downwards.
   */
  dx: number;
  dy: number;
}

function clampAxis(value: number, size: number, room: number): number {
  const max = room - size - SAFE_AREA;
  // Larger than the window: keep its start in view.
  if (max < SAFE_AREA) return SAFE_AREA;
  return Math.min(Math.max(value, SAFE_AREA), max);
}

/** The nearest place that keeps the whole widget inside the safe area. */
export function clampToWindow(point: Point, size: Size, viewport: Size): Point {
  return {
    x: clampAxis(point.x, size.width, viewport.width),
    y: clampAxis(point.y, size.height, viewport.height),
  };
}

/** Where an anchored widget's top-left corner goes, inside the safe area. */
export function place(anchor: Anchor, size: Size, viewport: Size): Point {
  const x =
    anchor.h === "left"
      ? anchor.dx
      : anchor.h === "right"
        ? viewport.width - size.width - anchor.dx
        : (viewport.width - size.width) / 2 + anchor.dx;
  const y =
    anchor.v === "top"
      ? anchor.dy
      : anchor.v === "bottom"
        ? viewport.height - size.height - anchor.dy
        : viewport.height / 2 + anchor.dy;
  return clampToWindow({ x: Math.round(x), y: Math.round(y) }, size, viewport);
}

/** The anchor for a widget dropped at `point`: the third of the window its centre is in. */
export function anchorAt(point: Point, size: Size, viewport: Size): Anchor {
  const at = clampToWindow(point, size, viewport);
  const centreX = at.x + size.width / 2;
  const centreY = at.y + size.height / 2;
  const h =
    centreX < viewport.width / 3 ? "left" : centreX > (viewport.width * 2) / 3 ? "right" : "center";
  const v =
    centreY < viewport.height / 3
      ? "top"
      : centreY > (viewport.height * 2) / 3
        ? "bottom"
        : "middle";
  const dx =
    h === "left"
      ? at.x
      : h === "right"
        ? viewport.width - size.width - at.x
        : at.x - (viewport.width - size.width) / 2;
  const dy =
    v === "top"
      ? at.y
      : v === "bottom"
        ? viewport.height - size.height - at.y
        : at.y - viewport.height / 2;
  return { h, v, dx: Math.round(dx), dy: Math.round(dy) };
}

export const WIDGETS = ["status", "combat", "input"] as const;
export type WidgetId = (typeof WIDGETS)[number];
export type Layout = Record<WidgetId, Anchor>;

/** Clear of the game's own interface: its map is top left, its skills bottom right. */
export const DEFAULT_LAYOUT: Layout = {
  status: { h: "center", v: "top", dx: 0, dy: 12 },
  combat: { h: "left", v: "middle", dx: 16, dy: -150 },
  input: { h: "center", v: "bottom", dx: 0, dy: 150 },
};

const STORAGE_KEY = "nte.overlay.layout.v1";

function isAnchor(value: unknown): value is Anchor {
  if (typeof value !== "object" || value === null) return false;
  const anchor = value as Record<string, unknown>;
  return (
    ["left", "center", "right"].includes(anchor.h as string) &&
    ["top", "middle", "bottom"].includes(anchor.v as string) &&
    Number.isFinite(anchor.dx) &&
    Number.isFinite(anchor.dy)
  );
}

/** A stored layout, with the default place for anything missing or unreadable. */
export function parseLayout(text: string | null): Layout {
  const layout = { ...DEFAULT_LAYOUT };
  if (!text) return layout;
  try {
    const stored: unknown = JSON.parse(text);
    if (typeof stored !== "object" || stored === null) return layout;
    for (const id of WIDGETS) {
      const anchor = (stored as Record<string, unknown>)[id];
      if (isAnchor(anchor)) layout[id] = anchor;
    }
  } catch {
    // Not JSON: the defaults.
  }
  return layout;
}

export function loadLayout(): Layout {
  try {
    return parseLayout(window.localStorage.getItem(STORAGE_KEY));
  } catch {
    return { ...DEFAULT_LAYOUT };
  }
}

export function saveLayout(layout: Layout): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(layout));
  } catch {
    // No storage: the layout lasts until the app closes.
  }
}

// Where the overlay's widgets sit. Pure geometry, in the overlay page's own
// pixels: the page is exactly as large as the game's window.

/** Widgets stay this far inside the game's window on every side. */
export const SAFE_AREA = 10;

/** The window height the game's interface, and so the overlay, is drawn for at full size. */
export const REFERENCE_HEIGHT = 1440;

export interface Point {
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

/**
 * How large the overlay draws in a window of this size: like the game's own
 * interface, in proportion to the window's height.
 */
export function hudScale(viewport: Size): number {
  const scale = viewport.height / REFERENCE_HEIGHT;
  return Math.min(Math.max(scale, 0.6), 2);
}

/**
 * Where the user left a widget, kept relative to the part of the window it
 * sits in, so it keeps hugging the same edge when the game's window changes
 * size.
 */
export interface Anchor {
  h: "left" | "center" | "right";
  v: "top" | "middle" | "bottom";
  /**
   * Distance from that edge, in pixels of a window `REFERENCE_HEIGHT` tall:
   * it grows and shrinks with the window like the widget itself. For
   * "center", how far the widget's centre is right of the window's; for
   * "middle", how far its top is below the window's centre line, so a widget
   * that gets taller grows downwards.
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
  const scale = hudScale(viewport);
  const dx = anchor.dx * scale;
  const dy = anchor.dy * scale;
  const x =
    anchor.h === "left"
      ? dx
      : anchor.h === "right"
        ? viewport.width - size.width - dx
        : (viewport.width - size.width) / 2 + dx;
  const y =
    anchor.v === "top"
      ? dy
      : anchor.v === "bottom"
        ? viewport.height - size.height - dy
        : viewport.height / 2 + dy;
  return clampToWindow({ x: Math.round(x), y: Math.round(y) }, size, viewport);
}

/** The anchor for a widget dropped at `point`: the third of the window its centre is in. */
export function anchorAt(point: Point, size: Size, viewport: Size): Anchor {
  const at = clampToWindow(point, size, viewport);
  const scale = hudScale(viewport);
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
  // Two decimals: enough to give back the same pixel at any scale.
  const stored = (pixels: number) => Math.round((pixels / scale) * 100) / 100;
  return { h, v, dx: stored(dx), dy: stored(dy) };
}

/** In the order the app is told their places in. */
export const WIDGETS = ["status", "combat", "keys"] as const;
export type WidgetId = (typeof WIDGETS)[number];

/** Where the user moved widgets to. One that was never moved has no entry. */
export type Layout = Partial<Record<WidgetId, Anchor>>;

/** The size of each widget that is drawn. */
export type Sizes = Partial<Record<WidgetId, Size>>;

/**
 * Where widgets sit until they are moved: one above the other in the
 * bottom-left block of the window, which is the part of the left side the
 * game's own interface leaves free in a 16:9 window. Above it are the map,
 * an instance's objectives (down to 0.52 of the height) and the list of
 * items picked up in the open world (down to 0.65); below it the chat
 * button (from 0.92). The rest is taken: boss bars and timer top centre,
 * menu icons top right, team portraits on the right, skill buttons bottom
 * right, health bar bottom centre.
 */
export const DEFAULT_COLUMN = {
  /** The widgets' left edge, as a fraction of the window's width. */
  x: 0.012,
  /** The lowest widget's bottom edge, as a fraction of the window's height. */
  bottom: 0.905,
  /** Between two widgets, in pixels of a window `REFERENCE_HEIGHT` tall. */
  gap: 4,
  /** From the bottom up, so that each grows upwards without moving the ones below it. */
  stack: ["keys", "status", "combat"],
} as const satisfies { x: number; bottom: number; gap: number; stack: readonly WidgetId[] };

/**
 * How the default places are arranged. "column" is the stack above: right
 * for keys drawn as one row. Keys drawn as a keyboard are several rows
 * tall, and under the others they would push the meter up into the list of
 * items picked up. "keysBeside" keeps them in the corner and stands the
 * other widgets to their right instead, on the same bottom line: a keyboard
 * is always as wide, so nothing moves when a fight starts or ends.
 */
export type Arrangement = "column" | "keysBeside";

/** Where a widget that was never moved goes; null for one that is not drawn. */
export function defaultPlace(
  id: WidgetId,
  sizes: Sizes,
  viewport: Size,
  arrangement: Arrangement = "column",
): Point | null {
  const size = sizes[id];
  if (!size) return null;
  const gap = DEFAULT_COLUMN.gap * hudScale(viewport);
  const beside = arrangement === "keysBeside";
  let left = DEFAULT_COLUMN.x * viewport.width;
  let bottom = DEFAULT_COLUMN.bottom * viewport.height;
  if (beside && id !== "keys") {
    const keys = sizes.keys?.width ?? 0;
    if (keys > 0) left += keys + gap;
  }
  for (const below of DEFAULT_COLUMN.stack) {
    if (below === id || (beside && id === "keys")) break;
    if (beside && below === "keys") continue;
    // A widget keeps its room in the column after it has been moved away,
    // so that moving one does not make the others jump.
    const taken = sizes[below]?.height ?? 0;
    if (taken > 0) bottom -= taken + gap;
  }
  return clampToWindow(
    { x: Math.round(left), y: Math.round(bottom - size.height) },
    size,
    viewport,
  );
}

/** Where a widget goes: where the user left it, else its default place; null for one not drawn. */
export function placeWidget(
  id: WidgetId,
  layout: Layout,
  sizes: Sizes,
  viewport: Size,
  arrangement: Arrangement = "column",
): Point | null {
  const size = sizes[id];
  if (!size) return null;
  const anchor = layout[id];
  return anchor ? place(anchor, size, viewport) : defaultPlace(id, sizes, viewport, arrangement);
}

/** A widget being dragged: where it was grabbed, plus how far the cursor has moved. */
export function dragged(
  from: Point,
  moved: { dx: number; dy: number },
  pixelRatio: number,
  size: Size,
  viewport: Size,
): Point {
  const ratio = pixelRatio > 0 ? pixelRatio : 1;
  return clampToWindow(
    { x: Math.round(from.x + moved.dx / ratio), y: Math.round(from.y + moved.dy / ratio) },
    size,
    viewport,
  );
}

// v2: offsets are in reference pixels and the default places changed, so
// positions stored by v1 are not read. v3: keys can be drawn as a keyboard,
// which sits where a widget moved under v2 may have been left.
const STORAGE_KEY = "nte.overlay.layout.v3";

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

/** A stored layout; what is missing or unreadable keeps its default place. */
export function parseLayout(text: string | null): Layout {
  const layout: Layout = {};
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
    return {};
  }
}

/** Whether two layouts put every widget in the same place. */
export function sameLayout(a: Layout, b: Layout): boolean {
  return WIDGETS.every((id) => JSON.stringify(a[id] ?? null) === JSON.stringify(b[id] ?? null));
}

/** How many widgets were moved from their default place. */
export function movedCount(layout: Layout): number {
  return WIDGETS.filter((id) => layout[id]).length;
}

/** Forget where widgets were moved to: all go back to their default places. */
export function resetLayout(): void {
  try {
    window.localStorage.removeItem(STORAGE_KEY);
  } catch {
    // No storage: nothing was kept.
  }
}

export function saveLayout(layout: Layout): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(layout));
  } catch {
    // No storage: the layout lasts until the app closes.
  }
}

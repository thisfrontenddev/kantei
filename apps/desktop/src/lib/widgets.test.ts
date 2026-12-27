import { describe, expect, it } from "vitest";
import {
  type Anchor,
  anchorAt,
  clampToWindow,
  defaultPlace,
  dragged,
  hudScale,
  movedCount,
  parseLayout,
  place,
  placeWidget,
  SAFE_AREA,
  type Sizes,
  sameLayout,
  WIDGETS,
  type WidgetId,
} from "./widgets";

const GAME = { width: 1920, height: 1080 };
const FULL = { width: 2560, height: 1440 };
const WIDGET = { width: 300, height: 100 };

describe("clampToWindow", () => {
  it("leaves a widget that is inside where it is", () => {
    expect(clampToWindow({ x: 400, y: 300 }, WIDGET, GAME)).toEqual({ x: 400, y: 300 });
  });

  it("keeps the whole widget inside the safe area on every side", () => {
    expect(clampToWindow({ x: -500, y: -500 }, WIDGET, GAME)).toEqual({ x: 10, y: 10 });
    expect(clampToWindow({ x: 5000, y: 5000 }, WIDGET, GAME)).toEqual({
      x: 1920 - 300 - SAFE_AREA,
      y: 1080 - 100 - SAFE_AREA,
    });
    // Half over the right edge is not allowed either.
    expect(clampToWindow({ x: 1800, y: 300 }, WIDGET, GAME).x).toBe(1610);
  });

  it("shows the start of a widget larger than the window", () => {
    expect(
      clampToWindow({ x: -80, y: 40 }, { width: 900, height: 100 }, { width: 640, height: 360 }),
    ).toEqual({ x: 10, y: 40 });
  });
});

describe("hudScale", () => {
  it("follows the window's height, within limits", () => {
    expect(hudScale(FULL)).toBe(1);
    expect(hudScale(GAME)).toBe(0.75);
    expect(hudScale({ width: 3840, height: 2160 })).toBe(1.5);
    expect(hudScale({ width: 640, height: 360 })).toBe(0.6);
    expect(hudScale({ width: 7680, height: 4320 })).toBe(2);
  });
});

describe("default places", () => {
  // Sizes like the real widgets' in a window 1440 tall, with a full fight.
  const full = {
    status: { width: 300, height: 28 },
    combat: { width: 304, height: 250 },
    keys: { width: 330, height: 32 },
  };
  const scaled = (viewport: { height: number }): Sizes => {
    const scale = hudScale({ width: 0, height: viewport.height });
    return Object.fromEntries(
      WIDGETS.map((id) => [id, { width: full[id].width * scale, height: full[id].height * scale }]),
    );
  };
  const box = (id: WidgetId, sizes: Sizes, viewport: { width: number; height: number }) => {
    const size = sizes[id];
    const at = defaultPlace(id, sizes, viewport);
    if (!size || !at) throw new Error(`${id} has no place`);
    return { top: at.y, bottom: at.y + size.height, left: at.x, right: at.x + size.width };
  };

  // The tallest keyboard, in the widest look.
  const keyboard = { ...full, keys: { width: 290, height: 128 } };

  it("are a column in the bottom-left block the game's interface leaves free", () => {
    for (const viewport of [FULL, GAME, { width: 1280, height: 720 }]) {
      const sizes = scaled(viewport);
      const keys = box("keys", sizes, viewport);
      const status = box("status", sizes, viewport);
      const combat = box("combat", sizes, viewport);
      // Below 864 pixels the overlay stops shrinking with the window, to stay
      // readable, so there the column reaches a little higher.
      const highest = viewport.height >= 864 ? 0.66 : 0.63;
      for (const one of [keys, status, combat]) {
        // Below the list of items picked up, above the chat button, left of the health bar.
        expect(one.top).toBeGreaterThanOrEqual(highest * viewport.height);
        expect(one.bottom).toBeLessThanOrEqual(0.91 * viewport.height);
        expect(one.left).toBeGreaterThanOrEqual(0.01 * viewport.width);
        expect(one.right).toBeLessThanOrEqual(0.25 * viewport.width);
      }
      // The status line lowest, the keys on it, the meter on top; none over
      // another, and all left edges in line.
      expect(Math.abs(status.bottom - 0.905 * viewport.height)).toBeLessThanOrEqual(1);
      expect(keys.bottom).toBeLessThan(status.top);
      expect(combat.bottom).toBeLessThan(keys.top);
      expect(keys.left).toBe(status.left);
      expect(combat.left).toBe(status.left);
    }
  });

  it("keep that order with keys drawn as a keyboard, which makes the column taller", () => {
    const keys = box("keys", keyboard, FULL);
    const status = box("status", keyboard, FULL);
    const combat = box("combat", keyboard, FULL);
    expect(status).toEqual(box("status", full, FULL));
    expect(keys.bottom).toBeLessThan(status.top);
    expect(combat.bottom).toBeLessThan(keys.top);
    expect(combat.left).toBe(keys.left);
    // A full meter then reaches over the end of a long list of items picked
    // up (0.65), and stays clear of an instance's objectives (0.52).
    expect(combat.top).toBeLessThan(0.65 * FULL.height);
    expect(combat.top).toBeGreaterThan(0.6 * FULL.height);
  });

  it("grow upwards: a taller meter does not move what is below it", () => {
    const short = { ...keyboard, combat: { width: 304, height: 90 } };
    expect(box("combat", short, FULL).bottom).toBe(box("combat", keyboard, FULL).bottom);
    expect(box("status", short, FULL)).toEqual(box("status", keyboard, FULL));
    expect(box("keys", short, FULL)).toEqual(box("keys", keyboard, FULL));
  });

  it("do not move when a fight starts: the meter is the one on top", () => {
    const { combat: _, ...noFight } = keyboard;
    expect(defaultPlace("combat", noFight, FULL)).toBeNull();
    expect(box("status", noFight, FULL)).toEqual(box("status", keyboard, FULL));
    expect(box("keys", noFight, FULL)).toEqual(box("keys", keyboard, FULL));
  });

  it("close up over a widget that is not drawn", () => {
    const { status: _, ...noStatus } = full;
    expect(Math.abs(box("keys", noStatus, FULL).bottom - 0.905 * 1440)).toBeLessThanOrEqual(1);
  });

  it("are used until the user moves the widget", () => {
    expect(placeWidget("combat", {}, full, FULL)).toEqual(defaultPlace("combat", full, FULL));
    const moved: Anchor = { h: "right", v: "top", dx: 24, dy: 80 };
    expect(placeWidget("combat", { combat: moved }, full, FULL)).toEqual({
      x: 2560 - 304 - 24,
      y: 80,
    });
    // The others stay where they were.
    expect(placeWidget("status", { combat: moved }, full, FULL)).toEqual(
      defaultPlace("status", full, FULL),
    );
  });
});

describe("place and anchorAt", () => {
  it("gives back the place a widget was dropped at", () => {
    for (const viewport of [GAME, FULL, { width: 1600, height: 900 }]) {
      for (const point of [
        { x: 30, y: 40 },
        { x: 810, y: 490 },
        { x: viewport.width - 320, y: viewport.height - 130 },
        { x: 1000, y: 20 },
      ]) {
        const anchor = anchorAt(point, WIDGET, viewport);
        expect(place(anchor, WIDGET, viewport)).toEqual(point);
      }
    }
  });

  it("keeps a widget on its edge, in proportion, when the window changes size", () => {
    const anchor = anchorAt({ x: 2240, y: 1300 }, WIDGET, FULL);
    expect(anchor).toEqual<Anchor>({ h: "right", v: "bottom", dx: 20, dy: 40 });
    // Three quarters the height: three quarters the distance from the edge.
    expect(place(anchor, WIDGET, GAME)).toEqual({ x: 1920 - 300 - 15, y: 1080 - 100 - 30 });
    // A drop outside the window is first brought inside.
    expect(anchorAt({ x: 9000, y: -50 }, WIDGET, FULL)).toEqual<Anchor>({
      h: "right",
      v: "top",
      dx: 10,
      dy: 10,
    });
  });

  it("grows a widget at the bottom upwards, and one in the middle downwards", () => {
    const taller = { width: 300, height: 400 };
    const low = anchorAt({ x: 30, y: 900 }, WIDGET, GAME);
    expect(low.v).toBe("bottom");
    expect(place(low, taller, GAME).y + taller.height).toBe(900 + WIDGET.height);
    const middle = anchorAt({ x: 30, y: 480 }, WIDGET, GAME);
    expect(middle.v).toBe("middle");
    expect(place(middle, taller, GAME).y).toBe(480);
  });
});

describe("dragged", () => {
  it("moves with the cursor, which the app reports in physical pixels", () => {
    expect(dragged({ x: 100, y: 200 }, { dx: 50, dy: -20 }, 1, WIDGET, GAME)).toEqual({
      x: 150,
      y: 180,
    });
    expect(dragged({ x: 100, y: 200 }, { dx: 50, dy: -20 }, 2, WIDGET, GAME)).toEqual({
      x: 125,
      y: 190,
    });
  });

  it("stops a safe area short of the window's edges", () => {
    expect(dragged({ x: 100, y: 200 }, { dx: 9000, dy: 9000 }, 1, WIDGET, GAME)).toEqual({
      x: 1920 - 300 - SAFE_AREA,
      y: 1080 - 100 - SAFE_AREA,
    });
    expect(dragged({ x: 100, y: 200 }, { dx: -9000, dy: -9000 }, 1, WIDGET, GAME)).toEqual({
      x: SAFE_AREA,
      y: SAFE_AREA,
    });
  });
});

describe("a reset of the places", () => {
  const moved: Anchor = { h: "left", v: "bottom", dx: 30, dy: 173 };

  it("counts the widgets that were moved", () => {
    expect(movedCount({})).toBe(0);
    expect(movedCount({ status: moved, keys: moved })).toBe(2);
  });

  it("is noticed by comparing what is stored with what is drawn", () => {
    expect(sameLayout({}, {})).toBe(true);
    expect(sameLayout({ status: moved }, { status: { ...moved } })).toBe(true);
    expect(sameLayout({ status: moved }, {})).toBe(false);
    expect(sameLayout({ status: moved }, { status: { ...moved, dy: 174 } })).toBe(false);
  });
});

describe("parseLayout", () => {
  it("keeps the default place for what is missing or unreadable", () => {
    expect(parseLayout(null)).toEqual({});
    expect(parseLayout("not json")).toEqual({});
    expect(parseLayout("[1,2]")).toEqual({});
    const moved: Anchor = { h: "right", v: "top", dx: 24, dy: 80 };
    const stored = JSON.stringify({ combat: moved, keys: { h: "nowhere" }, extra: 1 });
    expect(parseLayout(stored)).toEqual({ combat: moved });
  });
});

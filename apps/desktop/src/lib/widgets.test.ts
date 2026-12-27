import { describe, expect, it } from "vitest";
import {
  type Anchor,
  anchorAt,
  clampToWindow,
  DEFAULT_LAYOUT,
  parseLayout,
  place,
  SAFE_AREA,
} from "./widgets";

const GAME = { width: 1920, height: 1080 };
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

describe("place and anchorAt", () => {
  it("puts the default widgets inside a small window too", () => {
    for (const viewport of [GAME, { width: 2560, height: 1440 }, { width: 800, height: 450 }]) {
      for (const anchor of Object.values(DEFAULT_LAYOUT)) {
        const at = place(anchor, WIDGET, viewport);
        expect(at.x).toBeGreaterThanOrEqual(SAFE_AREA);
        expect(at.y).toBeGreaterThanOrEqual(SAFE_AREA);
        expect(at.x + WIDGET.width).toBeLessThanOrEqual(viewport.width - SAFE_AREA);
        expect(at.y + WIDGET.height).toBeLessThanOrEqual(viewport.height - SAFE_AREA);
      }
    }
  });

  it("gives back the place a widget was dropped at", () => {
    for (const point of [
      { x: 30, y: 40 },
      { x: 810, y: 490 },
      { x: 1600, y: 950 },
      { x: 1000, y: 20 },
    ]) {
      const anchor = anchorAt(point, WIDGET, GAME);
      expect(place(anchor, WIDGET, GAME)).toEqual(point);
    }
  });

  it("keeps a widget on its edge when the window changes size", () => {
    const anchor = anchorAt({ x: 1600, y: 950 }, WIDGET, GAME);
    expect(anchor).toEqual<Anchor>({ h: "right", v: "bottom", dx: 20, dy: 30 });
    expect(place(anchor, WIDGET, { width: 2560, height: 1440 })).toEqual({ x: 2240, y: 1310 });
    // A drop outside the window is first brought inside.
    expect(anchorAt({ x: 9000, y: -50 }, WIDGET, GAME)).toEqual<Anchor>({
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

describe("parseLayout", () => {
  it("uses the default place for what is missing or unreadable", () => {
    expect(parseLayout(null)).toEqual(DEFAULT_LAYOUT);
    expect(parseLayout("not json")).toEqual(DEFAULT_LAYOUT);
    expect(parseLayout("[1,2]")).toEqual(DEFAULT_LAYOUT);
    const moved: Anchor = { h: "right", v: "top", dx: 24, dy: 80 };
    const stored = JSON.stringify({ combat: moved, input: { h: "nowhere" }, extra: 1 });
    expect(parseLayout(stored)).toEqual({ ...DEFAULT_LAYOUT, combat: moved });
  });
});

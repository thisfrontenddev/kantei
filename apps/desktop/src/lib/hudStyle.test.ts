import { describe, expect, it } from "vitest";
import { HUD_STYLE_NAMES, HUD_STYLES, pickStyle } from "./hudStyle";

describe("pickStyle", () => {
  it("is the default until one is chosen", () => {
    expect(pickStyle("", null)).toBe("a");
    expect(pickStyle("?window=overlay", null)).toBe("a");
  });

  it("uses the stored choice", () => {
    expect(pickStyle("?window=overlay", "d")).toBe("d");
  });

  it("lets the address override the stored choice, for previews", () => {
    expect(pickStyle("?window=overlay&style=c&fight=1", "d")).toBe("c");
  });

  it("ignores a style that does not exist", () => {
    expect(pickStyle("?style=z", "d")).toBe("d");
    expect(pickStyle("?style=z", "glass")).toBe("a");
    expect(pickStyle("?style=", null)).toBe("a");
  });

  it("names every style", () => {
    expect(HUD_STYLES.map((style) => HUD_STYLE_NAMES[style])).toEqual([
      "Floating",
      "Glass",
      "Tracker",
      "Banner",
      "Minimal",
    ]);
  });
});

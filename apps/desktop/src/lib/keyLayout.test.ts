import { describe, expect, it } from "vitest";
import {
  BOARDS,
  boardColumns,
  downKeys,
  KEY_LAYOUT_NAMES,
  KEY_LAYOUTS,
  pickKeyLayout,
  ROW_KEYS,
  rowKeys,
} from "./keyLayout";
import type { KeyView } from "./types";

/** Everything the app reads, in its order. */
const WATCHED = [
  "LMB",
  "RMB",
  "Shift",
  "E",
  "Q",
  "1",
  "2",
  "3",
  "4",
  "Space",
  "T",
  "G",
  "W",
  "A",
  "S",
  "D",
];

function keys(down: string[] = []): KeyView[] {
  return WATCHED.map((name) => ({ name, down: down.includes(name) }));
}

describe("pickKeyLayout", () => {
  it("is the left-hand keyboard until another is chosen", () => {
    expect(pickKeyLayout("", null)).toBe("board");
    expect(pickKeyLayout("?window=overlay", null)).toBe("board");
  });

  it("uses the stored choice", () => {
    expect(pickKeyLayout("?window=overlay", "row")).toBe("row");
  });

  it("lets the address override the stored choice, for previews", () => {
    expect(pickKeyLayout("?window=overlay&keys=cluster&fight=1", "board")).toBe("cluster");
  });

  it("ignores a layout that does not exist", () => {
    expect(pickKeyLayout("?keys=dvorak", "labels")).toBe("labels");
    expect(pickKeyLayout("?keys=dvorak", "wide")).toBe("board");
    expect(pickKeyLayout("?keys=", null)).toBe("board");
  });

  it("names every layout", () => {
    expect(KEY_LAYOUTS.map((layout) => KEY_LAYOUT_NAMES[layout])).toEqual([
      "Row",
      "Keyboard: used keys",
      "Keyboard: left hand",
      "Keyboard: with actions",
    ]);
  });
});

describe("rowKeys", () => {
  it("picks the nine keys with an action, in the row's order", () => {
    const row = rowKeys(keys(["W", "Q"]));
    expect(row.map((key) => key.name)).toEqual([...ROW_KEYS]);
    expect(row.filter((key) => key.down).map((key) => key.name)).toEqual(["Q"]);
  });

  it("does not depend on the order the app sends them in", () => {
    expect(rowKeys(keys().reverse()).map((key) => key.name)).toEqual([...ROW_KEYS]);
  });

  it("leaves out a key the app does not send", () => {
    const sent = keys().filter((key) => key.name !== "Shift");
    expect(rowKeys(sent).map((key) => key.name)).toEqual([
      "LMB",
      "RMB",
      "E",
      "Q",
      "1",
      "2",
      "3",
      "4",
    ]);
  });
});

describe("downKeys", () => {
  it("names the keys that are down", () => {
    expect([...downKeys(keys(["LMB", "W"]))].sort()).toEqual(["LMB", "W"]);
    expect(downKeys(keys()).size).toBe(0);
  });
});

describe("the keyboard layouts", () => {
  const boards = Object.entries(BOARDS);

  it("place every key with an action once; the mouse buttons are drawn beside", () => {
    const onBoard = ROW_KEYS.filter((name) => name !== "LMB" && name !== "RMB");
    for (const [, board] of boards) {
      const names = board.rows.flatMap((row) => row.caps.map((cap) => cap.name));
      for (const name of onBoard) {
        expect(names.filter((one) => one === name)).toHaveLength(1);
      }
      expect(names).not.toContain("LMB");
      expect(new Set(names).size).toBe(names.length);
    }
  });

  it("never put two keys of a row on the same spot", () => {
    for (const [, board] of boards) {
      for (const row of board.rows) {
        let taken = 0;
        for (const cap of [...row.caps].sort((a, b) => a.x - b.x)) {
          expect(cap.x).toBeGreaterThanOrEqual(taken);
          taken = cap.x + cap.w;
        }
      }
    }
  });

  it("keep each row further right than the one above, like a keyboard", () => {
    const at = (id: keyof typeof BOARDS, name: string) =>
      BOARDS[id].rows.flatMap((row) => row.caps).find((cap) => cap.name === name)?.x;
    expect(["1", "Q", "A"].map((name) => at("board", name))).toEqual([1, 1.5, 1.75]);
    // Q sits between 1 and 2, E between 3 and 4.
    expect(at("cluster", "1")).toBe(1);
    expect(at("cluster", "Q")).toBe(1.5);
    expect(at("cluster", "E")).toBe(3.5);
  });

  it("show the movement keys and the other read keys on the left-hand board only", () => {
    const names = (id: keyof typeof BOARDS) =>
      BOARDS[id].rows.flatMap((row) => row.caps.map((cap) => cap.name));
    for (const name of ["W", "A", "S", "D", "T", "G", "Space"]) {
      expect(names("board")).toContain(name);
      expect(names("cluster")).not.toContain(name);
      expect(names("labels")).not.toContain(name);
    }
  });

  it("put each caption under keys of its row", () => {
    for (const [, board] of boards) {
      for (const row of board.rows) {
        for (const caption of row.captions) {
          const under = row.caps.filter(
            (cap) => cap.x >= caption.x && cap.x + cap.w <= caption.x + caption.w,
          );
          expect(under.length).toBeGreaterThan(0);
        }
      }
    }
    expect(BOARDS.labels.mouse).toEqual(["Attack", "Dodge"]);
    expect(BOARDS.cluster.mouse).toBeNull();
  });

  it("are as wide as their widest row", () => {
    expect(boardColumns(BOARDS.cluster)).toBe(5);
    expect(boardColumns(BOARDS.board)).toBe(6.75);
    expect(boardColumns(BOARDS.labels)).toBe(5);
  });
});

import { describe, expect, it } from "vitest";
import {
  asciiChar,
  byteToHex,
  fileName,
  formatBytes,
  formatCount,
  formatDuration,
  formatOffset,
  hexToBytes,
  niceCeil,
  shiftBytes,
} from "./format";

describe("formatCount", () => {
  it("writes small numbers in full and compacts large ones", () => {
    expect(formatCount(0)).toBe("0");
    expect(formatCount(1284)).toBe("1,284");
    expect(formatCount(12_900)).toBe("12.9K");
    expect(formatCount(20_000)).toBe("20K");
    expect(formatCount(4_200_000)).toBe("4.2M");
  });
});

describe("formatBytes", () => {
  it("uses decimal units", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1_400)).toBe("1.4 kB");
    expect(formatBytes(3_000_000)).toBe("3 MB");
    expect(formatBytes(2_500_000_000)).toBe("2.50 GB");
  });
});

describe("formatDuration", () => {
  it("scales units with length", () => {
    expect(formatDuration(400_000)).toBe("0.4s");
    expect(formatDuration(245_000_000)).toBe("4m 05s");
    expect(formatDuration(3_720_000_000)).toBe("1h 02m");
    expect(formatDuration(-5)).toBe("0.0s");
  });
});

describe("formatOffset", () => {
  it("is relative to the origin", () => {
    expect(formatOffset(12_345_000, 0)).toBe("12.345");
    expect(formatOffset(1_500_000, 1_000_000)).toBe("0.500");
  });
});

describe("fileName", () => {
  it("handles both separators", () => {
    expect(fileName("C:\\data\\captures\\nte-1.pcap")).toBe("nte-1.pcap");
    expect(fileName("/tmp/a/b.pcap")).toBe("b.pcap");
    expect(fileName("sample")).toBe("sample");
  });
});

describe("hex helpers", () => {
  it("round-trips bytes", () => {
    const bytes = hexToBytes("00ff7a");
    expect(Array.from(bytes)).toEqual([0, 255, 122]);
    expect(Array.from(bytes, byteToHex).join("")).toBe("00ff7a");
    expect(hexToBytes("").length).toBe(0);
  });

  it("shows printable characters only", () => {
    expect(asciiChar(0x41)).toBe("A");
    expect(asciiChar(0x00)).toBe(".");
    expect(asciiChar(0x7f)).toBe(".");
  });
});

describe("shiftBytes", () => {
  it("reveals a string observed on the wire two bits into a byte", () => {
    // "CardPool_NewRole" as an Unreal FString, as captured by the community
    // nte-exporter project. The same vector is tested in nte-protocol.
    const wire = hexToBytes("440000000c85c99141bdbdb17d3995dd49bdb19501");
    const view = shiftBytes(wire, 2);
    expect(Array.from(view.slice(0, 4))).toEqual([17, 0, 0, 0]);
    expect(String.fromCharCode(...view.slice(4, 20))).toBe("CardPool_NewRole");
  });

  it("is the identity at shift 0 and shortens otherwise", () => {
    const bytes = hexToBytes("abcd");
    expect(shiftBytes(bytes, 0)).toBe(bytes);
    expect(shiftBytes(bytes, 4).length).toBe(1);
    expect(shiftBytes(new Uint8Array(0), 3).length).toBe(0);
  });
});

describe("niceCeil", () => {
  it("rounds up to 1, 2 or 5 times a power of ten", () => {
    expect(niceCeil(0)).toBe(1);
    expect(niceCeil(1)).toBe(1);
    expect(niceCeil(3)).toBe(5);
    expect(niceCeil(17)).toBe(20);
    expect(niceCeil(50)).toBe(50);
    expect(niceCeil(51)).toBe(100);
    expect(niceCeil(1_234)).toBe(2_000);
  });
});

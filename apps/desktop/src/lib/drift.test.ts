import { describe, expect, it } from "vitest";
import { driftDetail, driftKinds, driftLine, driftSeenLine } from "./drift";
import type { DriftReport } from "./types";

const report = (kind: string, title: string, count = 1): DriftReport => ({
  id: 1,
  kind,
  title,
  key: "822",
  kanteiVersion: "0.1.0",
  gameDataVersion: "1.6.6 (CN)",
  gameVersion: null,
  expected: "call 822",
  came: "no call",
  count,
  firstSeenUs: 1_000_000,
  lastSeenUs: 2_000_000,
  sessionId: 4,
  sample: "t-0.17s call 823 bits 1 data 01",
});

describe("driftLine", () => {
  it("says nothing without reports or during a fight", () => {
    expect(driftLine([], false)).toBeNull();
    expect(driftLine([report("fight_state_call", "Fight state call")], true)).toBeNull();
  });

  it("stays short, and names the kinds in the tooltip", () => {
    const one = [report("fight_state_call", "Fight state call", 3)];
    expect(driftLine(one, false)).toBe("Traffic changed");
    expect(driftDetail(one)).toContain("1 report (Fight state call)");
    const four = [
      ...one,
      report("fight_state_call", "Fight state call"),
      report("effect_name", "Unknown effect"),
      report("reward_name", "Unknown reward"),
    ];
    expect(driftKinds(four)).toEqual(["Fight state call", "Unknown effect", "Unknown reward"]);
    expect(driftLine(four, false)).toBe("Traffic changed");
    expect(driftDetail(four)).toContain(
      "4 reports (Fight state call, Unknown effect, Unknown reward)",
    );
  });
});

describe("driftSeenLine", () => {
  it("gives the count and both versions", () => {
    expect(driftSeenLine(report("skill_call", "Skill calls"))).toBe(
      "Seen once with Kantei 0.1.0 and game data 1.6.6 (CN); game client version not in the traffic.",
    );
    const seen = { ...report("skill_call", "Skill calls", 12), gameVersion: "1.6.7" };
    expect(driftSeenLine(seen)).toBe(
      "Seen 12 times with Kantei 0.1.0 and game data 1.6.6 (CN); game client 1.6.7.",
    );
  });
});

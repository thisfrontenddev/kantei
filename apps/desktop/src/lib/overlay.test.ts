import { describe, expect, it } from "vitest";
import { overlayView, placeDetail, placeLabel, placeShort } from "./overlay";
import type { Fight, Location, Status } from "./types";

const SECOND = 1_000_000;

const clockTricks: Location = {
  place: {
    kind: "instance",
    id: "DLC_equipment_001",
    name: "Clock Tricks",
    category: "Console",
    level: 6,
  },
  sinceUs: 90 * SECOND,
};
const openWorld: Location = { place: { kind: "openWorld" }, sinceUs: 10 * SECOND };
const nestboundBird: Location = {
  place: {
    kind: "activity",
    id: "WorldBoss_Boss33",
    name: "Nestbound Bird",
    category: "Anomaly Hunt",
  },
  sinceUs: 95 * SECOND,
};

function fight(overrides: Partial<Fight> = {}): Fight {
  return {
    startedAtUs: 100 * SECOND,
    startedBy: "stateCall",
    endedAtUs: null,
    endedBy: null,
    hitReports: 3,
    firstHitUs: 100 * SECOND,
    lastHitUs: 101 * SECOND,
    ...overrides,
  };
}

function status(overrides: Partial<Status> = {}): Status {
  return {
    mode: "live",
    sessionId: 7,
    source: "nte.pcap",
    localIp: "10.2.0.2",
    filtering: true,
    gamePids: [31044],
    startedAtUs: 0,
    lastPacketUs: 200 * SECOND,
    ignoredPackets: 0,
    lastError: null,
    combat: { current: null, last: null, fights: 0, startedByHits: 0 },
    recording: null,
    location: null,
    ...overrides,
  };
}

describe("placeLabel", () => {
  it("names an instance with what it is for and its difficulty", () => {
    expect(placeLabel(clockTricks)).toBe("Clock Tricks · Console · difficulty 6");
  });

  it("falls back to the id for an instance without a name", () => {
    const unknown: Location = {
      place: { kind: "instance", id: "Abyss_03", name: null, category: null, level: 2 },
      sinceUs: 0,
    };
    expect(placeLabel(unknown)).toBe("Abyss_03 · difficulty 2");
    expect(placeDetail(unknown)).toContain("Abyss_03");
  });

  it("does not call the number of a Beyond the Rails stage a difficulty", () => {
    const stage: Location = {
      place: {
        kind: "instance",
        id: "Abyss_16",
        name: "Heart Circle",
        category: "Beyond the Rails",
        level: 12,
      },
      sinceUs: 0,
    };
    expect(placeLabel(stage)).toBe("Heart Circle · Beyond the Rails · level 12");
  });

  it("names a marked part of the open world by its boss, with no number", () => {
    expect(placeLabel(nestboundBird)).toBe("Nestbound Bird · Anomaly Hunt");
    expect(placeDetail(nestboundBird)).toContain("WorldBoss_Boss33");
    expect(placeDetail(nestboundBird)).toContain("open world");
    const unnamed: Location = {
      place: { kind: "activity", id: "WorldBoss_Boss99", name: null, category: null },
      sinceUs: 0,
    };
    expect(placeLabel(unnamed)).toBe("WorldBoss_Boss99");
    expect(placeShort(unnamed)).toBe("WorldBoss_Boss99");
  });

  it("tells the open world from a location that was never announced", () => {
    expect(placeLabel(openWorld)).toBe("Open world");
    expect(placeLabel(null)).toBe("Location not known yet");
    expect(placeDetail(null)).toContain("login");
  });
});

describe("placeShort", () => {
  it("drops what the instance is for", () => {
    expect(placeShort(clockTricks)).toBe("Clock Tricks · difficulty 6");
    expect(placeShort(nestboundBird)).toBe("Nestbound Bird");
    expect(placeShort(openWorld)).toBe("Open world");
    expect(placeShort(null)).toBe("Location unknown");
    const stage: Location = {
      place: {
        kind: "instance",
        id: "Abyss_17",
        name: null,
        category: "Beyond the Rails",
        level: 12,
      },
      sinceUs: 0,
    };
    expect(placeShort(stage)).toBe("Abyss_17 · level 12");
  });
});

describe("overlayView", () => {
  it("says so when nothing is being captured", () => {
    for (const idle of [null, status({ mode: "idle" })]) {
      const view = overlayView(idle, 0);
      expect(view.tone).toBe("off");
      expect(view.headline).toBe("Not capturing");
      expect(view.place).toBe("");
      expect(view.recording).toBe(false);
    }
  });

  it("waits while a capture has not found the game", () => {
    const view = overlayView(status({ gamePids: [] }), 0);
    expect(view.tone).toBe("waiting");
    expect(view.headline).toBe("Waiting for the game");
  });

  it("says so when the game runs but nothing of it arrives", () => {
    const heard = { startedAtUs: 100 * SECOND, lastPacketUs: 150 * SECOND };
    expect(overlayView(status(heard), 159 * SECOND).headline).toBe("Out of combat");
    const view = overlayView(status(heard), 160 * SECOND);
    expect([view.tone, view.headline]).toEqual(["waiting", "No game traffic"]);
    // A capture that has heard nothing yet counts from its start.
    const deaf = status({ startedAtUs: 100 * SECOND, lastPacketUs: null });
    expect(overlayView(deaf, 105 * SECOND).headline).toBe("Out of combat");
    expect(overlayView(deaf, 111 * SECOND).headline).toBe("No game traffic");
  });

  it("shows a fight in progress, where it is and that it is recorded", () => {
    const view = overlayView(
      status({
        combat: { current: fight(), last: null, fights: 0, startedByHits: 0 },
        location: clockTricks,
        recording: "fight-20261227-093154.mp4",
      }),
      112.4 * SECOND,
    );
    expect(view).toEqual({
      tone: "combat",
      headline: "In combat 0:12",
      place: "Clock Tricks · difficulty 6",
      recording: true,
    });
  });

  it("is calm between fights", () => {
    const last = fight({ endedAtUs: 110 * SECOND, endedBy: "stateCall" });
    const view = overlayView(
      status({
        combat: { current: null, last, fights: 2, startedByHits: 0 },
        location: openWorld,
      }),
      200 * SECOND,
    );
    expect(view.tone).toBe("calm");
    expect(view.headline).toBe("Out of combat");
    expect(view.place).toBe("Open world");
  });
});

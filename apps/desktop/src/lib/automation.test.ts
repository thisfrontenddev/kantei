import { describe, expect, it } from "vitest";
import { autoCaptureLine, automationGap, autostartLine, recorderLine } from "./automation";
import type { AutoCaptureStatus, AutoState, AutostartStatus } from "./types";

const auto = (state: AutoState, error: string | null = null): AutoCaptureStatus => ({
  enabled: state !== "off",
  state,
  error,
});
const startup = (enabled: boolean, pointsHere = enabled): AutostartStatus => ({
  supported: true,
  enabled,
  pointsHere,
  command: enabled && !pointsHere ? "C:\\Old\\nte-companion.exe" : null,
});

describe("recorderLine", () => {
  const recorder = {
    enabled: true,
    ffmpeg: "C:\\ffmpeg.exe",
    directory: "C:\\recordings",
    keepDays: 7,
    videos: 0,
    videoBytes: 0,
  };

  it("says when the next fight will be recorded", () => {
    expect(recorderLine(recorder, true)).toBe("On: the next fight will be recorded.");
    expect(recorderLine(recorder, false)).toContain("only seen while a capture is running");
    expect(recorderLine({ ...recorder, enabled: false }, true)).toBe("Off.");
  });

  it("says when ffmpeg is missing, on or off", () => {
    expect(recorderLine({ ...recorder, ffmpeg: null }, true)).toContain("nothing will be recorded");
    expect(recorderLine({ ...recorder, enabled: false, ffmpeg: null }, true)).toContain(
      "needed to record",
    );
  });
});

describe("autoCaptureLine", () => {
  it("has a sentence for every state", () => {
    const states: AutoState[] = [
      "off",
      "needsAdmin",
      "waitingForGame",
      "capturing",
      "manualCapture",
      "paused",
      "starting",
    ];
    const lines = states.map((state) => autoCaptureLine(auto(state)));
    expect(new Set(lines).size).toBe(states.length);
    expect(lines[0]).toMatch(/^Off\./);
    for (const line of lines.slice(1)) expect(line).toMatch(/^On/);
  });

  it("says why a start failed", () => {
    expect(autoCaptureLine(auto("starting", "no network adapter"))).toBe(
      "On. The capture could not start (no network adapter). Trying again shortly.",
    );
  });
});

describe("autostartLine", () => {
  it("tells a task for another copy of the app apart", () => {
    expect(autostartLine(startup(false))).toMatch(/^Off\./);
    expect(autostartLine(startup(true))).toMatch(/without a prompt\.$/);
    expect(autostartLine(startup(true, false))).toContain("(C:\\Old\\nte-companion.exe)");
    expect(autostartLine({ ...startup(false), supported: false })).toBe(
      "Only available on Windows.",
    );
  });
});

describe("automationGap", () => {
  it("is silent when both are off or both are on", () => {
    expect(automationGap(auto("off"), startup(false))).toBeNull();
    expect(automationGap(auto("waitingForGame"), startup(true))).toBeNull();
  });

  it("points at the missing half", () => {
    expect(automationGap(auto("off"), startup(true))).toContain("automatic capture is off");
    expect(automationGap(auto("capturing"), startup(false))).toContain("Start with Windows");
    expect(automationGap(auto("capturing"), startup(true, false))).toContain("Start with Windows");
  });
});

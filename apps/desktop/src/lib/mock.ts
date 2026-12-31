// A simulated backend for working on the UI in a plain browser (`bun run web:dev`).
// Everything it produces is made up: random bytes plus a few "Sample_" strings
// embedded the way Unreal writes them. It is never used inside the Tauri shell.

import type { Backend } from "./backend";
import { byteToHex } from "./format";
import { createMockFights, isSeed } from "./mockFights";
import { MOCK_AFTER_FIGHT_US, MOCK_IN_FIGHT_US, mockOverlayState } from "./mockOverlay";
import { createMockPullReport, emptyPullReport } from "./mockPulls";
import type {
  AppInfo,
  Direction,
  FlowStat,
  FoundString,
  Mode,
  PacketDetail,
  PacketSummary,
  PollResult,
  RateBucket,
  Stats,
  Status,
} from "./types";

const SERVER = "203.0.113.10:20001";
const LOCAL_PORT = 51_820;
const TICK_US = 33_333;
const NAMES = ["Sample_DamageEvent", "Sample_SkillCast", "Sample_BuffApplied", "CardPool_NewRole"];

interface MockPacket {
  summary: PacketSummary;
  payload: Uint8Array;
  fstrings: FoundString[];
}

/** Bytes of an Unreal FString placed `shift` bits into a byte, inside random filler. */
function payloadWithString(text: string, shift: number, random: () => number) {
  const lead = 12;
  const body = new Uint8Array(4 + text.length + 1);
  new DataView(body.buffer).setInt32(0, text.length + 1, true);
  for (let index = 0; index < text.length; index++) body[4 + index] = text.charCodeAt(index);

  const payload = new Uint8Array(lead + body.length + 1 + 24);
  for (let index = 0; index < payload.length; index++) {
    const inString = index >= lead && index <= lead + body.length;
    payload[index] = inString ? 0 : Math.floor(random() * 256);
  }
  for (let index = 0; index < body.length; index++) {
    const value = body[index] ?? 0;
    const at = lead + index;
    payload[at] = ((payload[at] ?? 0) | (value << shift)) & 0xff;
    payload[at + 1] = ((payload[at + 1] ?? 0) | (value >> (8 - shift))) & 0xff;
  }
  const fstrings: FoundString[] = [{ bitOffset: lead * 8 + shift, text, wide: false }];
  return { payload, fstrings };
}

export function createMockBackend(): Backend {
  let seed = 0x4e5445;
  const random = () => {
    seed = (Math.imul(seed, 1_664_525) + 1_013_904_223) >>> 0;
    return seed / 0x1_0000_0000;
  };

  let epoch = 0;
  let mode: Mode = "idle";
  let source: string | null = null;
  let startedAtUs: number | null = null;
  let packets: MockPacket[] = [];
  let generatedUntilUs = 0;
  let tick = 0;

  const nowUs = () => Date.now() * 1_000;

  const push = (
    tsUs: number,
    direction: Direction,
    payload: Uint8Array,
    extra?: MockPacket["fstrings"],
  ) => {
    const fstrings = extra ?? [];
    packets.push({
      summary: {
        id: packets.length + 1,
        tsUs,
        direction,
        transport: "udp",
        localPort: LOCAL_PORT,
        remote: SERVER,
        len: payload.length,
        label: null,
        strings: fstrings.map((found) => found.text),
      },
      payload,
      fstrings,
    });
  };

  const randomBytes = (length: number) =>
    Uint8Array.from({ length }, () => Math.floor(random() * 256));

  const emitTick = (tsUs: number) => {
    tick += 1;
    push(tsUs, "outbound", randomBytes(24 + Math.floor(random() * 64)));
    const burst = tick % 300 > 200 ? 3 : 1;
    for (let index = 0; index < burst; index++) {
      if (tick % 45 === 7 && index === 0) {
        const name = NAMES[Math.floor(random() * NAMES.length)] ?? "Sample_DamageEvent";
        const made = payloadWithString(name, Math.floor(random() * 8), random);
        push(tsUs + 4_000, "inbound", made.payload, made.fstrings);
      } else {
        push(tsUs + 4_000 + index * 900, "inbound", randomBytes(60 + Math.floor(random() * 600)));
      }
    }
  };

  const reset = (nextMode: Mode, nextSource: string, startUs: number) => {
    epoch += 1;
    mode = nextMode;
    source = nextSource;
    startedAtUs = startUs;
    packets = [];
    generatedUntilUs = startUs;
    tick = 0;
  };

  const generateUntil = (untilUs: number) => {
    while (generatedUntilUs + TICK_US <= untilUs) {
      generatedUntilUs += TICK_US;
      emitTick(generatedUntilUs);
    }
  };

  const status = (): Status => ({
    mode,
    sessionId: mode === "live" ? 1 : null,
    source,
    localIp: source ? "192.168.1.50" : null,
    filtering: mode === "live",
    gamePids: mode === "live" ? [4242] : [],
    startedAtUs,
    lastPacketUs: packets.at(-1)?.summary.tsUs ?? null,
    ignoredPackets: mode === "live" ? Math.floor(packets.length * 2.4) : 0,
    lastError: null,
    combat: { current: null, last: null, fights: 0, startedByHits: 0 },
    recording: null,
    location: mode === "live" ? { place: { kind: "openWorld" }, sinceUs: startedAtUs ?? 0 } : null,
  });

  const stats = (): Stats => {
    const buckets = new Map<number, RateBucket>();
    const flow: FlowStat = {
      transport: "udp",
      remote: SERVER,
      localPort: LOCAL_PORT,
      packetsIn: 0,
      packetsOut: 0,
      bytesIn: 0,
      bytesOut: 0,
      lastTsUs: 0,
    };
    for (const { summary } of packets) {
      const t = Math.floor(summary.tsUs / 1_000_000);
      const bucket = buckets.get(t) ?? { t, packetsIn: 0, packetsOut: 0, bytesIn: 0, bytesOut: 0 };
      if (summary.direction === "inbound") {
        bucket.packetsIn += 1;
        bucket.bytesIn += summary.len;
        flow.packetsIn += 1;
        flow.bytesIn += summary.len;
      } else {
        bucket.packetsOut += 1;
        bucket.bytesOut += summary.len;
        flow.packetsOut += 1;
        flow.bytesOut += summary.len;
      }
      flow.lastTsUs = summary.tsUs;
      buckets.set(t, bucket);
    }
    const lastTs = packets.at(-1)?.summary.tsUs ?? nowUs();
    const end = Math.floor((mode === "live" ? nowUs() : lastTs) / 1_000_000);
    const series: RateBucket[] = [];
    for (let t = end - 59; t <= end; t++) {
      series.push(buckets.get(t) ?? { t, packetsIn: 0, packetsOut: 0, bytesIn: 0, bytesOut: 0 });
    }
    return {
      packetsIn: flow.packetsIn,
      packetsOut: flow.packetsOut,
      bytesIn: flow.bytesIn,
      bytesOut: flow.bytesOut,
      series,
      flows: packets.length > 0 ? [flow] : [],
      flowCount: packets.length > 0 ? 1 : 0,
    };
  };

  let info: AppInfo = {
    version: "0.1.0-preview",
    dataDir: "(browser preview)",
    diagnostics: {
      supported: true,
      elevated: true,
      localIp: "192.168.1.50",
      localIpError: null,
      processNames: ["HTGame.exe"],
      gamePids: [],
      gameUdpPorts: [],
      gameTcpPorts: [],
    },
    autoCapture: { enabled: false, state: "off", error: null },
    autostart: { supported: true, enabled: false, pointsHere: false, command: null },
    recorder: {
      enabled: false,
      ffmpeg: "C:\\Tools\\ffmpeg\\bin\\ffmpeg.exe",
      directory: "C:\\Users\\you\\AppData\\Roaming\\dev.kantei.desktop\\recordings",
      keepDays: 7,
      videos: 4,
      videoBytes: 412_000_000,
    },
    overlay: { enabled: true },
    // Made up, as everything here: what a game update would leave behind.
    drift: [
      {
        id: 2,
        kind: "fight_state_call",
        title: "Fight state call",
        key: "822",
        kanteiVersion: "0.1.0-preview",
        gameDataVersion: "1.6.6 (CN)",
        gameVersion: null,
        expected:
          "call 822 of the client's actor channel, 1 bit set, before the first hit report of a fight, and cleared after its last",
        came: "a fight of 12 hit reports was started by its hits; the call never came",
        count: 3,
        firstSeenUs: Date.now() * 1000 - 5_400_000_000,
        lastSeenUs: Date.now() * 1000 - 1_800_000_000,
        sessionId: 4,
        sample:
          "t-0.23s call 500 bits 8 data 93\nt-0.17s call 823 bits 1 data 01\nt-0.10s call 500 bits 8 data 97",
        current: true,
      },
      {
        id: 1,
        kind: "effect_name",
        title: "Unknown effect",
        key: "4821",
        kanteiVersion: "0.0.9-preview",
        gameDataVersion: "1.6.6 (CN)",
        gameVersion: null,
        expected: "an effect number that effects.json names (game data 1.6.6 (CN))",
        came: "effect 4821 dealt a hit by character 1036",
        count: 41,
        firstSeenUs: Date.now() * 1000 - 9_000_000_000,
        lastSeenUs: Date.now() * 1000 - 1_900_000_000,
        sessionId: 4,
        sample: "effect 4821",
        current: false,
      },
    ],
  };

  // The overlay preview: a made-up fight that repeats, and widgets that can
  // be dragged with the mouse while Alt is held. Over the game the app
  // follows the mouse itself, because the overlay's window never gets it;
  // here the page's own mouse events stand in for that.
  // The page's address can ask for one state, held still, to look at it
  // without waiting or pressing anything: `?fight=1` in a fight, `?fight=0`
  // after one, `?movable=1` as while Alt is held.
  const overlaySince = nowUs();
  const asked = new URLSearchParams(typeof window === "undefined" ? "" : window.location.search);
  const heldAtUs =
    asked.get("fight") === "1"
      ? MOCK_IN_FIGHT_US
      : asked.get("fight") === "0"
        ? MOCK_AFTER_FIGHT_US
        : null;
  // `?seed=long` shows another set of made-up fights: see `SEEDS`. An empty one
  // has no pulls either, like a first start.
  const askedSeed = asked.get("seed");
  const seedName = isSeed(askedSeed) ? askedSeed : "mixed";
  const alwaysMovable = asked.get("movable") === "1";
  let altDown = false;
  let overlayRegions: [number, number, number, number][] = [];
  let overlayDrag: { widget: number; fromX: number; fromY: number; dx: number; dy: number } | null =
    null;
  if (typeof window !== "undefined") {
    window.addEventListener("keydown", (event) => {
      if (event.key === "Alt") {
        altDown = true;
        event.preventDefault();
      }
    });
    window.addEventListener("keyup", (event) => {
      if (event.key !== "Alt") return;
      altDown = false;
      overlayDrag = null;
    });
    window.addEventListener("blur", () => {
      altDown = false;
      overlayDrag = null;
    });
    window.addEventListener("mousedown", (event) => {
      if (!(altDown || alwaysMovable) || event.button !== 0) return;
      const widget = overlayRegions.findIndex(
        ([x, y, width, height]) =>
          width > 0 &&
          height > 0 &&
          event.clientX >= x &&
          event.clientX < x + width &&
          event.clientY >= y &&
          event.clientY < y + height,
      );
      if (widget < 0) return;
      overlayDrag = { widget, fromX: event.clientX, fromY: event.clientY, dx: 0, dy: 0 };
      event.preventDefault();
    });
    window.addEventListener("mousemove", (event) => {
      if (!overlayDrag) return;
      // The app reports physical pixels.
      const ratio = window.devicePixelRatio || 1;
      overlayDrag = {
        ...overlayDrag,
        dx: (event.clientX - overlayDrag.fromX) * ratio,
        dy: (event.clientY - overlayDrag.fromY) * ratio,
      };
    });
    window.addEventListener("mouseup", () => {
      overlayDrag = null;
    });
  }

  return {
    appInfo: async () => info,
    setAutoCapture: async (enabled) => {
      const state = enabled ? "waitingForGame" : "off";
      info = { ...info, autoCapture: { enabled, state, error: null } };
      return info;
    },
    setRecordFights: async (enabled) => {
      info = { ...info, recorder: { ...info.recorder, enabled } };
      return info;
    },
    setVideoKeepDays: async (keepDays) => {
      info = { ...info, recorder: { ...info.recorder, keepDays } };
      return info;
    },
    setAutostart: async (enabled) => {
      info = { ...info, autostart: { ...info.autostart, enabled, pointsHere: enabled } };
      return info;
    },
    startCapture: async () => {
      reset("live", "(simulated capture)", nowUs());
      return status();
    },
    stopCapture: async () => {
      if (mode === "live") generateUntil(nowUs());
      mode = "idle";
      return status();
    },
    poll: async (after, limit): Promise<PollResult> => {
      if (mode === "live") generateUntil(nowUs());
      const start = after ?? 0;
      const slice = packets.slice(start, start + limit).map((packet) => packet.summary);
      return {
        epoch,
        status: status(),
        stats: stats(),
        packets: slice,
        firstId: packets.length > 0 ? 1 : null,
        lastId: packets.length > 0 ? packets.length : null,
        hasMore: start + slice.length < packets.length,
      };
    },
    packet: async (id): Promise<PacketDetail | null> => {
      const packet = packets[id - 1];
      if (!packet) return null;
      return {
        summary: packet.summary,
        payloadHex: Array.from(packet.payload, byteToHex).join(""),
        fstrings: packet.fstrings,
        asciiRuns: [],
      };
    },
    sessions: async () => [],
    openSession: async () => status(),
    openCaptureFile: async () => null,
    ...createMockFights(nowUs(), seedName === "mixed" ? 40 : 0, seedName),
    pullReport: async (session) =>
      seedName === "empty" ? emptyPullReport() : createMockPullReport(session),
    loadSample: async () => {
      // Whole seconds, so the first and last chart buckets are complete.
      const start = Math.floor(nowUs() / 1_000_000) * 1_000_000 - 30_000_000;
      reset("idle", "sample", start);
      generateUntil(start + 30_000_000);
      return status();
    },
    setOverlay: async (enabled) => {
      info = { ...info, overlay: { enabled } };
      return info;
    },
    overlayState: async () =>
      mockOverlayState(
        status(),
        overlaySince,
        heldAtUs === null ? nowUs() : overlaySince + heldAtUs,
        altDown || alwaysMovable,
        overlayDrag && { widget: overlayDrag.widget, dx: overlayDrag.dx, dy: overlayDrag.dy },
      ),
    setOverlayRegions: async (regions) => {
      overlayRegions = regions;
    },
    relaunchElevated: async () => {},
    quit: async () => {},
  };
}

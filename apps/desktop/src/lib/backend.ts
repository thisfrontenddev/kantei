// The UI's only door to the Rust side. Commands are defined in
// src-tauri/src/commands.rs; keep the two files in sync.

import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { createMockBackend } from "./mock";
import type {
  AppInfo,
  FightDetail,
  FightList,
  OverlayState,
  PacketDetail,
  PollResult,
  PullReport,
  RereadReport,
  SessionRow,
  ShownVideo,
  Status,
} from "./types";

export interface Backend {
  appInfo(): Promise<AppInfo>;
  /** Switch "capture while the game runs" on or off; the setting is kept. */
  setAutoCapture(enabled: boolean): Promise<AppInfo>;
  /** Create or remove the Windows task that starts the app at sign-in. */
  setAutostart(enabled: boolean): Promise<AppInfo>;
  /** Switch the screen recording of fights on or off; the setting is kept. */
  setRecordFights(enabled: boolean): Promise<AppInfo>;
  /** Choose how many days a fight's video is kept; null keeps every video. */
  setVideoKeepDays(days: number | null): Promise<AppInfo>;
  startCapture(captureAll: boolean): Promise<Status>;
  stopCapture(): Promise<Status>;
  /** Status, statistics and up to `limit` packets newer than `after` (null = from the oldest). */
  poll(after: number | null, limit: number): Promise<PollResult>;
  packet(id: number): Promise<PacketDetail | null>;
  sessions(): Promise<SessionRow[]>;
  openSession(id: number): Promise<Status>;
  /** Ask for a pcap file and load it. Resolves to null when the dialog is cancelled. */
  openCaptureFile(): Promise<Status | null>;
  loadSample(): Promise<Status>;
  /**
   * Pull history decoded from one recorded capture. With `session` null, the
   * newest capture that holds any; `sessionId` is null when none does.
   */
  pullReport(session: number | null): Promise<PullReport>;
  /**
   * The latest stored fights, newest first; null when nothing changed since
   * the list whose revision is `known`.
   */
  fights(limit: number, known: string | null): Promise<FightList | null>;
  /** One stored fight with its whole timeline. */
  fight(id: number): Promise<FightDetail>;
  /** Read a fight's hits again from its capture, or every fight's with null. */
  rereadFights(id: number | null): Promise<RereadReport>;
  /** Open a fight's video in the program Windows opens such files with. */
  openFightVideo(id: number): Promise<void>;
  /**
   * Show a fight's video in its folder in Explorer, with its small copy to
   * send selected; that copy is made first when it is not there yet.
   */
  showFightVideo(id: number): Promise<ShownVideo>;
  /** Lock a fight, so the clean-up keeps its video, or unlock it. */
  setFightLocked(id: number, locked: boolean): Promise<FightDetail>;
  /** Switch the overlay on or off; the setting is kept. */
  setOverlay(visible: boolean): Promise<AppInfo>;
  /** What the overlay page draws: status, keys, the latest fights and a drag in progress. */
  overlayState(): Promise<OverlayState>;
  /**
   * Tell the app where the overlay's widgets are: one `[x, y, width, height]`
   * per widget, in the order of `WIDGETS`, in page pixels of `scale` physical
   * pixels, and zeros for a widget that is not drawn. The app uses them to
   * tell which widget the mouse grabs while Alt is held.
   */
  setOverlayRegions(regions: [number, number, number, number][], scale: number): Promise<void>;
  relaunchElevated(): Promise<void>;
  /** Leave the app, also when closing the window would only hide it. */
  quit(): Promise<void>;
}

/** True inside the Tauri shell; false when the UI is opened in a plain browser. */
export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const tauriBackend: Backend = {
  appInfo: () => invoke("app_info"),
  setAutoCapture: (enabled) => invoke("set_auto_capture", { enabled }),
  setAutostart: (enabled) => invoke("set_autostart", { enabled }),
  setRecordFights: (enabled) => invoke("set_record_fights", { enabled }),
  setVideoKeepDays: (days) => invoke("set_video_keep_days", { days }),
  startCapture: (captureAll) => invoke("start_capture", { captureAll }),
  stopCapture: () => invoke("stop_capture"),
  poll: (after, limit) => invoke("poll", { after, limit }),
  packet: (id) => invoke("packet", { id }),
  sessions: () => invoke("sessions"),
  openSession: (id) => invoke("open_session", { id }),
  openCaptureFile: async () => {
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "Packet capture", extensions: ["pcap"] }],
    });
    if (typeof path !== "string") return null;
    return invoke<Status>("open_capture_file", { path });
  },
  loadSample: () => invoke("load_sample"),
  pullReport: (session) => invoke("pull_report", { session }),
  fights: (limit, known) => invoke("fights", { limit, known }),
  fight: (id) => invoke("fight", { id }),
  rereadFights: (id) => invoke("reread_fights", { id }),
  openFightVideo: (id) => invoke("open_fight_video", { id }),
  showFightVideo: (id) => invoke("show_fight_video", { id }),
  setFightLocked: (id, locked) => invoke("set_fight_locked", { id, locked }),
  setOverlay: (visible) => invoke("set_overlay", { visible }),
  overlayState: () => invoke("overlay_state"),
  setOverlayRegions: (regions, scale) => invoke("set_overlay_regions", { regions, scale }),
  relaunchElevated: () => invoke("relaunch_elevated"),
  quit: () => invoke("quit"),
};

// Outside Tauri (UI development in a browser) a simulated backend stands in.
export const backend: Backend = isTauri ? tauriBackend : createMockBackend();

/** Tauri rejects with plain strings; normalise anything thrown into a message. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}

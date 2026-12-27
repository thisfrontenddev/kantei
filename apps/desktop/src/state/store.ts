import { create } from "zustand";
import { backend, errorMessage } from "../lib/backend";
import type {
  AppInfo,
  PacketDetail,
  PacketSummary,
  PollResult,
  PullReport,
  SessionRow,
  Stats,
  Status,
} from "../lib/types";

const POLL_INTERVAL_MS = 200;
const POLL_RETRY_MS = 1_000;
const POLL_BATCH = 2_000;
/** Most packet rows the UI keeps; older rows are dropped first. */
const MAX_ROWS = 100_000;
/** How often the stored pull history is read again while its page is open. */
const PULLS_REFRESH_MS = 2_000;

/** The pull report on screen, as text: a refresh that changes nothing redraws nothing. */
let pullsShown = "";

export type View = "live" | "pulls" | "sessions" | "settings";

/** Polling eases off while the window is hidden in the notification area. */
const POLL_HIDDEN_MS = 2_000;

interface Store {
  view: View;
  /** Pull history shown on the Pulls page; null before the first load. */
  pulls: PullReport | null;
  /** The capture picked on the Pulls page; null = the history stored across captures. */
  pullsSession: number | null;
  pullsLoading: boolean;
  info: AppInfo | null;
  /** Epoch of the packets currently held; -1 before the first poll. */
  epoch: number;
  status: Status | null;
  stats: Stats | null;
  packets: PacketSummary[];
  selectedId: number | null;
  /** `undefined` while loading, `null` when the packet is no longer in memory. */
  detail: PacketDetail | null | undefined;
  sessions: SessionRow[];
  busy: boolean;
  error: string | null;

  setView(view: View): void;
  dismissError(): void;
  refreshInfo(): Promise<void>;
  setAutoCapture(enabled: boolean): Promise<void>;
  setAutostart(enabled: boolean): Promise<void>;
  setRecordFights(enabled: boolean): Promise<void>;
  refreshSessions(): Promise<void>;
  /** Read pull history: the stored one (null) or one capture's pages. */
  loadPulls(session: number | null): Promise<void>;
  /** Read the same history again without showing it as loading. */
  refreshPulls(): Promise<void>;
  startCapture(captureAll: boolean): Promise<void>;
  stopCapture(): Promise<void>;
  loadSample(): Promise<void>;
  openCaptureFile(): Promise<void>;
  openSession(id: number): Promise<void>;
  select(id: number | null): Promise<void>;
  setOverlay(visible: boolean, clickThrough: boolean): Promise<void>;
  relaunchElevated(): Promise<void>;
  applyPoll(result: PollResult, requestedAfter: number | null): void;
}

export const useStore = create<Store>()((set, get) => {
  /** Run a user action: one at a time, with failures surfaced in the error bar. */
  const run = async (action: () => Promise<void>) => {
    if (get().busy) return;
    set({ busy: true, error: null });
    try {
      await action();
    } catch (error) {
      set({ error: errorMessage(error) });
    } finally {
      set({ busy: false });
    }
  };

  return {
    view: "live",
    pulls: null,
    pullsSession: null,
    pullsLoading: false,
    info: null,
    epoch: -1,
    status: null,
    stats: null,
    packets: [],
    selectedId: null,
    detail: undefined,
    sessions: [],
    busy: false,
    error: null,

    setView: (view) => {
      set({ view });
      if (view === "sessions") void get().refreshSessions();
      if (view === "settings") void get().refreshInfo();
      if (view === "pulls") {
        // The capture picker lists sessions; a new capture may hold newer pulls.
        void get().refreshSessions();
        void get().loadPulls(get().pullsSession);
      }
    },
    dismissError: () => set({ error: null }),

    refreshInfo: async () => {
      try {
        set({ info: await backend.appInfo() });
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },
    setAutoCapture: (enabled) =>
      run(async () => {
        set({ info: await backend.setAutoCapture(enabled) });
      }),
    setAutostart: (enabled) =>
      run(async () => {
        set({ info: await backend.setAutostart(enabled) });
      }),
    setRecordFights: (enabled) =>
      run(async () => {
        set({ info: await backend.setRecordFights(enabled) });
      }),
    refreshSessions: async () => {
      try {
        set({ sessions: await backend.sessions() });
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },

    loadPulls: async (session) => {
      set({ pullsSession: session, pullsLoading: true });
      try {
        const report = await backend.pullReport(session);
        // A later pick may have overtaken this one.
        if (get().pullsSession === session) {
          pullsShown = JSON.stringify(report);
          set({ pulls: report });
        }
      } catch (error) {
        if (get().pullsSession === session) set({ error: errorMessage(error) });
      } finally {
        if (get().pullsSession === session) set({ pullsLoading: false });
      }
    },
    refreshPulls: async () => {
      const session = get().pullsSession;
      if (get().pullsLoading) return;
      try {
        const report = await backend.pullReport(session);
        if (get().pullsSession !== session || get().pullsLoading) return;
        const text = JSON.stringify(report);
        if (text === pullsShown) return;
        pullsShown = text;
        set({ pulls: report });
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },

    startCapture: (captureAll) =>
      run(async () => {
        set({ status: await backend.startCapture(captureAll), view: "live" });
      }),
    stopCapture: () =>
      run(async () => {
        set({ status: await backend.stopCapture() });
        await get().refreshSessions();
      }),
    loadSample: () =>
      run(async () => {
        set({ status: await backend.loadSample(), view: "live" });
      }),
    openCaptureFile: () =>
      run(async () => {
        const status = await backend.openCaptureFile();
        if (status) set({ status, view: "live" });
      }),
    openSession: (id) =>
      run(async () => {
        set({ status: await backend.openSession(id), view: "live" });
      }),

    select: async (id) => {
      set({ selectedId: id, detail: undefined });
      if (id === null) return;
      try {
        const detail = await backend.packet(id);
        if (get().selectedId === id) set({ detail });
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },

    setOverlay: async (visible, clickThrough) => {
      try {
        set({ info: await backend.setOverlay(visible, clickThrough) });
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },
    relaunchElevated: () => run(() => backend.relaunchElevated()),

    applyPoll: (result, requestedAfter) =>
      set((state) => {
        const shared = { status: result.status, stats: result.stats };
        if (result.epoch !== state.epoch) {
          // The engine replaced its packets. A reply to a "from the start"
          // request is already the new data; anything else is stale.
          return {
            ...shared,
            epoch: result.epoch,
            packets: requestedAfter === null ? result.packets : [],
            selectedId: null,
            detail: undefined,
          };
        }
        if (result.packets.length === 0) return shared;
        const packets = state.packets.concat(result.packets);
        return {
          ...shared,
          packets: packets.length > MAX_ROWS ? packets.slice(packets.length - MAX_ROWS) : packets,
        };
      }),
  };
});

/**
 * Keep the store in step with the engine. Polling (rather than pushed events)
 * means a busy UI simply reads less often and never backs up the capture thread.
 * Returns a function that stops the loop.
 */
export function startPolling(): () => void {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const tick = async () => {
    let delay = POLL_INTERVAL_MS;
    try {
      const before = useStore.getState();
      const after = before.packets.at(-1)?.id ?? null;
      const result = await backend.poll(after, POLL_BATCH);
      if (stopped) return;
      before.applyPoll(result, after);
      const replaced = result.epoch !== before.epoch && after !== null;
      if (result.hasMore || replaced) delay = 0;
      else if (document.hidden) delay = POLL_HIDDEN_MS;
    } catch (error) {
      useStore.setState({ error: errorMessage(error) });
      delay = POLL_RETRY_MS;
    }
    if (!stopped) timer = setTimeout(tick, delay);
  };

  // The stored pull history grows while a capture runs, here or in the
  // elevated command-line tool, so it is read again while it is on screen.
  let pullsTimer: ReturnType<typeof setTimeout> | undefined;
  const pullsTick = async () => {
    const state = useStore.getState();
    if (state.view === "pulls" && state.pullsSession === null && !document.hidden) {
      await state.refreshPulls();
    }
    if (!stopped) pullsTimer = setTimeout(pullsTick, PULLS_REFRESH_MS);
  };

  void tick();
  pullsTimer = setTimeout(pullsTick, PULLS_REFRESH_MS);
  return () => {
    stopped = true;
    clearTimeout(timer);
    clearTimeout(pullsTimer);
  };
}

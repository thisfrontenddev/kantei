import { create } from "zustand";
import { backend, errorMessage } from "../lib/backend";
import { type FightQuery, NO_QUERY } from "../lib/fightSearch";
import type {
  AppInfo,
  FightDetail,
  FightList,
  PacketDetail,
  PacketSummary,
  PollResult,
  PullReport,
  RereadReport,
  SessionRow,
  ShownVideo,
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

/** How often the list of stored fights is asked for while its page is open. */
const FIGHTS_REFRESH_MS = 2_000;
/** Every stored fight is loaded (without its timeline), so that a search misses none. */
const ALL_FIGHTS = 1_000_000;

/** The pull report on screen, as text: a refresh that changes nothing redraws nothing. */
let pullsShown = "";

export type View = "live" | "fights" | "pulls" | "sessions" | "settings";

/** Polling eases off while the window is hidden in the notification area. */
const POLL_HIDDEN_MS = 2_000;

interface Store {
  view: View;
  /** The stored fights, newest first; null before the first load. */
  fights: FightList | null;
  /**
   * Captures started by hand keep every program's traffic, not only the
   * game's. Never saved: it is off again when the app starts.
   */
  captureAll: boolean;
  /** Which of them the Fights page lists. */
  fightQuery: FightQuery;
  /** The fight picked from the list; null before there is one. */
  fightId: number | null;
  /** That fight with its timeline; null while loading. */
  fight: FightDetail | null;
  /** Why the picked fight cannot be shown; null while nothing is wrong. */
  fightProblem: string | null;
  rereading: boolean;
  /** What the latest reading again came to, and of which fight (null = all). */
  reread: { id: number | null; report: RereadReport } | null;
  /** The fight whose video is being made ready to show in Explorer. */
  showing: number | null;
  /** What the last "Show in Explorer" did. */
  shown: { id: number; video: ShownVideo } | null;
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
  setVideoKeepDays(days: number | null): Promise<void>;
  refreshSessions(): Promise<void>;
  /** Read the list of fights, and the picked one again when the list changed. */
  refreshFights(): Promise<void>;
  /** What the Fights page looks for. */
  searchFights(query: FightQuery): void;
  pickFight(id: number): Promise<void>;
  /** Read one fight's hits again from its capture, or every fight's (null). */
  rereadFights(id: number | null): Promise<void>;
  openFightVideo(id: number): Promise<void>;
  showFightVideo(id: number): Promise<void>;
  /** Lock a fight, so its video is kept, or unlock it. */
  setFightLocked(id: number, locked: boolean): Promise<void>;
  /** Read pull history: the stored one (null) or one capture's pages. */
  loadPulls(session: number | null): Promise<void>;
  /** Read the same history again without showing it as loading. */
  refreshPulls(): Promise<void>;
  startCapture(): Promise<void>;
  setCaptureAll(on: boolean): void;
  stopCapture(): Promise<void>;
  loadSample(): Promise<void>;
  openCaptureFile(): Promise<void>;
  openSession(id: number): Promise<void>;
  select(id: number | null): Promise<void>;
  setOverlay(visible: boolean): Promise<void>;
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
    fights: null,
    captureAll: false,
    fightQuery: NO_QUERY,
    fightId: null,
    fight: null,
    fightProblem: null,
    rereading: false,
    reread: null,
    showing: null,
    shown: null,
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
      if (view === "fights") void get().refreshFights();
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
    setVideoKeepDays: (days) =>
      run(async () => {
        set({ info: await backend.setVideoKeepDays(days) });
      }),
    refreshSessions: async () => {
      try {
        set({ sessions: await backend.sessions() });
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },

    refreshFights: async () => {
      const { fights: shown } = get();
      try {
        const list = await backend.fights(ALL_FIGHTS, shown?.revision ?? null);
        if (!list) return;
        // Open on the newest fight there is something to see of, and go on to
        // a newer one when it comes, unless another fight was picked.
        const newest = (from: FightList | null) =>
          (from?.fights.find((one) => one.fight.hits > 0) ?? from?.fights[0])?.id;
        const picked = get().fightId;
        const id = picked === null || picked === newest(shown) ? newest(list) : picked;
        set({ fights: list });
        if (id !== undefined) await get().pickFight(id);
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },
    searchFights: (query) => set({ fightQuery: query }),
    pickFight: async (id) => {
      // The same fight again: keep it on screen until its new record is here.
      if (get().fightId !== id) set({ fightId: id, fight: null, fightProblem: null });
      try {
        const fight = await backend.fight(id);
        if (get().fightId === id) set({ fight, fightProblem: null });
      } catch (error) {
        if (get().fightId !== id) return;
        // Without an earlier record on screen, the page says it in its place.
        if (get().fight) set({ error: errorMessage(error) });
        else set({ fightProblem: errorMessage(error) });
      }
    },
    rereadFights: async (id) => {
      if (get().rereading) return;
      set({ rereading: true, reread: null, error: null });
      try {
        set({ reread: { id, report: await backend.rereadFights(id) } });
        await get().refreshFights();
      } catch (error) {
        set({ error: errorMessage(error) });
      } finally {
        set({ rereading: false });
      }
    },
    openFightVideo: async (id) => {
      try {
        await backend.openFightVideo(id);
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },
    setFightLocked: async (id, locked) => {
      try {
        const fight = await backend.setFightLocked(id, locked);
        if (get().fightId === id) set({ fight });
        await get().refreshFights();
      } catch (error) {
        set({ error: errorMessage(error) });
      }
    },
    showFightVideo: async (id) => {
      // One at a time: making the small copy can take a while.
      if (get().showing !== null) return;
      set({ showing: id, shown: null });
      try {
        set({ shown: { id, video: await backend.showFightVideo(id) } });
        // An older recording became an MP4 on the way.
        if (get().fightId === id) set({ fight: await backend.fight(id) });
      } catch (error) {
        set({ error: errorMessage(error) });
      } finally {
        set({ showing: null });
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

    setCaptureAll: (on) => set({ captureAll: on }),
    startCapture: () =>
      run(async () => {
        set({ status: await backend.startCapture(get().captureAll), view: "live" });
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

    setOverlay: async (visible) => {
      try {
        set({ info: await backend.setOverlay(visible) });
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

  // A fight is stored a moment after it ends.
  let fightsTimer: ReturnType<typeof setTimeout> | undefined;
  const fightsTick = async () => {
    const state = useStore.getState();
    if (state.view === "fights" && !document.hidden) await state.refreshFights();
    if (!stopped) fightsTimer = setTimeout(fightsTick, FIGHTS_REFRESH_MS);
  };

  void tick();
  fightsTimer = setTimeout(fightsTick, FIGHTS_REFRESH_MS);
  pullsTimer = setTimeout(pullsTick, PULLS_REFRESH_MS);
  return () => {
    stopped = true;
    clearTimeout(timer);
    clearTimeout(fightsTimer);
    clearTimeout(pullsTimer);
  };
}

import { type CSSProperties, type ReactNode, useEffect, useState } from "react";
import { Button } from "../components/ui";
import { useMaximized, WindowControls } from "../components/WindowControls";
import { isTauri } from "../lib/backend";
import { combatLabel } from "../lib/combat";
import { driftDetail, driftLine } from "../lib/drift";
import { hearsNothing, placeDetail, placeLabel } from "../lib/overlay";
import { startPolling, useStore, type View } from "../state/store";
import { FightsPage } from "./FightsPage";
import { LivePage } from "./LivePage";
import { PullsPage } from "./PullsPage";
import { SessionsPage } from "./SessionsPage";
import { SettingsPage } from "./SettingsPage";

const INFO_REFRESH_MS = 5_000;
/** One empty list, so that a poll without reports redraws nothing. */
const NO_DRIFT: never[] = [];

const VIEWS: { value: View; label: string }[] = [
  { value: "live", label: "Live" },
  { value: "fights", label: "Fights" },
  { value: "pulls", label: "Pulls" },
  { value: "sessions", label: "Sessions" },
  { value: "settings", label: "Settings" },
];

const PAGES: Record<View, () => ReactNode> = {
  live: LivePage,
  fights: FightsPage,
  pulls: PullsPage,
  sessions: SessionsPage,
  settings: SettingsPage,
};

function StatusPill() {
  const status = useStore((state) => state.status);
  const gameRunning = useStore((state) => (state.info?.diagnostics.gamePids.length ?? 0) > 0);
  const autoCapture = useStore((state) => state.info?.autoCapture.enabled ?? false);
  const drift = useStore((state) => state.info?.drift ?? NO_DRIFT);

  let tone = "bg-axis";
  let text = "Idle";
  if (status?.mode === "live") {
    const waiting = status.filtering && status.gamePids.length === 0;
    const silent = hearsNothing(status, Date.now() * 1000);
    tone = waiting || silent ? "bg-warning" : "bg-good";
    text = waiting
      ? "Capturing · waiting for the game"
      : silent
        ? "Capturing · nothing from the game"
        : "Capturing";
  } else if (status?.source) {
    text = status.source === "sample" ? "Viewing synthetic sample" : "Viewing a recorded capture";
  }

  // The status is polled several times a second, so the seconds keep moving.
  const combat = status?.mode === "live" ? combatLabel(status.combat, Date.now() * 1000) : null;
  // Not during a fight: a changed call is not news while the player fights.
  const changed = driftLine(drift, status?.combat.current != null);

  return (
    <div className="flex min-w-0 items-center gap-4 text-xs whitespace-nowrap text-dim">
      <span className="flex items-center gap-1.5">
        <span aria-hidden="true" className={`size-2 rounded-full ${tone}`} />
        <span className="text-ink">{text}</span>
      </span>
      {combat && (
        <span className="flex items-center gap-1.5" title={combat.detail}>
          <span
            aria-hidden="true"
            className={`size-2 rounded-full ${combat.inCombat ? "bg-critical" : "bg-axis"}`}
          />
          <span className={combat.inCombat ? "text-ink" : undefined}>{combat.text}</span>
        </span>
      )}
      {status?.mode === "live" && (
        <span className="min-w-0 truncate" title={placeDetail(status.location)}>
          {placeLabel(status.location)}
        </span>
      )}
      {status?.recording && (
        <span className="flex items-center gap-1.5" title={status.recording}>
          <span aria-hidden="true" className="size-2 rounded-full bg-critical" />
          <span className="text-ink">Recording the screen</span>
        </span>
      )}
      {/* In the smallest window the sign alone stands for it, so the place keeps its room:
          a triangle, not a dot, so the colour is not the only sign; the words stay for a
          screen reader. */}
      {changed && (
        <span className="flex shrink-0 items-center gap-1.5" title={driftDetail(drift)}>
          <span aria-hidden="true" className="text-[9px] leading-none text-warning">
            ▲
          </span>
          <span className="text-ink sr-only xl:not-sr-only">{changed}</span>
        </span>
      )}
      {/* While it captures, the game runs, and there is no room for the obvious. */}
      {status?.mode !== "live" && (
        <span>Game client: {gameRunning ? "running" : "not running"}</span>
      )}
      {status?.mode !== "live" && autoCapture && (
        <span className="min-w-0 truncate">Automatic capture: on</span>
      )}
    </div>
  );
}

function Controls({ children }: { children: ReactNode }) {
  const live = useStore((state) => state.status?.mode === "live");
  const busy = useStore((state) => state.busy);
  const elevated = useStore((state) => state.info?.diagnostics.elevated ?? false);
  const startCapture = useStore((state) => state.startCapture);
  const stopCapture = useStore((state) => state.stopCapture);
  // On until the user says otherwise.
  const overlayVisible = useStore((state) => state.info?.overlay.enabled ?? true);
  const setOverlay = useStore((state) => state.setOverlay);
  const captureAll = useStore((state) => state.captureAll);

  return (
    <div className="flex items-center gap-3">
      <Button
        aria-pressed={overlayVisible}
        onClick={() => void setOverlay(!overlayVisible)}
        title="Combat state, location, the fight log and your key presses, drawn over the game's window while it is in front (borderless or windowed mode). Hold Alt in the game to drag a widget."
      >
        {overlayVisible ? "Hide overlay" : "Show overlay"}
      </Button>
      <span className="h-5 w-px bg-line" />
      {!live && captureAll && (
        <span className="text-xs text-dim" title="Switched on in Settings, under Debugging">
          Keeps every program's traffic
        </span>
      )}
      {live ? (
        <Button variant="danger" onClick={() => void stopCapture()} disabled={busy}>
          Stop capture
        </Button>
      ) : (
        <Button
          variant="primary"
          onClick={() => void startCapture()}
          disabled={busy || !elevated}
          title={elevated ? undefined : "Needs administrator rights"}
        >
          Start capture
        </Button>
      )}
      <span className="h-5 w-px bg-line" />
      {children}
    </div>
  );
}

function Notices() {
  const info = useStore((state) => state.info);
  const error = useStore((state) => state.error);
  const lastError = useStore((state) => state.status?.lastError ?? null);
  const dismissError = useStore((state) => state.dismissError);
  const relaunchElevated = useStore((state) => state.relaunchElevated);
  const busy = useStore((state) => state.busy);

  const diagnostics = info?.diagnostics;
  return (
    <>
      {diagnostics && !diagnostics.elevated && (
        <div className="flex shrink-0 items-center justify-between gap-3 mx-gutter mb-1 rounded-xl border border-line bg-surface px-4 py-2 text-xs">
          <span>
            <span className="font-medium text-warning">Administrator rights needed.</span>{" "}
            <span className="text-dim">
              Windows only lets elevated programs observe network traffic. Recorded captures and
              sample data work without it.
            </span>
          </span>
          {isTauri && (
            <Button onClick={() => void relaunchElevated()} disabled={busy}>
              Restart as administrator
            </Button>
          )}
        </div>
      )}
      {diagnostics?.localIpError && (
        <p className="shrink-0 mx-gutter mb-1 rounded-xl border border-line bg-surface px-4 py-2 text-xs text-dim">
          <span className="font-medium text-warning">No network adapter found.</span>{" "}
          {diagnostics.localIpError}
        </p>
      )}
      {(error ?? lastError) && (
        <div
          role="alert"
          className="flex shrink-0 items-center justify-between gap-3 mx-gutter mb-1 rounded-xl border border-line bg-surface px-4 py-2 text-xs"
        >
          <span>
            <span className="font-medium text-critical">Problem:</span> {error ?? lastError}
          </span>
          {error && <Button onClick={dismissError}>Dismiss</Button>}
        </div>
      )}
    </>
  );
}

/** The background's lanes, from the top, enough for a 4K window; the one at this place is pink. */
const PINK_LANE = 1;
const LANES = Array.from({ length: 15 }, (_, index) => ({
  top: 107 + index * 220,
  // As in the game: the pink lane and the one under it are fast, the others slow.
  seconds: index === PINK_LANE ? 15 : index === PINK_LANE + 1 ? 13 : 33,
}));
/** Enough pieces to cross a 4K window with one to spare. */
const PIECES = [0, 1, 2, 3, 4, 5, 6, 7];

function Bands() {
  const [focused, setFocused] = useState(() => document.hasFocus());
  useEffect(() => {
    const update = () => setFocused(document.hasFocus());
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
    };
  }, []);
  return (
    <div aria-hidden="true" className={`bands -z-10 ${focused ? "" : "bands-still"}`}>
      {LANES.map(({ top, seconds }, index) => (
        <div
          key={top}
          className={`${index === PINK_LANE ? "band-pink" : ""} ${index % 2 === 0 ? "band-left" : ""}`}
          style={{ top, "--seconds": `${seconds}s` } as CSSProperties}
        >
          <div className="band-track">
            {PIECES.map((piece) => (
              <div key={piece} className="band-piece">
                <span>KANTEI 鑑定 {"///"}</span>
                {index === PINK_LANE && <span>鑑</span>}
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

export function App() {
  const view = useStore((state) => state.view);
  const setView = useStore((state) => state.setView);
  const refreshInfo = useStore((state) => state.refreshInfo);
  const version = useStore((state) => state.info?.version);
  const Page = PAGES[view];
  const maximized = useMaximized();

  useEffect(() => startPolling(), []);
  useEffect(() => {
    void refreshInfo();
    const timer = setInterval(() => void refreshInfo(), INFO_REFRESH_MS);
    return () => clearInterval(timer);
  }, [refreshInfo]);

  return (
    <div
      className={`window relative isolate flex h-full flex-col ${maximized ? "" : "window-round"}`}
    >
      <Bands />
      {/* Everything in the header that is not a button moves the window. */}
      <header
        data-tauri-drag-region="deep"
        className="flex shrink-0 items-center justify-between gap-4 px-gutter pt-6 pb-2 select-none"
      >
        <div className="flex min-w-0 items-center gap-5">
          <h1 className="text-base font-bold whitespace-nowrap">
            Kantei{" "}
            {version && (
              <span className="hidden text-[11px] font-normal text-dim xl:inline">v{version}</span>
            )}
          </h1>
          <nav className="flex rounded-full bg-surface p-1" aria-label="Views">
            {VIEWS.map((entry) => (
              <button
                key={entry.value}
                type="button"
                aria-current={view === entry.value ? "page" : undefined}
                onClick={() => setView(entry.value)}
                className={`h-7 rounded-full px-3.5 text-[13px] ${
                  view === entry.value
                    ? "paper font-semibold text-print"
                    : "text-dim hover:text-ink"
                }`}
              >
                {entry.label}
              </button>
            ))}
          </nav>
          <StatusPill />
          {!isTauri && (
            <span
              title="Browser preview: the backend is simulated and every number here is made up."
              className="rounded-full border border-line bg-surface px-2.5 py-1 text-xs whitespace-nowrap text-dim"
            >
              Preview<span className="hidden xl:inline">: made-up data</span>
            </span>
          )}
        </div>
        <Controls>
          <WindowControls maximized={maximized} />
        </Controls>
      </header>
      <Notices />
      <main className="flex min-h-0 flex-1 flex-col">
        <Page />
      </main>
    </div>
  );
}

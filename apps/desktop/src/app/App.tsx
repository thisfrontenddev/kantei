import { type ReactNode, useEffect, useState } from "react";
import { Button } from "../components/ui";
import { isTauri } from "../lib/backend";
import { combatLabel } from "../lib/combat";
import { placeDetail, placeLabel } from "../lib/overlay";
import { startPolling, useStore, type View } from "../state/store";
import { LivePage } from "./LivePage";
import { PullsPage } from "./PullsPage";
import { SessionsPage } from "./SessionsPage";
import { SettingsPage } from "./SettingsPage";

const INFO_REFRESH_MS = 5_000;

const VIEWS: { value: View; label: string }[] = [
  { value: "live", label: "Live" },
  { value: "pulls", label: "Pulls" },
  { value: "sessions", label: "Sessions" },
  { value: "settings", label: "Settings" },
];

const PAGES: Record<View, () => ReactNode> = {
  live: LivePage,
  pulls: PullsPage,
  sessions: SessionsPage,
  settings: SettingsPage,
};

function StatusPill() {
  const status = useStore((state) => state.status);
  const gameRunning = useStore((state) => (state.info?.diagnostics.gamePids.length ?? 0) > 0);
  const autoCapture = useStore((state) => state.info?.autoCapture.enabled ?? false);

  let tone = "bg-axis";
  let text = "Idle";
  if (status?.mode === "live") {
    const waiting = status.filtering && status.gamePids.length === 0;
    tone = waiting ? "bg-warning" : "bg-good";
    text = waiting ? "Capturing · waiting for the game" : "Capturing";
  } else if (status?.source) {
    text = status.source === "sample" ? "Viewing synthetic sample" : "Viewing a recorded capture";
  }

  // The status is polled several times a second, so the seconds keep moving.
  const combat = status?.mode === "live" ? combatLabel(status.combat, Date.now() * 1000) : null;

  return (
    <div className="flex items-center gap-4 text-xs text-dim">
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
        <span title={placeDetail(status.location)}>{placeLabel(status.location)}</span>
      )}
      {status?.recording && (
        <span className="flex items-center gap-1.5" title={status.recording}>
          <span aria-hidden="true" className="size-2 rounded-full bg-critical" />
          <span className="text-ink">Recording the screen</span>
        </span>
      )}
      <span>Game client: {gameRunning ? "running" : "not running"}</span>
      {autoCapture && <span>Automatic capture: on</span>}
    </div>
  );
}

function Controls() {
  const live = useStore((state) => state.status?.mode === "live");
  const busy = useStore((state) => state.busy);
  const elevated = useStore((state) => state.info?.diagnostics.elevated ?? false);
  const startCapture = useStore((state) => state.startCapture);
  const stopCapture = useStore((state) => state.stopCapture);
  // On, and click-through, until the user says otherwise.
  const overlayVisible = useStore((state) => state.info?.overlay.enabled ?? true);
  const clickThrough = useStore((state) => state.info?.overlay.clickThrough ?? true);
  const setOverlay = useStore((state) => state.setOverlay);
  const [captureAll, setCaptureAll] = useState(false);

  return (
    <div className="flex items-center gap-3">
      {overlayVisible && (
        <label
          className="flex items-center gap-1.5 text-[11px] text-dim"
          title="When on, clicks pass through the overlay to the game. Turn off to drag it; it stays where you leave it."
        >
          <input
            type="checkbox"
            checked={clickThrough}
            onChange={(event) => void setOverlay(true, event.target.checked)}
          />
          Click-through
        </label>
      )}
      <Button
        aria-pressed={overlayVisible}
        onClick={() => void setOverlay(!overlayVisible, clickThrough)}
        title="A small always-on-top strip with combat state and location. It shows while the game is running (borderless or windowed mode)."
      >
        {overlayVisible ? "Hide overlay" : "Show overlay"}
      </Button>
      <span className="h-5 w-px bg-line" />
      {!live && (
        <label
          className="flex items-center gap-1.5 text-[11px] text-dim"
          title="Debugging aid: also records traffic from every other program on this network adapter"
        >
          <input
            type="checkbox"
            checked={captureAll}
            onChange={(event) => setCaptureAll(event.target.checked)}
          />
          Keep all traffic
        </label>
      )}
      {live ? (
        <Button variant="danger" onClick={() => void stopCapture()} disabled={busy}>
          Stop capture
        </Button>
      ) : (
        <Button
          variant="primary"
          onClick={() => void startCapture(captureAll)}
          disabled={busy || !elevated}
          title={elevated ? undefined : "Needs administrator rights"}
        >
          Start capture
        </Button>
      )}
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
      {!isTauri && (
        <p className="shrink-0 border-b border-line bg-raised px-4 py-1.5 text-xs text-dim">
          Browser preview: the backend is simulated and every number here is made up.
        </p>
      )}
      {diagnostics && !diagnostics.elevated && (
        <div className="flex shrink-0 items-center justify-between gap-3 border-b border-line bg-raised px-4 py-1.5 text-xs">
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
        <p className="shrink-0 border-b border-line bg-raised px-4 py-1.5 text-xs text-dim">
          <span className="font-medium text-warning">No network adapter found.</span>{" "}
          {diagnostics.localIpError}
        </p>
      )}
      {(error ?? lastError) && (
        <div
          role="alert"
          className="flex shrink-0 items-center justify-between gap-3 border-b border-line bg-raised px-4 py-1.5 text-xs"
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

export function App() {
  const view = useStore((state) => state.view);
  const setView = useStore((state) => state.setView);
  const refreshInfo = useStore((state) => state.refreshInfo);
  const version = useStore((state) => state.info?.version);
  const Page = PAGES[view];

  useEffect(() => startPolling(), []);
  useEffect(() => {
    void refreshInfo();
    const timer = setInterval(() => void refreshInfo(), INFO_REFRESH_MS);
    return () => clearInterval(timer);
  }, [refreshInfo]);

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-12 shrink-0 items-center justify-between gap-4 border-b border-line bg-surface px-4">
        <div className="flex items-center gap-5">
          <h1 className="text-sm font-semibold">
            NTE Companion{" "}
            {version && <span className="text-[11px] font-normal text-dim">v{version}</span>}
          </h1>
          <nav className="flex gap-1" aria-label="Views">
            {VIEWS.map((entry) => (
              <button
                key={entry.value}
                type="button"
                aria-current={view === entry.value ? "page" : undefined}
                onClick={() => setView(entry.value)}
                className={`h-7 rounded px-3 text-xs ${
                  view === entry.value ? "bg-raised text-ink" : "text-dim hover:text-ink"
                }`}
              >
                {entry.label}
              </button>
            ))}
          </nav>
          <StatusPill />
        </div>
        <Controls />
      </header>
      <Notices />
      <main className="flex min-h-0 flex-1 flex-col">
        <Page />
      </main>
    </div>
  );
}

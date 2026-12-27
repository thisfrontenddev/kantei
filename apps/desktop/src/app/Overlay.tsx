import { useEffect, useState } from "react";
import { backend } from "../lib/backend";
import { type OverlayTone, overlayView, placeDetail } from "../lib/overlay";
import type { Status } from "../lib/types";

const REFRESH_MS = 500;

const DOT: Record<OverlayTone, string> = {
  combat: "bg-critical",
  calm: "bg-good",
  waiting: "bg-warning",
  off: "bg-axis",
};

/**
 * Contents of the always-on-top overlay window: whether a fight is on, and
 * where the player is. The app shows the window while the game runs.
 *
 * Both lines come from the engine's status, the same one the main window
 * polls. Rotation hints and damage read-outs will be drawn here once the
 * hit messages are decoded.
 */
export function Overlay() {
  const [status, setStatus] = useState<Status | null>(null);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        // No packets: the status is all the overlay shows.
        const result = await backend.poll(null, 0);
        if (active) setStatus(result.status);
      } catch {
        // The main window reports backend errors; the overlay just keeps trying.
      }
    };
    void refresh();
    const timer = setInterval(() => void refresh(), REFRESH_MS);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, []);

  // Polled twice a second, so the seconds of a fight keep moving.
  const view = overlayView(status, Date.now() * 1000);

  return (
    <div
      data-tauri-drag-region
      className="m-1 rounded-lg border border-white/10 bg-black/70 px-3 py-1.5 text-ink"
    >
      <p
        data-tauri-drag-region
        className="flex items-center gap-2 text-sm font-semibold tabular-nums"
      >
        <span aria-hidden="true" className={`size-2.5 shrink-0 rounded-full ${DOT[view.tone]}`} />
        <span data-tauri-drag-region className="truncate">
          {view.headline}
        </span>
        {view.recording && (
          <span
            data-tauri-drag-region
            className="ml-auto shrink-0 text-[10px] font-semibold tracking-wide text-dim"
          >
            REC
          </span>
        )}
      </p>
      <p
        data-tauri-drag-region
        className="mt-0.5 truncate text-xs text-dim"
        title={placeDetail(status?.location ?? null)}
      >
        {view.place}
      </p>
    </div>
  );
}

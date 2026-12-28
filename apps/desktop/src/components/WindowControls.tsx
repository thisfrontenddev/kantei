// The window has no Windows frame (src-tauri/tauri.conf.json): the page draws
// its rounded edge, and these are its buttons. The header moves it
// (`data-tauri-drag-region` in App.tsx) and Tauri keeps its edges resizable.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { type ReactNode, useEffect, useState } from "react";
import { errorMessage, isTauri } from "../lib/backend";

/** Whether the window fills the screen: it has no round corners then. */
export function useMaximized(): boolean {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    if (!isTauri) return;
    const shell = getCurrentWindow();
    let gone = false;
    const update = () =>
      shell.isMaximized().then(
        (is) => !gone && setMaximized(is),
        () => {},
      );
    void update();
    const listening = shell.onResized(() => void update());
    return () => {
      gone = true;
      void listening.then((stop) => stop());
    };
  }, []);
  return maximized;
}

function Control({
  label,
  onClick,
  closes = false,
  children,
}: {
  label: string;
  onClick(): Promise<void>;
  closes?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      // In a browser there is no window to act on.
      onClick={() => {
        if (isTauri) onClick().catch((error) => console.error(errorMessage(error)));
      }}
      className={`flex size-7 items-center justify-center rounded-full border border-line bg-surface text-ink ${
        closes ? "hover:border-critical hover:bg-critical hover:text-white" : "hover:border-axis"
      }`}
    >
      <svg
        viewBox="0 0 12 12"
        className="size-3"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        {children}
      </svg>
    </button>
  );
}

export function WindowControls({ maximized }: { maximized: boolean }) {
  return (
    <div className="flex items-center gap-1.5">
      <Control label="Minimize" onClick={() => getCurrentWindow().minimize()}>
        <path d="M2 6h8" />
      </Control>
      <Control
        label={maximized ? "Restore" : "Maximize"}
        onClick={() => getCurrentWindow().toggleMaximize()}
      >
        {maximized ? (
          <>
            <rect x="1.500" y="4" width="6.500" height="6.500" rx="1.500" />
            <path d="M4.500 1.500H9A1.500 1.500 0 0 1 10.500 3v4.500" />
          </>
        ) : (
          <rect x="2" y="2" width="8" height="8" rx="2" />
        )}
      </Control>
      <Control label="Close" closes onClick={() => getCurrentWindow().close()}>
        <path d="m2.500 2.500 7 7M9.500 2.500l-7 7" />
      </Control>
    </div>
  );
}

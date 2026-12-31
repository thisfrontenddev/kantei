import { type ReactNode, useState } from "react";
import { Button, Panel, Switch } from "../components/ui";
import { autoCaptureLine, automationGap, autostartLine, recorderLine } from "../lib/automation";
import { backend, isTauri } from "../lib/backend";
import { driftSeenLine, driftState } from "../lib/drift";
import { KEEP_DAYS, keepDaysName } from "../lib/fights";
import { formatBytes, formatCount, formatDateTime } from "../lib/format";
import { HUD_STYLE_NAMES, HUD_STYLES, type HudStyle, loadStyle, saveStyle } from "../lib/hudStyle";
import {
  KEY_LAYOUT_NAMES,
  KEY_LAYOUTS,
  type KeyLayout,
  loadKeyLayout,
  saveKeyLayout,
} from "../lib/keyLayout";
import { loadLayout, movedCount, resetLayout } from "../lib/widgets";
import { useStore } from "../state/store";

/** Most drift reports the page lists; `nte drift` prints them all. */
const SHOWN_REPORTS = 20;

function Setting({
  title,
  about,
  status,
  control,
}: {
  title: string;
  about: ReactNode;
  status: string;
  control: ReactNode;
}) {
  return (
    <div className="flex items-start justify-between gap-6 border-t border-line px-3 py-3 first:border-t-0">
      <div className="min-w-0">
        <p className="text-xs font-medium text-ink">{title}</p>
        <p className="mt-1 max-w-2xl text-xs text-dim">{about}</p>
        <p className="mt-1.5 max-w-2xl text-xs text-ink">{status}</p>
      </div>
      <div className="shrink-0 pt-0.5">{control}</div>
    </div>
  );
}

/** One choice out of a few, as a dropdown. The label is read out; the caller shows it as text. */
function Choice<T extends string>({
  label,
  value,
  options,
  names,
  onChange,
}: {
  label: string;
  value: T;
  options: readonly T[];
  names: Record<T, string>;
  onChange(value: T): void;
}) {
  return (
    <select
      aria-label={label}
      className="h-7 rounded-full border border-line bg-raised px-3 text-xs font-medium text-ink hover:border-axis"
      value={value}
      onChange={(event) => {
        const chosen = options.find((option) => option === event.target.value);
        if (chosen) onChange(chosen);
      }}
    >
      {options.map((option) => (
        <option key={option} value={option}>
          {names[option]}
        </option>
      ))}
    </select>
  );
}

export function SettingsPage() {
  const info = useStore((state) => state.info);
  const captureAll = useStore((state) => state.captureAll);
  const setCaptureAll = useStore((state) => state.setCaptureAll);
  const busy = useStore((state) => state.busy);
  const setAutoCapture = useStore((state) => state.setAutoCapture);
  const setAutostart = useStore((state) => state.setAutostart);
  const setRecordFights = useStore((state) => state.setRecordFights);
  const setVideoKeepDays = useStore((state) => state.setVideoKeepDays);
  const capturing = useStore((state) => state.status?.mode === "live");
  const [hudStyle, setHudStyle] = useState<HudStyle>(loadStyle);
  const chooseStyle = (style: HudStyle) => {
    saveStyle(style);
    setHudStyle(style);
  };
  const [keyLayout, setKeyLayout] = useState<KeyLayout>(loadKeyLayout);
  const chooseKeyLayout = (layout: KeyLayout) => {
    saveKeyLayout(layout);
    setKeyLayout(layout);
  };
  // Widgets are moved in the overlay, so this is read again on every draw.
  const [, redraw] = useState(0);
  const moved = movedCount(loadLayout());
  const resetPlaces = () => {
    resetLayout();
    redraw((count) => count + 1);
  };

  if (!info) return null;
  const { autoCapture, autostart, recorder, drift } = info;
  const elevated = info.diagnostics.elevated;
  const gap = automationGap(autoCapture, autostart);

  return (
    <div className="flex min-h-0 page-scroll flex-1 flex-col gap-3">
      <Panel
        title="Automatic capture"
        className="shrink-0"
        actions={
          isTauri && (
            <Button
              onClick={() => void backend.quit()}
              className="h-6"
              title="Stops any running capture and leaves the app, instead of hiding it in the notification area"
            >
              Quit Kantei
            </Button>
          )
        }
      >
        <Setting
          title="Capture while the game runs"
          about={
            <>
              A capture starts when the game starts and ends when it exits, one recording per run.
              Only the game's traffic is kept. While this is on, closing the window keeps the app
              running in the notification area, next to the clock; quit from its icon there or with
              the button above.
            </>
          }
          status={autoCaptureLine(autoCapture)}
          control={
            <Switch
              label="Capture while the game runs"
              checked={autoCapture.enabled}
              disabled={busy}
              onChange={(enabled) => void setAutoCapture(enabled)}
            />
          }
        />
        <Setting
          title="Start with Windows"
          about={
            <>
              Adds a task named “Kantei” to Windows' Task Scheduler that starts this app when you
              sign in, already with administrator rights. Switching it off removes the task.
              {!elevated && autostart.supported && " Changing this needs administrator rights."}
            </>
          }
          status={autostartLine(autostart)}
          control={
            <Switch
              label="Start with Windows"
              checked={autostart.enabled}
              disabled={busy || !elevated || !autostart.supported}
              onChange={(enabled) => void setAutostart(enabled)}
            />
          }
        />
        {gap && (
          <p className="border-t border-line px-3 py-2 text-xs text-dim">
            <span className="font-medium text-warning">Not fully automatic yet.</span> {gap}
          </p>
        )}
      </Panel>
      <Panel title="Overlay" className="shrink-0">
        <Setting
          title="Look"
          about={
            <>
              How the widgets over the game are drawn. The overlay changes within a second, so the
              looks can be compared on the game itself. Hold Alt over the game and drag a widget to
              move it.
            </>
          }
          status={`${HUD_STYLE_NAMES[hudStyle]} is in use.`}
          control={
            <Choice
              label="Look"
              value={hudStyle}
              options={HUD_STYLES}
              names={HUD_STYLE_NAMES}
              onChange={chooseStyle}
            />
          }
        />
        <Setting
          title="Keys"
          about={
            <>
              How the keys you press are drawn: the ones with an action in a row, or where they sit
              on a keyboard with the mouse beside it. “Left hand” also shows the movement keys.
            </>
          }
          status={`${KEY_LAYOUT_NAMES[keyLayout]} is in use.`}
          control={
            <Choice
              label="Keys"
              value={keyLayout}
              options={KEY_LAYOUTS}
              names={KEY_LAYOUT_NAMES}
              onChange={chooseKeyLayout}
            />
          }
        />
        <Setting
          title="Places"
          about={
            <>
              Where the widgets sit over the game. Hold Alt over the game and drag one to move it; a
              moved widget stays where you left it, also when the keys' layout changes. Resetting
              puts all three back in one column in the bottom-left corner: the meter on the keys,
              the status line below them.
            </>
          }
          status={
            moved === 0
              ? "All widgets are in their default places."
              : `${moved} of 3 widgets ${moved === 1 ? "was" : "were"} moved.`
          }
          control={
            <Button onClick={resetPlaces} className="h-6" disabled={moved === 0}>
              Reset places
            </Button>
          }
        />
      </Panel>
      <Panel title="Debugging" className="shrink-0">
        <Setting
          title="Record fights"
          about={
            <>
              Records the monitor the game is on from the moment a fight starts until 3 seconds
              after it ends, to compare what the game showed with what was decoded. Everything on
              that monitor is recorded, without sound. Videos go to{" "}
              <span className="font-mono">{recorder.directory}</span>, and a minute takes roughly 80
              MB.
            </>
          }
          status={recorderLine(recorder, capturing)}
          control={
            <Switch
              label="Record fights"
              checked={recorder.enabled}
              disabled={busy}
              onChange={(enabled) => void setRecordFights(enabled)}
            />
          }
        />
        <Setting
          title="Keep all traffic"
          about={
            <>
              A capture you start yourself also keeps the traffic of every other program on this
              network adapter. It is only for looking into problems. Do not share such a capture. It
              is off again the next time the app starts.
            </>
          }
          status={
            captureAll
              ? "On from the next capture you start."
              : "Off. Only the game's traffic is kept."
          }
          control={
            <Switch label="Keep all traffic" checked={captureAll} onChange={setCaptureAll} />
          }
        />
        <Setting
          title="Delete old videos"
          about={
            <>
              Fight videos older than this are deleted for good, when the app starts and then once
              an hour. A fight you lock on the Fights page keeps its video. Only the video files go:
              the fights stay on the Fights page with their numbers and timelines.
            </>
          }
          status={
            recorder.videos === 0
              ? "No videos in the folder."
              : `${formatCount(recorder.videos)} ${recorder.videos === 1 ? "video" : "videos"} in the folder, ${formatBytes(recorder.videoBytes)}.`
          }
          control={
            <select
              aria-label="Delete old videos"
              className="h-7 rounded-full border border-line bg-raised px-3 text-xs font-medium text-ink hover:border-axis"
              disabled={busy}
              value={String(recorder.keepDays)}
              onChange={(event) => {
                const days = event.target.value === "null" ? null : Number(event.target.value);
                void setVideoKeepDays(days);
              }}
            >
              {(KEEP_DAYS.includes(recorder.keepDays)
                ? KEEP_DAYS
                : [recorder.keepDays, ...KEEP_DAYS]
              ).map((days) => (
                <option key={String(days)} value={String(days)}>
                  {keepDaysName(days)}
                </option>
              ))}
            </select>
          }
        />
      </Panel>
      <Panel
        title="Game traffic"
        className="shrink-0"
        actions={<span className="text-xs text-dim">{driftState(drift)}</span>}
      >
        <p className="px-3 py-3 text-xs text-dim">
          The app checks the shape of most of what it reads from the game. When the traffic does not
          match, the app still reads what it can and keeps a report here, so that a change is not
          missed. Reports stay on this machine; a sample holds the numbers and sizes of calls, or up
          to 48 bytes of one message from its known part on.
        </p>
        {drift === null ? (
          <p className="border-t border-line px-3 py-3 text-xs text-ink">
            Could not read the reports. The log says why.
          </p>
        ) : drift.length === 0 ? (
          <p className="border-t border-line px-3 py-3 text-xs text-ink">
            The traffic matched what this build reads.
          </p>
        ) : (
          drift.slice(0, SHOWN_REPORTS).map((report) => (
            <div key={report.id} className="border-t border-line px-3 py-3">
              <p className="text-xs font-medium text-ink">
                {report.title}{" "}
                <span className="font-normal text-dim">
                  {report.key} · last {formatDateTime(report.lastSeenUs)}
                  {report.current ? "" : " · from an earlier build"}
                </span>
              </p>
              <p className="mt-1 max-w-2xl text-xs text-dim">
                <span className="text-ink">Expected:</span> {report.expected}
              </p>
              <p className="mt-1 max-w-2xl text-xs text-dim">
                <span className="text-ink">Came:</span> {report.came}
              </p>
              <p className="mt-1.5 max-w-2xl text-xs text-ink">{driftSeenLine(report)}</p>
              <pre className="mt-1.5 max-w-2xl overflow-x-auto rounded-lg bg-raised px-2 py-1.5 font-mono text-[11px] leading-snug text-dim">
                {report.sample}
              </pre>
            </div>
          ))
        )}
        {drift !== null && drift.length > SHOWN_REPORTS && (
          <p className="border-t border-line px-3 py-2 text-xs text-dim">
            {drift.length - SHOWN_REPORTS} older reports are not shown.
          </p>
        )}
      </Panel>
      <p className="shrink-0 px-1 text-[11px] text-dim">
        The app only listens: it never sends anything to the game or its servers. Captures and the
        database are stored in <span className="font-mono">{info.dataDir}</span>.
      </p>
    </div>
  );
}

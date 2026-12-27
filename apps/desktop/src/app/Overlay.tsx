import {
  type ReactNode,
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { backend } from "../lib/backend";
import {
  fightHeading,
  HOLD_US,
  heldFor,
  type LogLine,
  logLine,
  seconds,
  shares,
} from "../lib/combatLog";
import { type OverlayTone, overlayView, placeLabel } from "../lib/overlay";
import type { FightLog, InputEntry, KeyView, OverlayState } from "../lib/types";
import {
  anchorAt,
  clampToWindow,
  type Layout,
  loadLayout,
  type Point,
  place,
  type Size,
  saveLayout,
  WIDGETS,
  type WidgetId,
} from "../lib/widgets";

/** How often the page asks for its state while it is over the game. */
const REFRESH_MS = 50;
/** The same while it is hidden: only to notice it is shown again. */
const HIDDEN_REFRESH_MS = 500;

const DOT: Record<OverlayTone, string> = {
  combat: "bg-critical",
  calm: "bg-good",
  waiting: "bg-warning",
  off: "bg-axis",
};

/** The colour bar of a log line: by where the line comes from. */
const SOURCE: Record<LogLine["kind"], string> = {
  // Read from the keyboard and mouse.
  input: "bg-dim",
  // Sent by the game client, like every outbound packet in the app.
  skill: "bg-outbound",
  // Confirmed by the server, like every inbound packet.
  hit: "bg-inbound",
};

const PANEL = "rounded-lg border border-white/10 bg-black/70 text-ink";

interface Drag {
  id: WidgetId;
  /** From the widget's corner to the pointer. */
  grip: Point;
  at: Point;
}

/**
 * Contents of the overlay window, which the app lays exactly over the game's
 * window: a status strip, the log of each fight, and the keys being pressed.
 *
 * The page is see-through and the mouse passes through it. While Alt is held
 * in the game the app lets the widgets take the mouse, and they can be
 * dragged. A widget stays whole inside the game's window, a safe area away
 * from its edges, and where it is left is remembered.
 */
export function Overlay() {
  const [state, setState] = useState<OverlayState | null>(null);
  const [layout, setLayout] = useState<Layout>(loadLayout);
  const [viewport, setViewport] = useState<Size>(() => ({
    width: window.innerWidth,
    height: window.innerHeight,
  }));
  const [sizes, setSizes] = useState<Partial<Record<WidgetId, Size>>>({});
  const [drag, setDrag] = useState<Drag | null>(null);

  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = async () => {
      let shown = false;
      try {
        const next = await backend.overlayState();
        shown = next.shown;
        if (active) setState(next);
      } catch {
        // The main window reports backend errors; the overlay keeps trying.
      }
      if (active) timer = setTimeout(() => void refresh(), shown ? REFRESH_MS : HIDDEN_REFRESH_MS);
    };
    void refresh();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, []);

  useEffect(() => {
    const resized = () => setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", resized);
    return () => window.removeEventListener("resize", resized);
  }, []);

  const movable = state?.movable ?? false;

  const positions: Partial<Record<WidgetId, Point>> = {};
  for (const id of WIDGETS) {
    const size = sizes[id];
    if (!size) continue;
    positions[id] =
      drag?.id === id ? clampToWindow(drag.at, size, viewport) : place(layout[id], size, viewport);
  }

  // Tell the app where the widgets are: it takes the mouse only on them.
  const regions = WIDGETS.flatMap((id) => {
    const at = positions[id];
    const size = sizes[id];
    return at && size ? [[at.x, at.y, size.width, size.height]] : [];
  });
  const regionsKey = JSON.stringify(regions);
  useEffect(() => {
    const rects = JSON.parse(regionsKey) as [number, number, number, number][];
    void backend.setOverlayRegions(rects, window.devicePixelRatio || 1).catch(() => {});
  }, [regionsKey]);

  const drop = (held: Drag) => {
    const size = sizes[held.id];
    if (size) {
      const next = { ...layout, [held.id]: anchorAt(held.at, size, viewport) };
      setLayout(next);
      saveLayout(next);
    }
    setDrag(null);
  };

  // Letting go of Alt ends a drag where the widget is: the mouse goes back
  // to the game, so the button's release may never reach this page.
  useEffect(() => {
    if (drag && !movable) drop(drag);
  });

  const measured = (id: WidgetId, size: Size) =>
    setSizes((known) => {
      const old = known[id];
      if (old && old.width === size.width && old.height === size.height) return known;
      return { ...known, [id]: size };
    });

  const grab = (id: WidgetId, event: ReactPointerEvent<HTMLDivElement>) => {
    const at = positions[id];
    if (!movable || event.button !== 0 || !at) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    setDrag({ id, grip: { x: event.clientX - at.x, y: event.clientY - at.y }, at });
  };
  const move = (id: WidgetId, event: ReactPointerEvent<HTMLDivElement>) => {
    if (drag?.id !== id) return;
    setDrag({ ...drag, at: { x: event.clientX - drag.grip.x, y: event.clientY - drag.grip.y } });
  };
  const release = (id: WidgetId) => {
    if (drag?.id === id) drop(drag);
  };

  const frame = (id: WidgetId, content: ReactNode) => (
    <Widget
      key={id}
      at={positions[id] ?? null}
      movable={movable}
      dragging={drag?.id === id}
      onSize={(size) => measured(id, size)}
      onPointerDown={(event) => grab(id, event)}
      onPointerMove={(event) => move(id, event)}
      onPointerUp={() => release(id)}
    >
      {content}
    </Widget>
  );

  return (
    <div className="relative size-full overflow-hidden select-none">
      {frame("status", <StatusWidget state={state} />)}
      {frame("combat", <CombatWidget state={state} />)}
      {frame("input", <InputWidget state={state} />)}
    </div>
  );
}

interface WidgetProps {
  /** Null until the widget has been measured. */
  at: Point | null;
  movable: boolean;
  dragging: boolean;
  onSize(size: Size): void;
  onPointerDown(event: ReactPointerEvent<HTMLDivElement>): void;
  onPointerMove(event: ReactPointerEvent<HTMLDivElement>): void;
  onPointerUp(): void;
  children: ReactNode;
}

function Widget({ at, movable, dragging, onSize, children, ...pointer }: WidgetProps) {
  const element = useRef<HTMLDivElement>(null);
  const report = useRef(onSize);
  report.current = onSize;

  useLayoutEffect(() => {
    const node = element.current;
    if (!node) return;
    const measure = () => report.current({ width: node.offsetWidth, height: node.offsetHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  return (
    <div
      ref={element}
      className={`absolute ${PANEL} ${
        movable ? "cursor-move outline-1 outline-white/70 outline-dashed" : ""
      } ${dragging ? "bg-black/85" : ""}`}
      style={{
        left: at?.x ?? 0,
        top: at?.y ?? 0,
        visibility: at ? "visible" : "hidden",
      }}
      onPointerDown={pointer.onPointerDown}
      onPointerMove={pointer.onPointerMove}
      onPointerUp={pointer.onPointerUp}
      onPointerCancel={pointer.onPointerUp}
    >
      {children}
    </div>
  );
}

/** Whether a fight is on, and where the player is. */
function StatusWidget({ state }: { state: OverlayState | null }) {
  const view = overlayView(state?.status ?? null, state?.nowUs ?? 0);
  return (
    <div className="w-72 px-3 py-1.5">
      <p className="flex items-center gap-2 text-sm font-semibold tabular-nums">
        <span aria-hidden="true" className={`size-2.5 shrink-0 rounded-full ${DOT[view.tone]}`} />
        <span className="truncate">{view.headline}</span>
        {view.recording && (
          <span className="ml-auto shrink-0 text-[10px] font-semibold tracking-wide text-dim">
            REC
          </span>
        )}
      </p>
      <p className="mt-0.5 truncate text-xs text-dim">{view.place}</p>
    </div>
  );
}

/** One section per fight: the newest with its lines, the ones before as a heading. */
function CombatWidget({ state }: { state: OverlayState | null }) {
  const fights = state?.log.fights ?? [];
  const live = state?.status.mode === "live";
  return (
    <div className="w-[23rem] px-3 py-2 text-xs">
      <p className="flex items-baseline justify-between">
        <span className="text-[10px] font-semibold tracking-wide text-dim uppercase">Combat</span>
        <span className="flex items-center gap-2 text-[10px] text-dim">
          <Legend tone={SOURCE.input} label="key" />
          <Legend tone={SOURCE.skill} label="client" />
          <Legend tone={SOURCE.hit} label="server" />
        </span>
      </p>
      {fights.length === 0 ? (
        <p className="mt-1 text-dim">
          {live ? "No fight yet in this capture" : "Fights need a running capture"}
        </p>
      ) : (
        fights.map((fight, index) => (
          <FightSection
            key={`${fight.index}-${fight.startedAtUs}`}
            fight={fight}
            nowUs={state?.nowUs ?? 0}
            newest={index === fights.length - 1}
          />
        ))
      )}
    </div>
  );
}

function Legend({ tone, label }: { tone: string; label: string }) {
  return (
    <span className="flex items-center gap-1">
      <span aria-hidden="true" className={`h-2 w-0.5 rounded-full ${tone}`} />
      {label}
    </span>
  );
}

function FightSection({
  fight,
  nowUs,
  newest,
}: {
  fight: FightLog;
  nowUs: number;
  newest: boolean;
}) {
  const on = fight.endedAtUs === null;
  const dealt = shares(fight);
  return (
    <section className="mt-1.5 border-t border-white/10 pt-1.5">
      <p className="flex items-center gap-2 font-semibold tabular-nums">
        <span
          aria-hidden="true"
          className={`size-2 shrink-0 rounded-full ${on ? "bg-critical" : "bg-axis"}`}
        />
        <span className={on ? "" : "text-dim"}>{fightHeading(fight, nowUs)}</span>
      </p>
      {newest && (
        <>
          <p className="truncate pl-4 text-[11px] text-dim">
            {[fight.place ? placeLabel({ place: fight.place, sinceUs: 0 }) : null, dealt]
              .filter(Boolean)
              .join(" — ")}
          </p>
          <ol className="mt-1 space-y-px">
            {fight.entries.map((entry) => {
              const line = logLine(entry, fight.startedAtUs, nowUs);
              return <LogRow key={line.id} line={line} />;
            })}
          </ol>
        </>
      )}
    </section>
  );
}

function LogRow({ line }: { line: LogLine }) {
  return (
    <li className={`flex items-center gap-1.5 tabular-nums ${line.quiet ? "text-dim" : ""}`}>
      <span aria-hidden="true" className={`h-3 w-0.5 shrink-0 rounded-full ${SOURCE[line.kind]}`} />
      <span className="w-11 shrink-0 text-right text-[11px] text-dim">{line.time}</span>
      {line.kind === "input" ? (
        <kbd className="shrink-0 rounded border border-white/25 px-1 font-sans text-[10px] leading-4">
          {line.lead}
        </kbd>
      ) : (
        <span className="shrink-0 font-medium">{line.lead}</span>
      )}
      <span className={`min-w-0 truncate ${line.kind === "input" ? "text-dim" : ""}`}>
        {line.text}
      </span>
      {line.figure && (
        <>
          <span className="ml-auto shrink-0 font-semibold">{line.figure}</span>
          <span className="w-20 shrink-0 truncate text-[11px] text-dim">{line.note}</span>
        </>
      )}
    </li>
  );
}

/** The watched keys, lit while down, and the latest presses with their hold times. */
function InputWidget({ state }: { state: OverlayState | null }) {
  const keys = state?.log.keys ?? [];
  const presses = state?.log.presses ?? [];
  const nowUs = state?.nowUs ?? 0;
  return (
    <div className="px-2.5 py-2 text-xs">
      <div className="flex gap-1">
        {keys.map((key) => (
          <KeyCap key={key.name} view={key} nowUs={nowUs} />
        ))}
      </div>
      <ol className="mt-1.5 flex h-4 items-center gap-2 overflow-hidden text-[11px] tabular-nums">
        {presses.length === 0 ? (
          <li className="text-dim">Keys pressed in the game show here</li>
        ) : (
          presses.map((press) => (
            <Press key={`${press.atUs}${press.key}`} press={press} nowUs={nowUs} />
          ))
        )}
      </ol>
    </div>
  );
}

function KeyCap({ view, nowUs }: { view: KeyView; nowUs: number }) {
  const down = view.downSinceUs !== null;
  return (
    <div
      className={`flex h-10 min-w-12 flex-col items-center justify-center rounded border px-1.5 ${
        down ? "border-ink bg-ink text-plane" : "border-white/15 bg-white/5 text-dim"
      }`}
    >
      <span className="text-[11px] leading-4 font-semibold whitespace-nowrap">{view.name}</span>
      <span className="text-[10px] leading-3 whitespace-nowrap tabular-nums">
        {view.downSinceUs !== null
          ? seconds(Math.max(0, nowUs - view.downSinceUs))
          : (view.action ?? "\u00a0")}
      </span>
    </div>
  );
}

function Press({ press, nowUs }: { press: InputEntry; nowUs: number }) {
  const held = heldFor(press, nowUs);
  return (
    <li className={`shrink-0 ${held >= HOLD_US ? "font-semibold text-ink" : "text-dim"}`}>
      {press.key} {seconds(held)}
    </li>
  );
}

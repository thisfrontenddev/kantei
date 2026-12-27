import {
  type CSSProperties,
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { backend } from "../lib/backend";
import {
  actionLines,
  amount,
  breakLine,
  clock,
  earlierLine,
  lastedUs,
  meterRows,
  rateText,
} from "../lib/combatLog";
import { loadStyle } from "../lib/hudStyle";
import {
  BOARDS,
  type Board,
  boardColumns,
  downKeys,
  type KeyLayout,
  loadKeyLayout,
  rowKeys,
} from "../lib/keyLayout";
import { overlayView } from "../lib/overlay";
import type { FightView, KeyView, OverlayState } from "../lib/types";
import {
  anchorAt,
  dragged,
  hudScale,
  type Layout,
  loadLayout,
  type Point,
  placeWidget,
  type Size,
  type Sizes,
  sameLayout,
  saveLayout,
  WIDGETS,
  type WidgetId,
} from "../lib/widgets";

/** How often the page asks for its state while it is over the game. */
const REFRESH_MS = 50;
/** The same while it is not shown: only to notice it is shown again. */
const HIDDEN_REFRESH_MS = 150;
/** The root font size in a window as tall as the one the game's interface is drawn for. */
const ROOT_PX = 16;

function windowSize(): Size {
  return { width: window.innerWidth, height: window.innerHeight };
}

/**
 * Contents of the overlay window, which the app lays exactly over the game's
 * window: a status line, a damage meter for the fight, and the keys that are
 * down, as large as the window's height asks for. How it looks is one of
 * five styles (lib/hudStyle.ts); the markup is the same for all of them.
 *
 * The window never takes the mouse. While Alt is held over the game the app
 * itself follows the mouse and says which widget is being dragged and how
 * far; this page draws it there, whole inside the game's window and a safe
 * area away from its edges, and remembers where it was left.
 */
/** How often the overlay looks whether another look was chosen in Settings. */
const STYLE_EVERY_MS = 1000;

export function Overlay() {
  const [state, setState] = useState<OverlayState | null>(null);
  const [style, setStyle] = useState(loadStyle);
  const [keyLayout, setKeyLayout] = useState(loadKeyLayout);
  const [layout, setLayout] = useState<Layout>(loadLayout);
  // The look and the keys' layout are chosen in the main window, which
  // shares this page's storage. So is a reset of the widgets' places.
  useEffect(() => {
    const read = () => {
      setStyle(loadStyle());
      setKeyLayout(loadKeyLayout());
      const stored = loadLayout();
      setLayout((known) => (sameLayout(known, stored) ? known : stored));
    };
    window.addEventListener("storage", read);
    const timer = window.setInterval(read, STYLE_EVERY_MS);
    return () => {
      window.removeEventListener("storage", read);
      window.clearInterval(timer);
    };
  }, []);
  const [viewport, setViewport] = useState<Size>(windowSize);
  const [sizes, setSizes] = useState<Sizes>({});
  /** The widget being dragged and where it was when it was grabbed. */
  const [grab, setGrab] = useState<{ id: WidgetId; from: Point } | null>(null);
  /** Where the dragged widget was drawn last: where it is left on release. */
  const held = useRef<{ id: WidgetId; from: Point; at: Point } | null>(null);

  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let frame: number | undefined;
    const cancel = () => {
      clearTimeout(timer);
      if (frame !== undefined) cancelAnimationFrame(frame);
    };
    const refresh = async () => {
      let next: OverlayState | null = null;
      try {
        next = await backend.overlayState();
        if (active) setState(next);
      } catch {
        // The main window reports backend errors; the overlay keeps trying.
      }
      if (!active) return;
      const again = () => {
        cancel();
        void refresh();
      };
      if (next?.shown && next.movable) {
        // A drag has to follow the mouse smoothly: every frame, or at the
        // usual pace when the window is given no frames.
        frame = requestAnimationFrame(again);
        timer = setTimeout(again, REFRESH_MS);
      } else {
        timer = setTimeout(again, next?.shown ? REFRESH_MS : HIDDEN_REFRESH_MS);
      }
    };
    void refresh();
    return () => {
      active = false;
      cancel();
    };
  }, []);

  useEffect(() => {
    const resized = () => setViewport(windowSize());
    window.addEventListener("resize", resized);
    return () => window.removeEventListener("resize", resized);
  }, []);

  // Everything is sized in rem, so this scales the overlay with the game's window.
  const scale = hudScale(viewport);
  useLayoutEffect(() => {
    document.documentElement.style.fontSize = `${ROOT_PX * scale}px`;
  }, [scale]);

  const shown = state?.shown ?? false;
  const movable = shown && (state?.movable ?? false);
  const drag = movable ? (state?.drag ?? null) : null;
  const dragId = drag ? WIDGETS[drag.widget] : undefined;

  // Only what is drawn has a place, and takes room in the default column.
  const drawn: Sizes = {};
  for (const id of WIDGETS) {
    const size = sizes[id];
    if (size && size.width > 0 && size.height > 0) drawn[id] = size;
  }
  const positions: Partial<Record<WidgetId, Point>> = {};
  for (const id of WIDGETS) {
    const at = placeWidget(id, layout, drawn, viewport);
    if (at) positions[id] = at;
  }

  // A drag moves the widget from where it was when it was grabbed.
  if (dragId && grab?.id !== dragId) {
    const from = positions[dragId];
    if (from) setGrab({ id: dragId, from });
  }
  let draggedTo: Point | null = null;
  if (drag && dragId && grab?.id === dragId) {
    const size = sizes[dragId];
    if (size) {
      draggedTo = dragged(grab.from, drag, window.devicePixelRatio || 1, size, viewport);
      positions[dragId] = draggedTo;
    }
  }

  // When a drag ends, also by the mouse grabbing another widget before this
  // page heard of the release, the widget stays where it was drawn last.
  useLayoutEffect(() => {
    const last = held.current;
    if (last && last.id !== dragId) {
      held.current = null;
      const size = sizes[last.id];
      // Grabbed and let go without moving: it keeps its place as it was.
      const moved = last.at.x !== last.from.x || last.at.y !== last.from.y;
      if (size && moved) {
        const next = { ...layout, [last.id]: anchorAt(last.at, size, viewport) };
        setLayout(next);
        saveLayout(next);
      }
    }
    if (!dragId) {
      if (grab) setGrab(null);
    } else if (grab?.id === dragId && draggedTo) {
      held.current = { id: dragId, from: grab.from, at: draggedTo };
    }
  });

  // Tell the app where each widget is: it decides which one the mouse grabs.
  const regions = WIDGETS.map((id) => {
    const at = positions[id];
    const size = sizes[id];
    return at && size ? [at.x, at.y, size.width, size.height] : [0, 0, 0, 0];
  });
  const regionsKey = JSON.stringify(regions);
  useEffect(() => {
    const rects = JSON.parse(regionsKey) as [number, number, number, number][];
    void backend.setOverlayRegions(rects, window.devicePixelRatio || 1).catch(() => {});
  }, [regionsKey]);

  const measured = (id: WidgetId, size: Size) =>
    setSizes((known) => {
      const old = known[id];
      if (old && old.width === size.width && old.height === size.height) return known;
      return { ...known, [id]: size };
    });

  const frame = (id: WidgetId, content: ReactNode) => (
    <Widget
      key={id}
      at={positions[id] ?? null}
      movable={movable}
      dragging={dragId === id}
      onSize={(size) => measured(id, size)}
    >
      {content}
    </Widget>
  );

  return (
    <div className="hud" data-style={style} data-shown={shown ? "" : undefined}>
      {frame("status", <StatusLine state={state} />)}
      {frame("combat", <DamageMeter state={state} movable={movable} />)}
      {frame("keys", <Keys state={state} layout={keyLayout} />)}
    </div>
  );
}

interface WidgetProps {
  /** Null until the widget has been measured, or while it draws nothing. */
  at: Point | null;
  movable: boolean;
  dragging: boolean;
  onSize(size: Size): void;
  children: ReactNode;
}

function Widget({ at, movable, dragging, onSize, children }: WidgetProps) {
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
      className="hud-widget"
      data-movable={movable ? "" : undefined}
      data-dragging={dragging ? "" : undefined}
      style={{ left: at?.x ?? 0, top: at?.y ?? 0, visibility: at ? "visible" : "hidden" }}
    >
      {children}
    </div>
  );
}

/** One line: whether a fight is on, where the player is, and whether it is recorded. */
function StatusLine({ state }: { state: OverlayState | null }) {
  const view = overlayView(state?.status ?? null, state?.nowUs ?? 0);
  return (
    <p className="hud-status">
      <span aria-hidden="true" className="hud-dot" data-tone={view.tone} />
      <span className="hud-headline">{view.headline}</span>
      {view.place && <span className="hud-place">{view.place}</span>}
      {view.recording && <span className="hud-rec">REC</span>}
    </p>
  );
}

/**
 * The newest fight as a small damage meter, and the one before it as a
 * line. A finished fight stays until the next one starts. With no fight yet
 * there is nothing to draw, except a stand-in to grab while widgets can be
 * moved.
 */
function DamageMeter({ state, movable }: { state: OverlayState | null; movable: boolean }) {
  const fights = state?.log.fights ?? [];
  const nowUs = state?.nowUs ?? 0;
  const fight = fights.at(-1);
  if (!fight) {
    return movable ? <p className="hud-placeholder">Combat</p> : null;
  }
  const before = fights.at(-2);
  return (
    <div className="hud-meter">
      <Meter fight={fight} nowUs={nowUs} />
      {before && <p className="hud-earlier">{earlierLine(before, nowUs)}</p>}
    </div>
  );
}

function Meter({ fight, nowUs }: { fight: FightView; nowUs: number }) {
  const rows = meterRows(fight);
  const bar = breakLine(fight);
  return (
    <>
      <div className="hud-head">
        <p className="hud-title">
          <span
            aria-hidden="true"
            className="hud-dot"
            data-tone={fight.endedAtUs === null ? "combat" : "off"}
          />
          <span className="hud-title-text">Fight {fight.index}</span>
          <span className="hud-figure hud-time">{clock(lastedUs(fight, nowUs))}</span>
        </p>
        <p className="hud-sum">
          <span className="hud-figure hud-total">{amount(fight.damage)}</span>
          <span className="hud-figure hud-rate">{rateText(fight, nowUs)}</span>
        </p>
      </div>
      <ul className="hud-rows">
        {rows.map((row) => (
          <li key={row.name}>
            <p className="hud-row-text">
              <span className="hud-name">{row.name}</span>
              {row.crit && <span className="hud-crit">{row.crit}</span>}
              <span className="hud-figure hud-damage">{row.damage}</span>
              <span className="hud-figure hud-share">{row.percent}</span>
            </p>
            <div className="hud-bar">
              <div className="hud-bar-fill" style={{ width: `${row.share * 100}%` }} />
            </div>
          </li>
        ))}
      </ul>
      {bar && (
        <div className="hud-break" data-broken={bar.broken ? "" : undefined}>
          <p className="hud-row-text">
            <span className="hud-break-label">Break</span>
            <span className="hud-target-name">{bar.target}</span>
            <span className="hud-figure hud-break-left">{bar.text}</span>
          </p>
          <div className="hud-bar">
            <div className="hud-bar-fill" style={{ width: `${bar.share * 100}%` }} />
          </div>
        </div>
      )}
      {fight.actions.length > 0 && (
        <ol className="hud-actions">
          {actionLines(fight.actions).map((line) => (
            <li key={line.id}>
              <p className="hud-action">
                <span className="hud-who">{line.who}</span>
                <span className="hud-label">{line.label}</span>
                <span className="hud-figure hud-action-damage">{line.damage}</span>
              </p>
              {line.targets.length > 0 && (
                <ul className="hud-targets">
                  {line.targets.map((target) => (
                    <li key={target.name} className="hud-target">
                      <span className="hud-target-name">{target.name}</span>
                      <span className="hud-figure hud-action-damage">{target.damage}</span>
                    </li>
                  ))}
                  {line.more && <li className="hud-target">{line.more}</li>}
                </ul>
              )}
            </li>
          ))}
        </ol>
      )}
    </>
  );
}

/**
 * The watched keys, each lit while it is down: the ones with an action in a
 * row, or drawn where a keyboard has them (lib/keyLayout.ts).
 */
function Keys({ state, layout }: { state: OverlayState | null; layout: KeyLayout }) {
  const keys = state?.log.keys ?? [];
  if (keys.length === 0) return null;
  if (layout !== "row") return <KeyBoard layout={layout} board={BOARDS[layout]} keys={keys} />;
  return (
    <ul className="hud-keys" data-keys="row">
      {rowKeys(keys).map((key) => (
        <li key={key.name} className="hud-key" data-down={key.down ? "" : undefined}>
          {key.name}
        </li>
      ))}
    </ul>
  );
}

/** Where on the keyboard something sits, in key widths, for styles.css to turn into lengths. */
function span(x: number, w: number): CSSProperties {
  return { "--x": x, "--w": w } as CSSProperties;
}

/**
 * Part of a keyboard with the mouse beside it. A key the app does not read
 * is drawn faint and never lights up.
 */
function KeyBoard({ layout, board, keys }: { layout: string; board: Board; keys: KeyView[] }) {
  const down = downKeys(keys);
  const read = new Set(keys.map((key) => key.name));
  const lit = (name: string) => (down.has(name) ? "" : undefined);
  return (
    <div className="hud-keys" data-keys={layout} data-board="">
      <div className="hud-board" style={{ "--cols": boardColumns(board) } as CSSProperties}>
        {board.rows.map((row) => (
          <div key={row.caps.map((cap) => cap.name).join()} className="hud-board-row">
            {row.caps.map((cap) => (
              <span
                key={cap.name}
                className="hud-key"
                style={span(cap.x, cap.w)}
                data-down={lit(cap.name)}
                data-faint={read.has(cap.name) ? undefined : ""}
              >
                {cap.name}
              </span>
            ))}
            {row.captions.map((caption) => (
              <span
                key={caption.text + caption.x}
                className="hud-key-caption"
                style={span(caption.x, caption.w)}
              >
                {caption.text}
              </span>
            ))}
          </div>
        ))}
      </div>
      <div className="hud-mouse">
        <span className="hud-key" data-down={lit("LMB")}>
          L
        </span>
        <span className="hud-key" data-down={lit("RMB")}>
          R
        </span>
        {board.mouse?.map((text) => (
          <span key={text} className="hud-mouse-caption">
            {text}
          </span>
        ))}
        <span aria-hidden="true" className="hud-mouse-body" />
      </div>
    </div>
  );
}

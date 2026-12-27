import { type PointerEvent, useEffect, useMemo, useRef, useState } from "react";
import { amount } from "../lib/combatLog";
import { chartTime, type DamageOverTime, type Span, secondsText, timeTicks } from "../lib/fights";
import { formatCount, niceCeil } from "../lib/format";

const HEIGHT = 176;
const MARGIN = { top: 10, right: 12, bottom: 20, left: 46 };
/** Between two columns, and between two parts of one. */
const GAP = 2;
const MAX_COLUMN = 24;

const GRID = "#303030";
const AXIS = "#474747";

/**
 * One colour per character, in the order they first hit something in the
 * fight. The order is that of a palette checked for colour blindness on this
 * surface; a character past its end is grey.
 */
const SERIES = [
  "#338ced",
  "#e76624",
  "#00a888",
  "#d28e05",
  "#e24d8b",
  "#0aac23",
  "#9887ef",
  "#eb6263",
];
export const seriesColor = (index: number): string => SERIES[index] ?? "#9c9c9c";

/** A column's part: its top corners are round when nothing is on top of it. */
function partPath(x: number, y: number, width: number, height: number, top: boolean): string {
  const r = top ? Math.min(4, width / 2, height) : 0;
  return `M${x},${y + height}V${y + r}Q${x},${y} ${x + r},${y}H${x + width - r}Q${x + width},${y} ${x + width},${y + r}V${y + height}Z`;
}

/**
 * Damage dealt over a fight, stacked by character. The legend is the table of
 * characters beside it. A click hands on the time under the pointer.
 */
export function DamageChart({
  data,
  names,
  hidden,
  breaks,
  onPick,
}: {
  data: DamageOverTime;
  names: string[];
  /** When the game had hidden its interface. */
  hidden: Span[];
  /** When an enemy's Break bar was emptied, since the fight's start. */
  breaks: { atUs: number; target: string }[];
  onPick(sinceStartUs: number): void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [hover, setHover] = useState<number | null>(null);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(Math.floor(entry.contentRect.width));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const { bucketUs, columns } = data;
  // The last column can be cut short by the fight's end; it is drawn as wide
  // as the others.
  const spanUs = columns.length * bucketUs;
  const plotWidth = Math.max(0, width - MARGIN.left - MARGIN.right);
  const plotHeight = HEIGHT - MARGIN.top - MARGIN.bottom;
  const baseline = MARGIN.top + plotHeight;
  const top = useMemo(
    () => niceCeil(Math.max(1, ...columns.map((column) => column.total))),
    [columns],
  );
  const x = (us: number) => MARGIN.left + (us / spanUs) * plotWidth;
  const step = plotWidth / Math.max(1, columns.length);
  const columnWidth = Math.max(1, Math.min(MAX_COLUMN, step - GAP));
  const ready = plotWidth > 0;

  const columnAt = (event: PointerEvent<SVGSVGElement>) => {
    const bounds = event.currentTarget.getBoundingClientRect();
    const index = Math.floor((event.clientX - bounds.left - MARGIN.left) / step);
    return Math.min(columns.length - 1, Math.max(0, index));
  };
  const hovered = hover === null ? undefined : columns[hover];
  const hoveredBreak =
    hovered && breaks.find((moment) => moment.atUs >= hovered.fromUs && moment.atUs < hovered.toUs);
  const hoveredHidden =
    hovered && hidden.some((span) => span.fromUs < hovered.toUs && span.toUs > hovered.fromUs);

  return (
    <div className="flex flex-col px-3 pt-2 pb-1">
      <p className="flex items-center gap-4 text-[11px] text-dim">
        <span>Damage each {secondsText(bucketUs)}</span>
        {hidden.length > 0 && (
          <span className="flex items-center gap-1.5">
            <span aria-hidden="true" className="size-2.5 rounded-sm border border-axis bg-raised" />
            Interface hidden, not counted in the rate
          </span>
        )}
        {breaks.length > 0 && (
          <span className="flex items-center gap-1.5">
            <span aria-hidden="true" className="h-2.5 border-l border-dashed border-dim" />
            Break bar emptied
          </span>
        )}
      </p>
      <div ref={ref} className="relative" style={{ height: HEIGHT }}>
        {ready && (
          <svg
            width={width}
            height={HEIGHT}
            role="img"
            aria-label={`Damage each ${secondsText(bucketUs)} by character. The tables below hold the same figures.`}
            className="cursor-pointer"
            onPointerMove={(event) => setHover(columnAt(event))}
            onPointerLeave={() => setHover(null)}
            onPointerUp={(event) => onPick(columns[columnAt(event)]?.fromUs ?? 0)}
          >
            {hidden.map((span) => (
              <rect
                key={span.fromUs}
                x={x(span.fromUs)}
                y={MARGIN.top}
                width={Math.max(1, x(span.toUs) - x(span.fromUs))}
                height={plotHeight}
                className="fill-raised"
              />
            ))}
            {[0, 0.5, 1].map((fraction) => {
              const y = baseline - fraction * plotHeight;
              return (
                <g key={fraction}>
                  <line
                    x1={MARGIN.left}
                    x2={MARGIN.left + plotWidth}
                    y1={y}
                    y2={y}
                    stroke={fraction === 0 ? AXIS : GRID}
                  />
                  <text
                    x={MARGIN.left - 6}
                    y={y + 3.5}
                    textAnchor="end"
                    className="fill-dim text-[10px] tabular-nums"
                  >
                    {formatCount(top * fraction)}
                  </text>
                </g>
              );
            })}
            {timeTicks(spanUs).map((at) => (
              <text
                key={at}
                x={x(at)}
                y={HEIGHT - 5}
                textAnchor={at === 0 ? "start" : x(at) > width - 24 ? "end" : "middle"}
                className="fill-dim text-[10px] tabular-nums"
              >
                {chartTime(at, 1_000_000)}
              </text>
            ))}
            {breaks.map((moment) => (
              <line
                key={`${moment.atUs} ${moment.target}`}
                x1={x(Math.min(spanUs, moment.atUs))}
                x2={x(Math.min(spanUs, moment.atUs))}
                y1={MARGIN.top}
                y2={baseline}
                className="stroke-dim"
                strokeDasharray="3 3"
              />
            ))}
            {hover !== null && (
              <rect
                x={MARGIN.left + hover * step}
                y={MARGIN.top}
                width={step}
                height={plotHeight}
                fill={AXIS}
                opacity={0.5}
              />
            )}
            {columns.map((column, index) => {
              const left = MARGIN.left + index * step + (step - columnWidth) / 2;
              const last = column.damage.findLastIndex((damage) => damage > 0);
              let y = baseline;
              return (
                <g key={column.fromUs}>
                  {column.damage.map((damage, who) => {
                    if (damage <= 0) return null;
                    const height = (damage / top) * plotHeight;
                    const from = y;
                    y -= height;
                    // The gap is cut from the part on top of another.
                    const cut = from < baseline ? Math.min(GAP, height / 2) : 0;
                    return (
                      <path
                        key={names[who]}
                        d={partPath(left, y, columnWidth, height - cut, who === last)}
                        fill={seriesColor(who)}
                      />
                    );
                  })}
                </g>
              );
            })}
          </svg>
        )}
        {hover !== null && hovered && (
          <div
            className="pointer-events-none absolute top-1 z-10 rounded border border-line bg-raised px-2 py-1.5 text-xs whitespace-nowrap shadow-lg"
            style={
              MARGIN.left + hover * step > width / 2
                ? { right: width - (MARGIN.left + hover * step) + 8 }
                : { left: MARGIN.left + (hover + 1) * step + 8 }
            }
          >
            <p className="mb-1 text-dim tabular-nums">
              {chartTime(hovered.fromUs, bucketUs)} to {chartTime(hovered.toUs, bucketUs)}
              {hoveredHidden && " · interface hidden"}
              {hoveredBreak && ` · ${hoveredBreak.target} Broken`}
            </p>
            {hovered.damage.map(
              (damage, who) =>
                damage > 0 && (
                  <p key={names[who]} className="flex items-center gap-1.5">
                    <span
                      aria-hidden="true"
                      className="size-2 rounded-full"
                      style={{ background: seriesColor(who) }}
                    />
                    <span className="text-dim">{names[who]}</span>
                    <span className="ml-auto pl-3 tabular-nums">{amount(damage)}</span>
                  </p>
                ),
            )}
            {hovered.damage.filter((damage) => damage > 0).length !== 1 && (
              <p className="flex justify-between gap-3">
                <span className="text-dim">Total</span>
                <span className="tabular-nums">{amount(hovered.total)}</span>
              </p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

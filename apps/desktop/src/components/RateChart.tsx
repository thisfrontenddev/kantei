import { type PointerEvent, useEffect, useMemo, useRef, useState } from "react";
import { formatBytes, formatClock, formatCount, niceCeil } from "../lib/format";
import type { RateBucket } from "../lib/types";
import { Segmented } from "./ui";

type Metric = "packets" | "bytes";

const METRICS = [
  { value: "packets", label: "Packets" },
  { value: "bytes", label: "Bytes" },
] as const;

const HEIGHT = 168;
const MARGIN = { top: 10, right: 14, bottom: 22, left: 46 };

// Chart chrome and series colours (dark surface). Series colours match the
// `inbound` / `outbound` theme tokens used for direction marks elsewhere.
const SURFACE = "#191919";
const GRID = "#303030";
const AXIS = "#474747";
const SERIES = [
  { key: "in", name: "Inbound", color: "#338ced" },
  { key: "out", name: "Outbound", color: "#e76624" },
] as const;

function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(Math.floor(entry.contentRect.width));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, width] as const;
}

/**
 * Traffic per second over the last minute, inbound vs outbound.
 * While capturing, the newest (still filling) second is left out so the lines
 * do not dip at the right edge.
 */
export function RateChart({ series, live }: { series: RateBucket[]; live: boolean }) {
  const [metric, setMetric] = useState<Metric>("packets");
  const [hover, setHover] = useState<number | null>(null);
  const [ref, width] = useWidth();

  const buckets = useMemo(() => (live ? series.slice(0, -1) : series), [series, live]);
  const values = useMemo(
    () =>
      buckets.map((bucket) =>
        metric === "packets"
          ? { in: bucket.packetsIn, out: bucket.packetsOut }
          : { in: bucket.bytesIn, out: bucket.bytesOut },
      ),
    [buckets, metric],
  );
  const format = metric === "packets" ? formatCount : formatBytes;
  const unit = metric === "packets" ? "packets / s" : "payload bytes / s";

  const count = values.length;
  const peak = Math.max(1, ...values.map((value) => Math.max(value.in, value.out)));
  const top = niceCeil(peak);
  const plotWidth = Math.max(0, width - MARGIN.left - MARGIN.right);
  const plotHeight = HEIGHT - MARGIN.top - MARGIN.bottom;
  const baseline = MARGIN.top + plotHeight;
  const x = (index: number) => MARGIN.left + (count > 1 ? (index / (count - 1)) * plotWidth : 0);
  const y = (value: number) => MARGIN.top + plotHeight - (value / top) * plotHeight;

  const linePath = (key: "in" | "out") =>
    values
      .map(
        (value, index) =>
          `${index === 0 ? "M" : "L"}${x(index).toFixed(1)},${y(value[key]).toFixed(1)}`,
      )
      .join("");
  const areaPath = (key: "in" | "out") =>
    `${linePath(key)}L${x(count - 1).toFixed(1)},${baseline}L${x(0).toFixed(1)},${baseline}Z`;

  const last = values.at(-1);
  const hovered = hover !== null ? values[hover] : undefined;
  const hoveredBucket = hover !== null ? buckets[hover] : undefined;
  const empty = values.every((value) => value.in === 0 && value.out === 0);
  const ready = width > 0 && count > 1;

  const onMove = (event: PointerEvent<SVGSVGElement>) => {
    if (!ready) return;
    const bounds = event.currentTarget.getBoundingClientRect();
    const ratio = (event.clientX - bounds.left - MARGIN.left) / plotWidth;
    setHover(Math.min(count - 1, Math.max(0, Math.round(ratio * (count - 1)))));
  };

  return (
    <div className="flex flex-col gap-1 px-3 pt-2 pb-1">
      <div className="flex items-center justify-between gap-3">
        <ul className="flex items-center gap-4 text-xs text-dim">
          {SERIES.map((entry) => (
            <li key={entry.key} className="flex items-center gap-1.5">
              <span
                aria-hidden="true"
                className="h-0.5 w-3 rounded-full"
                style={{ background: entry.color }}
              />
              {entry.name}
              <span className="text-ink tabular-nums">{last ? format(last[entry.key]) : "0"}</span>
            </li>
          ))}
          <li>{unit}</li>
        </ul>
        <Segmented options={METRICS} value={metric} onChange={setMetric} label="Chart metric" />
      </div>

      <div ref={ref} className="relative" style={{ height: HEIGHT }}>
        {ready && (
          <svg
            width={width}
            height={HEIGHT}
            role="img"
            aria-label={`Inbound and outbound ${unit} over the last minute`}
            onPointerMove={onMove}
            onPointerLeave={() => setHover(null)}
          >
            {[0, 0.5, 1].map((fraction) => {
              const value = top * fraction;
              return (
                <g key={fraction}>
                  <line
                    x1={MARGIN.left}
                    x2={MARGIN.left + plotWidth}
                    y1={y(value)}
                    y2={y(value)}
                    stroke={fraction === 0 ? AXIS : GRID}
                    strokeWidth={1}
                  />
                  <text
                    x={MARGIN.left - 6}
                    y={y(value) + 3.5}
                    textAnchor="end"
                    className="fill-dim text-[10px] tabular-nums"
                  >
                    {format(value)}
                  </text>
                </g>
              );
            })}

            {[0, Math.floor((count - 1) / 2), count - 1].map((index, position) => (
              <text
                key={index}
                x={x(index)}
                y={HEIGHT - 6}
                textAnchor={position === 0 ? "start" : position === 2 ? "end" : "middle"}
                className="fill-dim text-[10px] tabular-nums"
              >
                {formatClock((buckets[index]?.t ?? 0) * 1_000_000)}
              </text>
            ))}

            {SERIES.map((entry) => (
              <path
                key={`area-${entry.key}`}
                d={areaPath(entry.key)}
                fill={entry.color}
                opacity={0.1}
              />
            ))}
            {SERIES.map((entry) => (
              <path
                key={`line-${entry.key}`}
                d={linePath(entry.key)}
                fill="none"
                stroke={entry.color}
                strokeWidth={2}
                strokeLinejoin="round"
                strokeLinecap="round"
              />
            ))}

            {hover !== null && (
              <line
                x1={x(hover)}
                x2={x(hover)}
                y1={MARGIN.top}
                y2={baseline}
                stroke={AXIS}
                strokeWidth={1}
              />
            )}
            {SERIES.map((entry) => {
              const index = hover ?? count - 1;
              const value = values[index];
              if (!value) return null;
              return (
                <circle
                  key={`dot-${entry.key}`}
                  cx={x(index)}
                  cy={y(value[entry.key])}
                  r={4}
                  fill={entry.color}
                  stroke={SURFACE}
                  strokeWidth={2}
                />
              );
            })}
          </svg>
        )}

        {ready && empty && (
          <p className="pointer-events-none absolute inset-0 flex items-center justify-center text-xs text-dim">
            No traffic in this window
          </p>
        )}

        {hover !== null && hovered && hoveredBucket && (
          <div
            className="pointer-events-none absolute top-1 z-10 rounded border border-line bg-raised px-2 py-1.5 text-xs shadow-lg"
            style={
              x(hover) > width / 2 ? { right: width - x(hover) + 10 } : { left: x(hover) + 10 }
            }
          >
            <p className="mb-1 text-dim tabular-nums">{formatClock(hoveredBucket.t * 1_000_000)}</p>
            {SERIES.map((entry) => (
              <p key={entry.key} className="flex items-center gap-1.5 whitespace-nowrap">
                <span
                  aria-hidden="true"
                  className="size-2 rounded-full"
                  style={{ background: entry.color }}
                />
                <span className="text-dim">{entry.name}</span>
                <span className="ml-auto pl-3 text-ink tabular-nums">
                  {format(hovered[entry.key])}
                </span>
              </p>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

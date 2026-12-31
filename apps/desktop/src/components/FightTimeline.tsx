import { useVirtualizer } from "@tanstack/react-virtual";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { amount } from "../lib/combatLog";
import {
  attackName,
  breakText,
  callText,
  lineAt,
  type TimelineFilter,
  timelineLines,
} from "../lib/fights";
import { formatOffset } from "../lib/format";
import type { FightEntry } from "../lib/types";
import { EmptyState, Segmented } from "./ui";

const ROW_HEIGHT = 24;

const FILTERS: readonly { value: TimelineFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "input", label: "Keys" },
  { value: "skill", label: "Skills" },
  { value: "hit", label: "Hits" },
  { value: "buff", label: "Buffs" },
];

/** What a line says, what goes to its right edge, and more for a tooltip. */
function line(entry: FightEntry): { text: ReactNode; value: string; title: string } {
  switch (entry.kind) {
    case "input":
      return {
        text: (
          <>
            <kbd className="mr-2 rounded border border-axis bg-raised px-1 font-mono text-[10px]">
              {entry.key}
            </kbd>
            <span className="text-dim">{entry.action}</span>
          </>
        ),
        value: entry.heldUs === null ? "" : `held ${(entry.heldUs / 1_000_000).toFixed(2)} s`,
        title: "Key press",
      };
    case "skill":
      return {
        text: (
          <>
            {entry.character ?? "?"} <span className="text-dim">{callText(entry.section)}</span>
          </>
        ),
        value: "",
        title: `Skill call: section ${entry.section ?? "not named"}${entry.ability ? ` of ${entry.ability}` : ""}`,
      };
    case "hit":
      return {
        text: (
          <>
            {entry.attacker} <span className="text-dim">hits</span> {entry.target}
            {(entry.byPlayer || entry.dealtBy || entry.after) && (
              <span className="text-dim"> · {attackName(entry)}</span>
            )}
            {entry.critical && <span className="ml-1.5 text-[11px] text-dim">crit</span>}
            {entry.breakBar?.emptied && <span className="ml-1.5 font-medium">Broken</span>}
            {entry.defeated && <span className="ml-1.5 font-medium">defeated</span>}
          </>
        ),
        value: amount(entry.damage),
        title: [
          `${attackName(entry)} on ${entry.target}`,
          entry.critical === undefined ? null : entry.critical ? "critical" : "not critical",
          entry.breakBar && breakText(entry.breakBar),
          entry.effect,
          entry.after && `after ${entry.after}`,
          entry.reportedBy && `the game reported ${entry.reportedBy} as the attacker`,
        ]
          .filter(Boolean)
          .join(" · "),
      };
    case "buff": {
      const name = entry.name ?? entry.class ?? `effect ${entry.id}`;
      return {
        text: (
          <>
            {entry.character ?? "?"} <span className="text-dim">gets</span> {name}
            {entry.stacks !== null && entry.stacks > 1 && (
              <span className="ml-1.5 text-[11px] text-dim">×{entry.stacks}</span>
            )}
          </>
        ),
        value: entry.durationUs === null ? "" : `${(entry.durationUs / 1_000_000).toFixed(1)} s`,
        title: [
          entry.name === null ? "An effect the game does not show" : "Buff",
          entry.class,
          entry.desc,
          entry.durationUs === null ? "lasts until removed" : null,
          entry.endedUs !== null
            ? `removed after ${((entry.endedUs - entry.atUs) / 1_000_000).toFixed(1)} s`
            : entry.goneUs !== undefined && entry.goneUs !== null
              ? `${entry.character ?? "the character"} left the view with it on`
              : "its removal was not seen",
        ]
          .filter(Boolean)
          .join(" · "),
      };
    }
    case "interface":
      return {
        text: (
          <span className="text-dim italic">
            {entry.shown ? "The cutscene ends" : "A cutscene starts"}
          </span>
        ),
        value: "",
        title:
          "The game hides its own interface: an ultimate's cutscene, mostly. This time is not counted in the damage per second.",
      };
  }
}

/**
 * Key presses, skill calls and hits in the order they came. Only the lines in
 * view exist in the page: a long fight has thousands. `jump` scrolls to a
 * time since the fight's start.
 */
export function FightTimeline({
  entries,
  startedAtUs,
  dropped,
  jump,
}: {
  entries: FightEntry[];
  startedAtUs: number;
  dropped: number;
  jump: { atUs: number } | null;
}) {
  const [filter, setFilter] = useState<TimelineFilter>("all");
  const lines = useMemo(() => timelineLines(entries, filter), [entries, filter]);
  const scroller = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });
  const latest = useRef(lines);
  latest.current = lines;
  useEffect(() => {
    if (jump && latest.current.length > 0) {
      virtualizer.scrollToIndex(lineAt(latest.current, startedAtUs + jump.atUs), {
        align: "start",
      });
    }
  }, [jump, startedAtUs, virtualizer]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 pb-2">
        <Segmented label="Lines to show" options={FILTERS} value={filter} onChange={setFilter} />
      </div>
      {dropped > 0 && (
        <p className="shrink-0 border-b border-line px-3 py-1 text-[11px] text-dim">
          A very long fight: its first {amount(dropped)} lines were not kept.
        </p>
      )}
      {lines.length === 0 ? (
        <EmptyState title="Nothing to list" />
      ) : (
        <div ref={scroller} className="min-h-0 flex-1 overflow-auto">
          <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => {
              const entry = lines[item.index];
              if (!entry) return null;
              const { text, value, title } = line(entry);
              const quiet = entry.kind === "hit" && !entry.byPlayer;
              return (
                <div
                  key={item.key}
                  title={title}
                  className={`absolute left-0 flex w-full items-center gap-3 px-3 text-xs hover:bg-raised ${quiet ? "opacity-60" : ""}`}
                  style={{ height: ROW_HEIGHT, transform: `translateY(${item.start}px)` }}
                >
                  <span className="w-14 shrink-0 text-right font-mono text-[11px] text-dim tabular-nums">
                    {formatOffset(entry.atUs, startedAtUs)}
                  </span>
                  <span className="min-w-0 flex-1 truncate">{text}</span>
                  <span
                    className={`shrink-0 tabular-nums ${entry.kind === "hit" ? "" : "text-[11px] text-dim"}`}
                  >
                    {value}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

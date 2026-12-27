import { useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useEffect, useRef } from "react";
import { formatOffset } from "../lib/format";
import type { PacketSummary } from "../lib/types";
import { DirectionMark } from "./ui";

const ROW_HEIGHT = 26;
const COLUMNS =
  "grid grid-cols-[56px_72px_48px_40px_52px_150px_48px_minmax(0,1fr)] items-center gap-x-2 px-3";

/**
 * Virtualised packet list: only the visible rows exist in the DOM, so it stays
 * smooth with a hundred thousand packets. With `follow` on it sticks to the
 * newest packet; scrolling up turns that off. Arrow keys move the selection.
 */
export function PacketTable({
  packets,
  originUs,
  selectedId,
  onSelect,
  follow,
  onFollowChange,
}: {
  packets: PacketSummary[];
  originUs: number;
  selectedId: number | null;
  onSelect(id: number): void;
  follow: boolean;
  onFollowChange(follow: boolean): void;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: packets.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });

  const count = packets.length;
  useEffect(() => {
    if (follow && count > 0) virtualizer.scrollToIndex(count - 1, { align: "end" });
  }, [follow, count, virtualizer]);

  const onScroll = () => {
    const element = scroller.current;
    if (!element) return;
    const atEnd = element.scrollHeight - element.scrollTop - element.clientHeight < ROW_HEIGHT * 2;
    if (atEnd !== follow) onFollowChange(atEnd);
  };

  const onRowKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const next = index + (event.key === "ArrowDown" ? 1 : -1);
    const target = packets[next];
    if (!target) return;
    onFollowChange(false);
    onSelect(target.id);
    virtualizer.scrollToIndex(next, { align: "auto" });
    // The neighbouring row may only exist after the list has scrolled.
    requestAnimationFrame(() => {
      scroller.current
        ?.querySelector<HTMLButtonElement>(`[data-packet-id="${target.id}"]`)
        ?.focus({ preventScroll: true });
    });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className={`${COLUMNS} h-7 shrink-0 border-b border-line text-[11px] text-dim`}>
        <span>#</span>
        <span>Time (s)</span>
        <span>Dir</span>
        <span>Proto</span>
        <span>Port</span>
        <span>Remote</span>
        <span className="text-right">Bytes</span>
        <span>What we can read</span>
      </div>
      <div ref={scroller} onScroll={onScroll} className="min-h-0 flex-1 overflow-auto">
        <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
          {virtualizer.getVirtualItems().map((item) => {
            const packet = packets[item.index];
            if (!packet) return null;
            const selected = packet.id === selectedId;
            return (
              <button
                key={packet.id}
                type="button"
                data-packet-id={packet.id}
                aria-pressed={selected}
                onClick={() => onSelect(packet.id)}
                onKeyDown={(event) => onRowKeyDown(event, item.index)}
                className={`${COLUMNS} absolute left-0 w-full text-left font-mono text-[11px] tabular-nums ${
                  selected ? "bg-accent/25" : "hover:bg-raised"
                }`}
                style={{ height: ROW_HEIGHT, transform: `translateY(${item.start}px)` }}
              >
                <span className="text-dim">{packet.id}</span>
                <span>{formatOffset(packet.tsUs, originUs)}</span>
                <span className="font-sans">
                  <DirectionMark direction={packet.direction} />
                </span>
                <span className="text-dim">{packet.transport}</span>
                <span className="text-dim">{packet.localPort}</span>
                <span className="truncate">{packet.remote}</span>
                <span className="text-right">{packet.len}</span>
                <span className="truncate font-sans">
                  {packet.label && (
                    <span className="mr-2 font-medium text-ink">{packet.label}</span>
                  )}
                  <span className="text-dim">{packet.strings.join("  ·  ")}</span>
                </span>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}

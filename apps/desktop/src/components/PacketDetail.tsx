import { useEffect, useMemo, useState } from "react";
import { formatOffset, hexToBytes, shiftBytes } from "../lib/format";
import type { PacketDetail as Detail, FoundString } from "../lib/types";
import { HexView } from "./HexView";
import { DirectionMark, EmptyState, Segmented } from "./ui";

const SHIFTS = [0, 1, 2, 3, 4, 5, 6, 7].map((value) => ({ value, label: String(value) }));

interface Marked {
  found: FoundString;
  /** Has an `i32` length prefix (an Unreal FString) rather than being a bare run. */
  prefixed: boolean;
}

function byteRange({ found, prefixed }: Marked) {
  const start = Math.floor(found.bitOffset / 8);
  const charBytes = found.wide ? 2 : 1;
  const length = prefixed ? 4 + (found.text.length + 1) * charBytes : found.text.length;
  return { start, end: start + length };
}

/**
 * One packet in full: where it went, any text found in it, and a hex dump that
 * can be re-read at each of the eight bit alignments. Unreal packs fields at
 * arbitrary bit offsets, so text is often only visible at a non-zero shift.
 */
export function PacketDetail({
  detail,
  originUs,
}: {
  detail: Detail | null | undefined;
  originUs: number;
}) {
  const [shift, setShift] = useState(0);
  const [marked, setMarked] = useState<Marked | null>(null);

  const packetId = detail?.summary.id;
  // biome-ignore lint/correctness/useExhaustiveDependencies: reset the view when another packet is shown
  useEffect(() => {
    setShift(0);
    setMarked(null);
  }, [packetId]);

  const bytes = useMemo(() => hexToBytes(detail?.payloadHex ?? ""), [detail?.payloadHex]);
  const view = useMemo(() => shiftBytes(bytes, shift), [bytes, shift]);

  if (detail === undefined) {
    return (
      <EmptyState title="Select a packet">
        Its payload opens here as a hex dump, with any readable text pointed out.
      </EmptyState>
    );
  }
  if (detail === null) {
    return (
      <EmptyState title="Packet no longer in memory">
        Only the most recent packets are kept in memory. The full capture is still in its pcap file;
        reopen it from Sessions.
      </EmptyState>
    );
  }

  const { summary } = detail;
  const strings: Marked[] = [
    ...detail.fstrings.map((found) => ({ found, prefixed: true })),
    ...detail.asciiRuns
      .filter((run) => !detail.fstrings.some((found) => found.text.includes(run.text)))
      .map((found) => ({ found, prefixed: false })),
  ];
  const highlight = marked && marked.found.bitOffset % 8 === shift ? byteRange(marked) : null;

  const mark = (entry: Marked) => {
    setMarked(entry);
    setShift(entry.found.bitOffset % 8);
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <dl className="grid shrink-0 grid-cols-[auto_1fr] gap-x-3 gap-y-1 border-b border-line p-3 text-xs">
        <dt className="text-dim">Packet</dt>
        <dd className="tabular-nums">
          #{summary.id} at {formatOffset(summary.tsUs, originUs)} s
        </dd>
        <dt className="text-dim">Route</dt>
        <dd className="flex flex-wrap items-center gap-x-2">
          <DirectionMark direction={summary.direction} />
          <span className="font-mono">
            {summary.transport} :{summary.localPort} {summary.direction === "inbound" ? "←" : "→"}{" "}
            {summary.remote}
          </span>
        </dd>
        <dt className="text-dim">Payload</dt>
        <dd className="tabular-nums">{summary.len} bytes</dd>
        {summary.label && (
          <>
            <dt className="text-dim">Recognised</dt>
            <dd>
              {summary.label}{" "}
              <span className="text-dim">(layout from nte-exporter, not yet verified)</span>
            </dd>
          </>
        )}
      </dl>

      {strings.length > 0 && (
        <div className="max-h-40 shrink-0 overflow-auto border-b border-line p-2">
          <p className="px-1 pb-1 text-[11px] text-dim">Text found · click to locate</p>
          <ul>
            {strings.map((entry) => {
              const { found } = entry;
              const active = marked?.found === found;
              return (
                <li key={`${found.bitOffset}-${found.text}`}>
                  <button
                    type="button"
                    onClick={() => mark(entry)}
                    className={`flex w-full items-baseline justify-between gap-3 rounded px-1 py-0.5 text-left text-xs ${
                      active ? "bg-accent/25" : "hover:bg-raised"
                    }`}
                  >
                    <span className="truncate font-mono">{found.text}</span>
                    <span className="shrink-0 text-[11px] text-dim tabular-nums">
                      byte {Math.floor(found.bitOffset / 8)} · bit {found.bitOffset % 8}
                      {found.wide ? " · UTF-16" : ""}
                      {entry.prefixed ? "" : " · no length prefix"}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
      )}

      <div className="flex h-9 shrink-0 items-center justify-between gap-3 border-b border-line px-3">
        <span className="text-[11px] text-dim">Read bytes starting at bit</span>
        <Segmented options={SHIFTS} value={shift} onChange={setShift} label="Bit shift" />
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        <HexView bytes={view} highlight={highlight} />
      </div>
    </div>
  );
}

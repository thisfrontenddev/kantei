import { useMemo, useState } from "react";
import { PacketDetail } from "../components/PacketDetail";
import { PacketTable } from "../components/PacketTable";
import { RateChart } from "../components/RateChart";
import { Button, DirectionMark, EmptyState, Panel, Segmented } from "../components/ui";
import { isTauri } from "../lib/backend";
import { fileName, formatBytes, formatCount } from "../lib/format";
import type { FlowStat, PacketSummary, Stats } from "../lib/types";
import { useStore } from "../state/store";

type DirectionFilter = "all" | "inbound" | "outbound";

const DIRECTIONS = [
  { value: "all", label: "All" },
  { value: "inbound", label: "In" },
  { value: "outbound", label: "Out" },
] as const;

function matches(packet: PacketSummary, needle: string): boolean {
  if (packet.remote.includes(needle) || String(packet.localPort).includes(needle)) return true;
  if (packet.label?.toLowerCase().includes(needle)) return true;
  return packet.strings.some((text) => text.toLowerCase().includes(needle));
}

function StatTile({ label, value, sub }: { label: string; value: string; sub: string }) {
  return (
    <div className="min-w-0 rounded-md border border-line bg-surface px-3 py-2">
      <p className="truncate text-[11px] text-dim">{label}</p>
      <p className="text-lg leading-6 font-semibold">{value}</p>
      <p className="truncate text-[11px] text-dim">{sub}</p>
    </div>
  );
}

function Tiles({
  stats,
  ignored,
  filtering,
}: {
  stats: Stats;
  ignored: number;
  filtering: boolean;
}) {
  return (
    <div className="grid shrink-0 grid-cols-4 gap-3">
      <StatTile
        label="Inbound (server to you)"
        value={formatCount(stats.packetsIn)}
        sub={`packets · ${formatBytes(stats.bytesIn)}`}
      />
      <StatTile
        label="Outbound (you to server)"
        value={formatCount(stats.packetsOut)}
        sub={`packets · ${formatBytes(stats.bytesOut)}`}
      />
      <StatTile
        label="Remote endpoints"
        value={formatCount(stats.flowCount)}
        sub="distinct server address and port pairs"
      />
      <StatTile
        label="Other traffic ignored"
        value={formatCount(ignored)}
        sub={
          filtering ? "packets from other programs, not saved" : "filter off: everything is kept"
        }
      />
    </div>
  );
}

function FlowTable({ flows }: { flows: FlowStat[] }) {
  if (flows.length === 0) {
    return <p className="p-3 text-xs text-dim">No endpoints yet.</p>;
  }
  return (
    <div className="min-h-0 flex-1 overflow-auto">
      <table className="w-full text-left text-[11px] tabular-nums">
        <thead className="sticky top-0 bg-surface text-dim">
          <tr>
            <th className="px-3 py-1.5 font-normal">Remote</th>
            <th className="px-2 py-1.5 font-normal">Proto</th>
            <th className="px-2 py-1.5 text-right font-normal">
              <DirectionMark direction="inbound" />
            </th>
            <th className="px-3 py-1.5 text-right font-normal">
              <DirectionMark direction="outbound" />
            </th>
          </tr>
        </thead>
        <tbody>
          {flows.map((flow) => (
            <tr
              key={`${flow.transport}-${flow.remote}-${flow.localPort}`}
              className="border-t border-line"
            >
              <td className="px-3 py-1 font-mono">{flow.remote}</td>
              <td className="px-2 py-1 text-dim">{flow.transport}</td>
              <td className="px-2 py-1 text-right">{formatBytes(flow.bytesIn)}</td>
              <td className="px-3 py-1 text-right">{formatBytes(flow.bytesOut)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function LivePage() {
  const status = useStore((state) => state.status);
  const stats = useStore((state) => state.stats);
  const packets = useStore((state) => state.packets);
  const selectedId = useStore((state) => state.selectedId);
  const detail = useStore((state) => state.detail);
  const select = useStore((state) => state.select);
  const loadSample = useStore((state) => state.loadSample);
  const busy = useStore((state) => state.busy);

  const [query, setQuery] = useState("");
  const [direction, setDirection] = useState<DirectionFilter>("all");
  const [readableOnly, setReadableOnly] = useState(false);
  const [follow, setFollow] = useState(true);

  const needle = query.trim().toLowerCase();
  const visible = useMemo(() => {
    if (!needle && direction === "all" && !readableOnly) return packets;
    return packets.filter(
      (packet) =>
        (direction === "all" || packet.direction === direction) &&
        (!readableOnly || packet.label !== null || packet.strings.length > 0) &&
        (!needle || matches(packet, needle)),
    );
  }, [packets, needle, direction, readableOnly]);

  const live = status?.mode === "live";
  const originUs = status?.startedAtUs ?? packets[0]?.tsUs ?? 0;

  if (!status || !stats || (packets.length === 0 && !live)) {
    return (
      <EmptyState title="Nothing captured yet">
        <p>
          Press <strong className="text-ink">Start capture</strong>, then launch or switch to the
          game. Only packets that belong to the game client are recorded.
        </p>
        <p className="mt-3">
          <Button onClick={() => void loadSample()} disabled={busy}>
            Load synthetic sample data
          </Button>
        </p>
        {!isTauri && <p className="mt-3">Browser preview: all data here is simulated.</p>}
      </EmptyState>
    );
  }

  const waiting = live && status.filtering && status.gamePids.length === 0;
  const sourceName = status.source ? fileName(status.source) : "";

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 p-3">
      <Tiles stats={stats} ignored={status.ignoredPackets} filtering={status.filtering} />

      <div className="grid shrink-0 grid-cols-[minmax(0,1fr)_380px] gap-3">
        <Panel title="Traffic, last 60 seconds">
          <RateChart series={stats.series} live={live} />
        </Panel>
        <Panel title="Busiest remote endpoints (payload bytes)" className="h-[246px]">
          <FlowTable flows={stats.flows} />
        </Panel>
      </div>

      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_540px] gap-3">
        <Panel
          title={
            waiting
              ? "Packets · waiting for the game to start"
              : `Packets · ${formatCount(visible.length)}${
                  visible.length === packets.length ? "" : ` of ${formatCount(packets.length)}`
                }${sourceName ? ` · ${sourceName}` : ""}`
          }
          actions={
            <div className="flex items-center gap-2">
              <label className="flex items-center gap-1.5 text-[11px] text-dim">
                <input
                  type="checkbox"
                  checked={readableOnly}
                  onChange={(event) => setReadableOnly(event.target.checked)}
                />
                Readable only
              </label>
              <Segmented
                options={DIRECTIONS}
                value={direction}
                onChange={setDirection}
                label="Direction"
              />
              <input
                type="search"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Filter by text, address or port"
                aria-label="Filter packets"
                className="h-6 w-44 rounded border border-line bg-raised px-2 text-[11px] placeholder:text-dim"
              />
              <Button onClick={() => setFollow(true)} disabled={follow} className="h-6">
                Jump to newest
              </Button>
            </div>
          }
        >
          <PacketTable
            packets={visible}
            originUs={originUs}
            selectedId={selectedId}
            onSelect={(id) => void select(id)}
            follow={follow}
            onFollowChange={setFollow}
          />
        </Panel>
        <Panel title="Packet contents">
          <PacketDetail detail={selectedId === null ? undefined : detail} originUs={originUs} />
        </Panel>
      </div>
    </div>
  );
}

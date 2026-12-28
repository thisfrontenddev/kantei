import { Button, EmptyState, Panel } from "../components/ui";
import { formatBytes, formatCount, formatDateTime, formatDuration } from "../lib/format";
import { useStore } from "../state/store";

export function SessionsPage() {
  const sessions = useStore((state) => state.sessions);
  const info = useStore((state) => state.info);
  const busy = useStore((state) => state.busy);
  const live = useStore((state) => state.status?.mode === "live");
  const openSession = useStore((state) => state.openSession);
  const openCaptureFile = useStore((state) => state.openCaptureFile);
  const loadSample = useStore((state) => state.loadSample);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 px-gutter pt-3 pb-gutter">
      <Panel
        className="flex-1"
        title="Recorded captures"
        actions={
          <div className="flex items-center gap-2">
            <Button onClick={() => void loadSample()} disabled={busy || live} className="h-6">
              Load sample data
            </Button>
            <Button onClick={() => void openCaptureFile()} disabled={busy || live} className="h-6">
              Open pcap file…
            </Button>
          </div>
        }
      >
        {sessions.length === 0 ? (
          <EmptyState title="No captures recorded yet">
            Every capture is saved as a standard pcap file (also readable in Wireshark) and listed
            here so it can be reopened and re-analysed as decoders improve.
          </EmptyState>
        ) : (
          <div className="min-h-0 flex-1 overflow-auto">
            <table className="w-full text-left text-xs tabular-nums">
              <thead className="sticky top-0 bg-surface text-[11px] text-dim">
                <tr>
                  <th className="px-3 py-2 font-normal">#</th>
                  <th className="px-3 py-2 font-normal">Started</th>
                  <th className="px-3 py-2 font-normal">Length</th>
                  <th className="px-3 py-2 text-right font-normal">Packets</th>
                  <th className="px-3 py-2 text-right font-normal">Payload</th>
                  <th className="px-3 py-2 font-normal">File</th>
                  <th className="px-3 py-2" />
                </tr>
              </thead>
              <tbody>
                {sessions.map((session) => (
                  <tr key={session.id} className="border-t border-line">
                    <td className="px-3 py-1.5 text-dim">{session.id}</td>
                    <td className="px-3 py-1.5">{formatDateTime(session.startedAtUs)}</td>
                    <td className="px-3 py-1.5">
                      {session.endedAtUs === null
                        ? "not closed cleanly"
                        : formatDuration(session.endedAtUs - session.startedAtUs)}
                    </td>
                    <td className="px-3 py-1.5 text-right">{formatCount(session.packets)}</td>
                    <td className="px-3 py-1.5 text-right">{formatBytes(session.bytes)}</td>
                    <td
                      className="max-w-0 truncate px-3 py-1.5 font-mono text-[11px] text-dim"
                      title={session.pcapPath}
                    >
                      {session.pcapPath}
                    </td>
                    <td className="px-3 py-1.5 text-right">
                      <Button
                        onClick={() => void openSession(session.id)}
                        disabled={busy || live}
                        className="h-6"
                      >
                        Open
                      </Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Panel>
      {info && (
        <p className="shrink-0 px-1 text-[11px] text-dim">
          Captures and the database are stored in <span className="font-mono">{info.dataDir}</span>.
          They can contain your account identifiers; do not share them publicly.
        </p>
      )}
    </div>
  );
}

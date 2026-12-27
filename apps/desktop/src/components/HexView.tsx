import { useMemo } from "react";
import { asciiChar, byteToHex } from "../lib/format";

const BYTES_PER_ROW = 16;

/** Classic offset / hex / ASCII dump. `highlight` is a half-open byte range. */
export function HexView({
  bytes,
  highlight,
}: {
  bytes: Uint8Array;
  highlight: { start: number; end: number } | null;
}) {
  const rows = useMemo(() => {
    const result: number[] = [];
    for (let offset = 0; offset < bytes.length; offset += BYTES_PER_ROW) result.push(offset);
    return result;
  }, [bytes]);

  const marked = (index: number) =>
    highlight !== null && index >= highlight.start && index < highlight.end;

  if (bytes.length === 0) {
    return <p className="p-3 text-xs text-dim">This packet has no payload.</p>;
  }

  return (
    <div className="w-max p-3 font-mono text-[11px] leading-[18px] select-text">
      {rows.map((offset) => {
        const indices = Array.from(
          { length: Math.min(BYTES_PER_ROW, bytes.length - offset) },
          (_, column) => offset + column,
        );
        return (
          <div key={offset} className="flex whitespace-pre">
            <span className="w-[6ch] shrink-0 text-dim">
              {offset.toString(16).padStart(4, "0")}
            </span>
            <span className="w-[50ch] shrink-0">
              {indices.map((index) => (
                <span
                  key={index}
                  className={`${marked(index) ? "bg-accent/35 text-ink" : ""} ${
                    index % BYTES_PER_ROW === 8 ? "ml-[1ch]" : ""
                  }`}
                >
                  {byteToHex(bytes[index] ?? 0)}{" "}
                </span>
              ))}
            </span>
            <span className="text-dim">
              {indices.map((index) => (
                <span key={index} className={marked(index) ? "bg-accent/35 text-ink" : ""}>
                  {asciiChar(bytes[index] ?? 0)}
                </span>
              ))}
            </span>
          </div>
        );
      })}
    </div>
  );
}

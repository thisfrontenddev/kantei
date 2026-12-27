// Pure formatting and byte helpers. Keep this file free of DOM and Tauri imports.

const COUNT = new Intl.NumberFormat("en-US");

/** 1,284 below ten thousand, then 12.9K / 4.2M. */
export function formatCount(value: number): string {
  if (value < 10_000) return COUNT.format(value);
  if (value < 1_000_000) return `${trimZero((value / 1_000).toFixed(1))}K`;
  return `${trimZero((value / 1_000_000).toFixed(1))}M`;
}

/** Decimal units, as network tools report them: 512 B, 1.4 kB, 3.2 MB. */
export function formatBytes(bytes: number): string {
  if (bytes < 1_000) return `${bytes} B`;
  if (bytes < 1_000_000) return `${trimZero((bytes / 1_000).toFixed(1))} kB`;
  if (bytes < 1_000_000_000) return `${trimZero((bytes / 1_000_000).toFixed(1))} MB`;
  return `${trimZero((bytes / 1_000_000_000).toFixed(2))} GB`;
}

function trimZero(text: string): string {
  return text.replace(/\.0+$/, "");
}

/** 0.4s, 12.3s, 4m 05s, 1h 02m. */
export function formatDuration(micros: number): string {
  const seconds = Math.max(0, micros) / 1_000_000;
  if (seconds < 60) return `${seconds.toFixed(1)}s`;
  const whole = Math.floor(seconds);
  if (whole < 3_600) return `${Math.floor(whole / 60)}m ${pad2(whole % 60)}s`;
  return `${Math.floor(whole / 3_600)}h ${pad2(Math.floor((whole % 3_600) / 60))}m`;
}

/** Seconds since `originUs` with millisecond precision, e.g. "12.345". */
export function formatOffset(tsUs: number, originUs: number): string {
  return ((tsUs - originUs) / 1_000_000).toFixed(3);
}

/** Local wall-clock time, HH:MM:SS. */
export function formatClock(tsUs: number): string {
  const date = new Date(tsUs / 1_000);
  return `${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}`;
}

/** Local date and time, YYYY-MM-DD HH:MM:SS. */
export function formatDateTime(tsUs: number): string {
  const date = new Date(tsUs / 1_000);
  const day = `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;
  return `${day} ${formatClock(tsUs)}`;
}

function pad2(value: number): string {
  return value.toString().padStart(2, "0");
}

/** Last path segment of a Windows or POSIX path. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export function hexToBytes(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length >> 1);
  for (let index = 0; index < bytes.length; index++) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

export function byteToHex(byte: number): string {
  return byte.toString(16).padStart(2, "0");
}

/**
 * View `bytes` as they read when every byte starts `shift` bits later
 * (least-significant bit first, as Unreal writes bit streams). Mirrors
 * `nte_protocol::bits::shifted`: one byte shorter for a non-zero shift.
 */
export function shiftBytes(bytes: Uint8Array, shift: number): Uint8Array {
  if (shift === 0) return bytes;
  const out = new Uint8Array(Math.max(0, bytes.length - 1));
  for (let index = 0; index < out.length; index++) {
    const low = bytes[index] ?? 0;
    const high = bytes[index + 1] ?? 0;
    out[index] = ((low >> shift) | (high << (8 - shift))) & 0xff;
  }
  return out;
}

/** Printable ASCII, or "." for everything else. */
export function asciiChar(byte: number): string {
  return byte >= 0x20 && byte <= 0x7e ? String.fromCharCode(byte) : ".";
}

/** Smallest of 1, 2 or 5 times a power of ten that is >= `value` (minimum 1). */
export function niceCeil(value: number): number {
  if (value <= 1) return 1;
  const power = 10 ** Math.floor(Math.log10(value));
  for (const step of [1, 2, 5, 10]) {
    if (step * power >= value) return step * power;
  }
  return 10 * power;
}

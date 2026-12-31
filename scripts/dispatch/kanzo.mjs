// A small client for the Kanzo board over its MCP endpoint (HTTP, JSON-RPC).
// It goes through curl: bun does not trust the certificate of the LAN host,
// Windows does. The URL comes from KANTEI_KANZO_URL, else from the user's
// Claude Code configuration (~/.claude.json, mcpServers.kanzo.url).

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";

export const PROJECT = "kantei";

export function kanzoUrl(env = process.env) {
  if (env.KANTEI_KANZO_URL) return env.KANTEI_KANZO_URL;
  const file = path.join(homedir(), ".claude.json");
  if (existsSync(file)) {
    const url = JSON.parse(readFileSync(file, "utf8"))?.mcpServers?.kanzo?.url;
    if (url) return url;
  }
  throw new Error("No Kanzo URL: set KANTEI_KANZO_URL or add the kanzo MCP server to Claude Code.");
}

/** One JSON-RPC call; the answer may come as plain JSON or as an SSE stream. */
function post(url, body, session) {
  const headers = [
    "-H",
    "Content-Type: application/json",
    "-H",
    "Accept: application/json, text/event-stream",
  ];
  if (session) headers.push("-H", `Mcp-Session-Id: ${session}`);
  const done = spawnSync(
    "curl",
    ["-sS", "-m", "20", "--ssl-no-revoke", "-D", "-", "-X", "POST", url, ...headers, "-d", body],
    { encoding: "utf8", windowsHide: true, maxBuffer: 16 * 1024 * 1024 },
  );
  if (done.status !== 0) throw new Error(`curl failed: ${done.stderr || done.status}`);
  const [head, ...rest] = done.stdout.split(/\r?\n\r?\n/);
  const text = rest.join("\n\n");
  const sessionId = /^mcp-session-id:\s*(\S+)/im.exec(head)?.[1] ?? session;
  const payloads = /text\/event-stream/i.test(head)
    ? text
        .split(/\r?\n/)
        .filter((line) => line.startsWith("data: ") && line.length > 6)
        .map((line) => line.slice(6))
    : [text];
  const messages = payloads
    .map((p) => {
      try {
        return JSON.parse(p);
      } catch {
        return null;
      }
    })
    .filter((m) => m && "id" in m);
  return { sessionId, messages };
}

export class Kanzo {
  constructor(url = kanzoUrl()) {
    this.url = url;
    this.session = null;
    this.next = 1;
  }

  call(method, params) {
    const id = this.next++;
    const { sessionId, messages } = post(
      this.url,
      JSON.stringify({ jsonrpc: "2.0", id, method, params }),
      this.session,
    );
    this.session = sessionId;
    const answer = messages.find((m) => m.id === id);
    if (!answer) throw new Error(`No answer to ${method}`);
    if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
    return answer.result;
  }

  init() {
    this.call("initialize", {
      protocolVersion: "2025-03-26",
      capabilities: {},
      clientInfo: { name: "kantei-dispatch", version: "1" },
    });
    return this;
  }

  /** A tool of the board; the answer is its text. */
  tool(name, args) {
    if (!this.session) this.init();
    const result = this.call("tools/call", { name, arguments: args });
    const text = (result.content ?? [])
      .filter((c) => c.type === "text")
      .map((c) => c.text)
      .join("\n");
    if (result.isError) throw new Error(`${name}: ${text}`);
    return text;
  }
}

// A made-up Kanzo board for the tests of the dispatcher: an MCP endpoint on
// localhost whose state is one JSON file (argv[2]), read and written at each
// call, so the test process can change it. Run by dispatch.test.mjs only.

import { readFileSync, writeFileSync } from "node:fs";

const file = process.argv[2];
const read = () => JSON.parse(readFileSync(file, "utf8"));
const write = (board) => writeFileSync(file, JSON.stringify(board, null, 1));
const stamp = (iso) => iso.slice(0, 16).replace("T", " ");
const num = (id) => Number(id.split("#")[1]);
const waits = (c) => c.waitsOn.map((n) => `#${n}`).join(", ");

const listLine = (c) =>
  `kantei#${c.number} [${c.status}]${c.priority ? ` ${c.priority}` : ""} ${c.title}` +
  `${c.tags.length ? ` {${c.tags.join(", ")}}` : ""}` +
  `${c.waitsOn.length ? ` (waits on ${waits(c)})` : ""}` +
  `${c.comments.length ? ` (${c.comments.length} comment${c.comments.length > 1 ? "s" : ""})` : ""}`;

const taskText = (c) =>
  [
    `kantei#${c.number} ${c.title}${c.tags.length ? ` {${c.tags.join(", ")}}` : ""}`,
    `status: ${c.status}${c.waitsOn.length ? ` (waits on ${waits(c)})` : ""}, ` +
      `priority: ${c.priority ?? ""}${c.human ? ", human: for the user, not for agents" : ""}, ` +
      `created ${stamp(c.created)} UTC, updated ${stamp(c.updated)} UTC`,
    "",
    "## Goal",
    "Something.",
    "",
    ...(c.doneWhen ? ["## Done when", c.doneWhen.trimEnd(), ""] : []),
    `Comments (${c.comments.length}):`,
    ...c.comments.map((k) => `- ${k.author}, ${stamp(k.at)} UTC: ${k.text}`),
  ].join("\n");

const tools = {
  list_tasks(board, { status, filter }) {
    const open = (n) => board.cards.find((c) => c.number === n)?.status !== "done";
    const waiting = /-is:waiting/.test(filter ?? "");
    return board.cards
      .filter((c) => (!status || status === "all" ? true : c.status === status))
      .filter((c) => !c.human)
      .filter((c) => !(waiting && c.waitsOn.some(open)))
      .map(listLine)
      .join("\n");
  },
  get_task(board, { id }) {
    return taskText(board.cards.find((c) => c.number === num(id)));
  },
  update_task(board, { id, status, comment, escalated }) {
    const c = board.cards.find((k) => k.number === num(id));
    if (status) c.status = status;
    if (escalated) c.escalated = true; // a flag: the card stays in its column
    if (comment) c.comments.push({ author: "claude-code", at: board.now, text: comment });
    c.updated = board.now;
    return `Updated ${id}`;
  },
  add_comment(board, { id, body }) {
    const c = board.cards.find((k) => k.number === num(id));
    c.comments.push({ author: "claude-code", at: board.now, text: body });
    return `Comment added to ${id}`;
  },
};

const server = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  fetch: async (req) => {
    const body = await req.json();
    let result = {};
    if (body.method === "initialize") result = { protocolVersion: "2025-03-26", capabilities: {} };
    if (body.method === "tools/call") {
      const board = read();
      if (board.fail) return new Response("gone", { status: 503 });
      board.calls.push(body.params);
      const text = tools[body.params.name](board, body.params.arguments);
      write(board);
      result = { content: [{ type: "text", text }] };
    }
    // Odd ids as SSE, even ids as JSON: the client reads both.
    const json = JSON.stringify({ jsonrpc: "2.0", id: body.id, result });
    return body.id % 2
      ? new Response(`data: \nid: 0\n\ndata: ${json}\n\n`, {
          headers: { "Content-Type": "text/event-stream", "Mcp-Session-Id": "s-1" },
        })
      : new Response(json, { headers: { "Content-Type": "application/json" } });
  },
});
console.log(server.port);

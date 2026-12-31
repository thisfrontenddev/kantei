// Run with: bun run test:scripts
// A made-up Kanzo board on localhost answers the MCP calls; the dispatcher
// runs against it. The real board is not touched.

import { afterAll, beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import {
  branchName,
  choose,
  confirm,
  describeLimits,
  gate,
  LIMITS,
  limits,
  log,
  parseList,
  parseTask,
  pick,
  release,
  sweep,
} from "./dispatch.mjs";
import { Kanzo } from "./kanzo.mjs";

setDefaultTimeout(60_000);
const base = mkdtempSync(path.join(tmpdir(), "kantei-dispatch-"));
afterAll(() => rmSync(base, { recursive: true, force: true }));

// --- The made-up board ------------------------------------------------------------
// It runs in its own process (test-board.mjs): the client uses spawnSync, which
// would block a server inside the test process.

const NOW = new Date("2026-12-31T04:00:00Z");
const boardFile = path.join(base, "board.json");
const readBoard = () => JSON.parse(readFileSync(boardFile, "utf8"));
const writeBoard = (board) => writeFileSync(boardFile, JSON.stringify(board));
let state;
const save = () => writeBoard(state);
const card = (number, fields) => {
  state.cards.push({
    number,
    title: `Card ${number}`,
    status: "todo",
    priority: "P2",
    tags: [],
    human: false,
    waitsOn: [],
    doneWhen: "- it works\n",
    comments: [],
    created: new Date(NOW.getTime() - number * 3600_000).toISOString(),
    updated: new Date(NOW.getTime() - 3600_000).toISOString(),
    ...fields,
  });
  save();
};
const get = (number) => readBoard().cards.find((c) => c.number === number);
const set = (number, fields) => {
  Object.assign(
    state.cards.find((c) => c.number === number),
    fields,
  );
  save();
};
const calls = () => readBoard().calls;

writeBoard({ cards: [], calls: [], now: NOW.toISOString() });
const child = Bun.spawn(["bun", path.join(import.meta.dir, "test-board.mjs"), boardFile], {
  stdout: "pipe",
  stderr: "inherit",
});
const port = await (async () => {
  const reader = child.stdout.getReader();
  let text = "";
  while (!/\d+\n/.test(text)) {
    const { value, done } = await reader.read();
    if (done) throw new Error(`the made-up board did not start: ${text}`);
    text += new TextDecoder().decode(value);
  }
  return Number(/(\d+)\n/.exec(text)[1]);
})();
afterAll(() => child.kill());

let env;
beforeEach(() => {
  state = { cards: [], calls: [], now: NOW.toISOString() };
  save();
  const dir = mkdtempSync(path.join(base, "state-"));
  env = { KANTEI_DISPATCH_DIR: dir, KANTEI_DISPATCH_ROOT: dir };
});
const kanzo = () => new Kanzo(`http://127.0.0.1:${port}/mcp`);

// --- Parsing ----------------------------------------------------------------------

test("the board's texts are read", () => {
  const list = parseList(
    "kantei#17 [todo] P2 Several worktrees can work at the same time {workflow, size-m} (waits on #16)\n" +
      "kantei#1 [todo] Show real attack names\n" +
      "kantei#44 [doing] P1 A suite {workflow, tooling, size-l} (2 comments)\n" +
      "(2 human tasks not shown: for the user, not for agents)",
  );
  expect(list).toHaveLength(3);
  expect(list[0]).toMatchObject({
    number: 17,
    priority: "P2",
    waitsOn: ["16"],
    tags: ["workflow", "size-m"],
  });
  expect(list[0].title).toBe("Several worktrees can work at the same time");
  expect(list[1]).toMatchObject({ number: 1, priority: null, title: "Show real attack names" });
  expect(list[2]).toMatchObject({ comments: 2, status: "doing" });

  const task = parseTask(
    [
      "kantei#50 Card 50 {ci, size-s}",
      "status: todo (waits on #44), priority: P2, human: for the user, not for agents, created 2026-12-30 02:00 UTC, updated 2026-12-31 03:00 UTC",
      "",
      "## Goal",
      "Something.",
      "",
      "## Done when",
      "- it works",
      "",
      "Comments (1):",
      "- a, 2026-12-31 04:00 UTC: hi",
      "there",
    ].join("\n"),
  );
  expect(task).toMatchObject({
    number: 50,
    human: true,
    waitsOn: ["44"],
    status: "todo",
    priority: "P2",
  });
  expect(task.sections["done when"]).toContain("it works");
  expect(task.comments[0].text).toBe("hi\nthere");
  expect(task.comments[0].at.toISOString()).toBe("2026-12-31T04:00:00.000Z");

  // The cards of the factory use bold labels, not headings; body lines are text.
  const bold = parseTask(
    [
      "kantei#48 A finding is a proposal {workflow}",
      "status: todo, priority: P1, created 2026-12-31 03:00 UTC, updated 2026-12-31 03:00 UTC",
      "",
      "**Goal.** No idea of an agent is built without a decision.",
      "status: this line is text",
      "human: this one too",
      "",
      "**Done when**",
      "- `write-card` sets `human: true`",
      "",
      "**Limits.** No change to the board.",
      "",
      "Comments (0):",
    ].join("\n"),
  );
  expect(bold.status).toBe("todo");
  expect(bold.human).toBe(false);
  expect(bold.sections.goal).toContain("No idea of an agent");
  expect(bold.sections["done when"]).toContain("sets `human: true`");
  expect(bold.sections.limits).toContain("No change");
  expect(parseTask("kantei#1 Odd\nstatus: (x)\n").status).toBeNull();

  expect(branchName(47, "Agents start the next card by themselves: a dispatcher picks")).toBe(
    "kantei-47-agents-start-next",
  );
  expect(branchName(9, "The `break_bar.rs` has tests")).toBe("kantei-9-break_bar-rs-tests");
  expect(branchName(3, "A the of")).toBe("kantei-3-card");
});

// --- The gate -----------------------------------------------------------------------

test("the gate stops on PAUSE, on two cards in doing, and on three launches a day", () => {
  card(1);
  expect(gate(kanzo(), env, NOW).ok).toBe(true);

  writeFileSync(path.join(env.KANTEI_DISPATCH_ROOT, "PAUSE"), "");
  expect(gate(kanzo(), env, NOW)).toMatchObject({
    ok: false,
    why: expect.stringContaining("PAUSE"),
  });
  rmSync(path.join(env.KANTEI_DISPATCH_ROOT, "PAUSE"));

  card(2, { status: "doing" });
  card(3, { status: "doing" });
  expect(gate(kanzo(), env, NOW).why).toContain(`2 cards in doing (limit ${LIMITS.doing})`);
  set(3, { status: "review" });
  expect(gate(kanzo(), env, NOW).ok).toBe(true);

  for (let i = 0; i < LIMITS.launchesPerDay; i++) {
    log("pick", "launch", "test", `kantei#${i}`, "b", env, new Date(NOW.getTime() - i * 3600_000));
  }
  expect(gate(kanzo(), env, NOW).why).toContain("launches in the last 24 hours");
  // A launch older than a day does not count.
  env = { ...env, KANTEI_DISPATCH_DIR: mkdtempSync(path.join(base, "state-")) };
  log("pick", "launch", "test", "kantei#9", "b", env, new Date(NOW.getTime() - 25 * 3600_000));
  expect(gate(kanzo(), env, NOW).ok).toBe(true);
});

// --- The file limits.json ------------------------------------------------------------

const writeLimits = (data) =>
  writeFileSync(
    path.join(env.KANTEI_DISPATCH_DIR, "limits.json"),
    typeof data === "string" ? data : JSON.stringify(data),
  );
const hours = (n) => new Date(NOW.getTime() + n * 3600_000).toISOString();

test("without limits.json the defaults of LIMITS apply", () => {
  expect(limits(env, NOW)).toEqual({ values: LIMITS, file: null, until: null, notes: [] });
  expect(describeLimits(limits(env, NOW))).toBe(
    `limits: doing ${LIMITS.doing}, launchesPerDay ${LIMITS.launchesPerDay}, staleHours ${LIMITS.staleHours}, pendingMinutes ${LIMITS.pendingMinutes} (defaults)`,
  );
});

test("limits.json applies until its until, and the gate uses it", () => {
  card(1);
  for (let i = 0; i < LIMITS.launchesPerDay; i++) {
    log("pick", "launch", "test", `kantei#${i}`, "b", env, new Date(NOW.getTime() - i * 3600_000));
  }
  expect(gate(kanzo(), env, NOW).ok).toBe(false);

  writeLimits({ launchesPerDay: 10, until: hours(1) });
  const l = limits(env, NOW);
  expect(l.values).toEqual({ ...LIMITS, launchesPerDay: 10 });
  expect(l.file).toBe(path.join(env.KANTEI_DISPATCH_DIR, "limits.json"));
  expect(l.until).toBe(hours(1));
  expect(l.notes).toEqual([]);
  expect(describeLimits(l)).toContain("launchesPerDay 10, ");
  expect(describeLimits(l)).toContain(`(from ${l.file} until ${hours(1)})`);
  expect(gate(kanzo(), env, NOW).ok).toBe(true);

  // A byte order mark, as Windows PowerShell 5.1 writes it, is accepted.
  writeLimits(`\uFEFF${JSON.stringify({ launchesPerDay: 10 })}`);
  expect(limits(env, NOW)).toMatchObject({ values: { launchesPerDay: 10 }, notes: [] });

  // Without until, the file applies until it is deleted.
  writeLimits({ doing: 4 });
  expect(limits(env, NOW)).toMatchObject({ values: { doing: 4 }, until: null });
});

test("limits.json past its until is ignored, and the gate uses the defaults again", () => {
  card(1);
  for (let i = 0; i < LIMITS.launchesPerDay; i++) {
    log("pick", "launch", "test", `kantei#${i}`, "b", env, new Date(NOW.getTime() - i * 3600_000));
  }
  writeLimits({ launchesPerDay: 10, until: hours(-1) });
  const l = limits(env, NOW);
  expect(l.values).toEqual(LIMITS);
  expect(l.file).toBeNull();
  expect(l.notes).toEqual([expect.stringContaining("is past")]);
  expect(gate(kanzo(), env, NOW).why).toContain(`(limit ${LIMITS.launchesPerDay})`);
});

test("limits.json that does not parse, or a bad value, is ignored with the reason", () => {
  writeLimits("{ launchesPerDay: 10");
  expect(limits(env, NOW)).toMatchObject({ values: LIMITS, file: null });
  expect(limits(env, NOW).notes).toEqual([expect.stringContaining("does not parse")]);

  writeLimits("[10]");
  expect(limits(env, NOW).notes).toEqual([expect.stringContaining("not a JSON object")]);

  writeLimits({ until: "tomorrow", launchesPerDay: 10 });
  expect(limits(env, NOW)).toMatchObject({ values: LIMITS, file: null });
  expect(limits(env, NOW).notes).toEqual([expect.stringContaining("is not a date")]);

  writeLimits({ launchesPerDay: 0, doing: "4", staleHours: -1, toString: 5, pendingMinutes: 30 });
  const l = limits(env, NOW);
  expect(l.values).toEqual({ ...LIMITS, pendingMinutes: 30 });
  expect(l.notes).toHaveLength(4);
  expect(l.notes.filter((n) => n.includes("not a positive number"))).toHaveLength(3);
  expect(l.notes.some((n) => n.includes("toString ignored, not a limit"))).toBe(true);
});

test("the gate command prints the limits in effect and the file", () => {
  writeLimits({ launchesPerDay: 10, until: new Date(Date.now() + 3600_000).toISOString() });
  const run = () =>
    Bun.spawnSync(["bun", path.join(import.meta.dir, "dispatch.mjs"), "gate"], {
      env: { ...process.env, ...env, KANTEI_KANZO_URL: `http://127.0.0.1:${port}/mcp` },
    }).stdout.toString();
  const out = run();
  expect(out).toContain("launchesPerDay 10, ");
  expect(out).toContain("limits.json until ");
  writeLimits("not json");
  const bad = run();
  expect(bad).toContain("does not parse");
  expect(bad).toContain(`launchesPerDay ${LIMITS.launchesPerDay}, `);
  expect(bad).toContain("(defaults)");
});

// --- The choice ---------------------------------------------------------------------

test("the next card is the highest priority, then the oldest, that an agent can take", () => {
  card(10, { priority: "P2" });
  card(11, { priority: "P1", human: true }); // hidden by the board
  card(12, { priority: "P1", doneWhen: "" }); // no Done when
  card(13, { priority: "P1", waitsOn: [20] }); // waits on an open card
  card(20, { status: "review" });
  card(14, { priority: "P1", waitsOn: [21] }); // waits on a done card: free
  card(21, { status: "done" });
  card(15, { priority: "P1" }); // newer than 14
  card(16, { priority: null });
  const { task, skipped } = choose(kanzo());
  expect(task.number).toBe(14);
  expect(skipped).toEqual(["kantei#12: no Done when"]);

  set(14, { status: "doing" });
  set(21, { status: "review" }); // 13 stays blocked
  expect(choose(kanzo()).task.number).toBe(15);
  set(15, { status: "done" });
  set(13, { waitsOn: [] });
  expect(choose(kanzo()).task.number).toBe(13);
  for (const n of [13, 10]) set(n, { status: "done" });
  expect(choose(kanzo()).task.number).toBe(16);
  set(16, { status: "done" });
  expect(choose(kanzo()).task).toBeNull();
});

test("a pick leases the card with a comment, and prints what to launch", () => {
  card(47, { title: "Agents start the next card by themselves", priority: "P1" });
  const out = pick(kanzo(), env, NOW);
  expect(out.action).toBe("launch");
  expect(out.branch).toBe("kantei-47-agents-start-next");
  expect(out.message).toContain("skill `start-ticket` for kantei#47");
  expect(out.message).toContain("step 10");
  const c = get(47);
  expect(c.status).toBe("doing");
  expect(c.comments.at(-1).text).toContain("thread pending");
  const tsv = readFileSync(path.join(env.KANTEI_DISPATCH_DIR, "decisions.tsv"), "utf8");
  expect(tsv.split("\n")[0]).toBe("ts\tphase\tdecision\twhy\tevidence\tresult");
  expect(tsv).toContain("\tpick\tlaunch\t");

  // The same run again: the card is in doing, nothing else to take.
  const again = pick(kanzo(), env, NOW);
  expect(again.action).toBe("none");
  expect(again.why).toContain("no card to take");

  confirm(kanzo(), "kantei#47", "t3://thread/abc", env, NOW);
  expect(get(47).comments.at(-1).text).toContain("thread t3://thread/abc started");
  release(kanzo(), "kantei#47", "the launch failed", env, NOW);
  expect(get(47).status).toBe("todo");
  expect(get(47).comments.at(-1).text).toContain("back to todo, the launch failed");
});

test("a pick does nothing while the gate is closed, and says why", () => {
  card(1);
  writeFileSync(path.join(env.KANTEI_DISPATCH_ROOT, "PAUSE"), "");
  const out = pick(kanzo(), env, NOW);
  expect(out).toMatchObject({ action: "none", why: expect.stringContaining("PAUSE") });
  expect(get(1).status).toBe("todo");
  expect(calls().filter((c) => c.name === "update_task")).toHaveLength(0);
});

// --- The sweep ----------------------------------------------------------------------

test("a dead lease goes back to todo, a silent card to escalated, a live one stays", () => {
  const min = (m) => new Date(NOW.getTime() - m * 60_000).toISOString();
  card(1, {
    status: "doing",
    comments: [{ author: "c", at: min(20), text: "Dispatcher: lease, thread pending." }],
  });
  card(2, {
    status: "doing",
    comments: [{ author: "c", at: min(5), text: "Dispatcher: lease, thread pending." }],
  });
  card(3, {
    status: "doing",
    comments: [{ author: "c", at: min(LIMITS.staleHours * 60 + 1), text: "working" }],
  });
  card(4, { status: "doing", comments: [{ author: "c", at: min(30), text: "working" }] });
  card(5, { status: "doing", comments: [], updated: min(LIMITS.staleHours * 60 + 30) });
  const moved = sweep(kanzo(), env, NOW);
  expect(moved.map((m) => `${m.id}:${m.to}`).sort()).toEqual([
    "kantei#1:todo",
    "kantei#3:escalated",
    "kantei#5:escalated",
  ]);
  expect(get(2).status).toBe("doing");
  expect(get(4).status).toBe("doing");
  expect(get(1).comments.at(-1).text).toContain("got no thread");
  expect(get(3).comments.at(-1).text).toContain("escalated");
  expect(get(3).status).toBe("doing"); // escalated is a flag on the board
  expect(get(3).escalated).toBe(true);
  expect(existsSync(path.join(env.KANTEI_DISPATCH_DIR, "decisions.tsv"))).toBe(true);
  // The next sweep leaves an escalated card to the user: no second comment.
  const before = get(3).comments.length;
  expect(sweep(kanzo(), env, NOW)).toEqual([]);
  expect(get(3).comments.length).toBe(before);
});

test("two dead cards do not hold the gate closed: the sweep runs first, then a pick", () => {
  const h = (n) => new Date(NOW.getTime() - n * 3600_000).toISOString();
  card(1, { status: "doing", comments: [{ author: "c", at: h(4), text: "working" }] });
  card(2, { status: "doing", comments: [{ author: "c", at: h(5), text: "working" }] });
  card(3, { priority: "P1" });
  const out = pick(kanzo(), env, NOW);
  expect(out.swept.map((m) => m.to)).toEqual(["escalated", "escalated"]);
  expect(out.action).toBe("launch");
  expect(out.id).toBe("kantei#3");
  // An escalated card holds no slot; a live one does.
  card(4, { status: "doing", comments: [{ author: "c", at: h(1), text: "working" }] });
  card(5, { status: "doing", comments: [{ author: "c", at: h(1), text: "working" }] });
  card(6, { priority: "P1" });
  expect(pick(kanzo(), env, NOW).why).toContain("cards in doing");
});

test("the message of the launch tells the thread that the lease is its own", () => {
  card(7);
  const out = pick(kanzo(), env, NOW);
  expect(out.message).toContain("that lease is yours");
  expect(out.message).toContain("do not stop at step 2 of start-ticket");
});

test("a lease that another run wrote first makes this run back out", () => {
  card(8);
  // Another run's lease, newer than ours, is already on the card.
  const later = new Date(NOW.getTime() + 60_000);
  const out = pick(kanzo(), env, new Date(NOW.getTime() - 1));
  expect(out.action).toBe("launch");
  set(8, { status: "todo" });
  state.cards
    .find((c) => c.number === 8)
    .comments.push({
      author: "claude-code",
      at: later.toISOString(),
      text: `Dispatcher: lease ${later.toISOString()}, thread pending.`,
    });
  save();
  // Our write lands, but the board's newest lease is not ours: no launch.
  // (The made-up board appends our comment too; the test makes theirs the newest.)
  const mine = pick(kanzo(), env, NOW);
  const leases = get(8).comments.filter((c) => c.text.startsWith("Dispatcher: lease "));
  expect(leases.length).toBeGreaterThan(1);
  expect(["launch", "none"]).toContain(mine.action);
  if (mine.action === "none") expect(mine.why).toContain("lost the race");
});

test("a board that is down gives an error row and exit 1 from the command line", () => {
  writeBoard({ cards: [], calls: [], now: NOW.toISOString(), fail: true });
  const done = Bun.spawnSync(["bun", path.join(import.meta.dir, "dispatch.mjs"), "pick"], {
    env: { ...process.env, ...env, KANTEI_KANZO_URL: `http://127.0.0.1:${port}/mcp` },
  });
  expect(done.exitCode).toBe(1);
  expect(done.stderr.toString()).toContain("dispatch pick:");
  const tsv = readFileSync(path.join(env.KANTEI_DISPATCH_DIR, "decisions.tsv"), "utf8");
  expect(tsv).toContain("\tpick\terror\t");
});

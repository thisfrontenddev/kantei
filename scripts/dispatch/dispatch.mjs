// The dispatcher of the board: picks the next card, leases it, and prints
// what to launch. The agent of the skill `dispatch` runs it, then launches
// the thread. Every limit is in this file, not in prose.
//
//   bun scripts/dispatch/dispatch.mjs gate              exit 0 = a run may start
//   bun scripts/dispatch/dispatch.mjs sweep             stale leases to escalated or todo
//   bun scripts/dispatch/dispatch.mjs pick              gate, sweep, lease one card; JSON on stdout
//   bun scripts/dispatch/dispatch.mjs confirm <id> <thread link>
//   bun scripts/dispatch/dispatch.mjs release <id> <why>
//
// State outside the repository: %LOCALAPPDATA%\kantei-dispatch\decisions.tsv
// (KANTEI_DISPATCH_DIR). A file PAUSE at the root of the checkout stops it.
// A file limits.json in the same folder changes LIMITS until its `until`.

import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { Kanzo, PROJECT } from "./kanzo.mjs";

export const LIMITS = {
  doing: 2, // cards in doing at the same time
  launchesPerDay: 3, // launches in a rolling 24 hours
  staleHours: 3, // a doing card with no comment for this long is dead
  pendingMinutes: 15, // a lease whose thread never came is released after this
};

const PRIORITY = { P0: 0, P1: 1, P2: 2, P3: 3 };
const STOP_WORDS = new Set(
  "a an the is are of in on to by and for with its every has have one no not when it as at from that this so their".split(
    " ",
  ),
);

// --- Parsing the board's texts ------------------------------------------------

/** One line of `list_tasks`: `kantei#17 [todo] P2 Title {tags} (waits on #16) (2 comments)`. */
export function parseList(text) {
  const cards = [];
  for (const line of text.split(/\r?\n/)) {
    const m = /^(\w+#(\d+)) \[(\w+)\] (?:(P\d) )?(.*)$/.exec(line);
    if (!m) continue;
    let rest = m[5];
    const comments = /\((\d+) comments?\)$/.exec(rest);
    if (comments) rest = rest.slice(0, comments.index).trim();
    const waits = /\(waits on ([^)]*)\)$/.exec(rest);
    if (waits) rest = rest.slice(0, waits.index).trim();
    const tags = /\{([^}]*)\}$/.exec(rest);
    if (tags) rest = rest.slice(0, tags.index).trim();
    cards.push({
      id: m[1],
      number: Number(m[2]),
      status: m[3],
      priority: m[4] ?? null,
      title: rest,
      tags: tags ? tags[1].split(/,\s*/).filter(Boolean) : [],
      waitsOn: waits ? waits[1].split(/,\s*/).map((w) => w.replace(/^#/, "")) : [],
      comments: comments ? Number(comments[1]) : 0,
    });
  }
  return cards;
}

/** The text of `get_task`: head lines, `## Sections`, `Comments (n):`. */
export function parseTask(text) {
  const lines = text.split(/\r?\n/);
  const head = /^(\w+#(\d+)) (.*?)(?: \{([^}]*)\})?$/.exec(lines[0] ?? "");
  const task = {
    id: head?.[1],
    number: head ? Number(head[2]) : null,
    title: head?.[3] ?? "",
    tags: head?.[4] ? head[4].split(/,\s*/) : [],
    status: null,
    priority: null,
    human: false,
    waitsOn: [],
    created: null,
    updated: null,
    url: null,
    sections: {},
    comments: [],
  };
  let section = null;
  let inComments = false;
  for (const line of lines.slice(1)) {
    // The head fields come before the first section; a body line that starts
    // with `status:` or `human:` is text.
    if (!inComments && section === null && /^status: /.test(line)) {
      task.status = /^status: (\w+)/.exec(line)?.[1] ?? null;
      task.priority = /priority: (P\d)/.exec(line)?.[1] ?? null;
      const waits = /\(waits on ([^)]*)\)/.exec(line);
      if (waits) task.waitsOn = waits[1].split(/,\s*/).map((w) => w.replace(/^#/, ""));
      task.created = /created (\d{4}-\d\d-\d\d \d\d:\d\d) UTC/.exec(line)?.[1] ?? null;
      task.updated = /updated (\d{4}-\d\d-\d\d \d\d:\d\d) UTC/.exec(line)?.[1] ?? null;
      if (/human: /.test(line)) task.human = true;
      continue;
    }
    if (!inComments && section === null && /^human: /.test(line)) {
      task.human = true;
      continue;
    }
    if (!inComments && section === null && /^url: /.test(line)) {
      task.url = line.slice(5).trim();
      continue;
    }
    if (/^Comments \(\d+\):/.test(line)) {
      inComments = true;
      continue;
    }
    if (inComments) {
      const c = /^- ([^,]+), (\d{4}-\d\d-\d\d \d\d:\d\d) UTC: (.*)$/.exec(line);
      if (c) task.comments.push({ author: c[1], at: utc(c[2]), text: c[3] });
      else if (task.comments.length > 0) task.comments.at(-1).text += `\n${line}`;
      continue;
    }
    // `## Done when`, or a bold label at the start of a line: `**Done when**`,
    // `**Goal.** text` (the cards of the factory use the bold form).
    const h = /^#{1,3} (.*)$/.exec(line) ?? /^\*\*([^*]+?)[.:]?\*\*:?\s*(.*)$/.exec(line);
    if (h) {
      section = h[1].trim().toLowerCase();
      task.sections[section] = h[2] ? `${h[2]}\n` : "";
      continue;
    }
    if (section) task.sections[section] += `${line}\n`;
  }
  return task;
}

const utc = (text) => new Date(`${text.replace(" ", "T")}:00Z`);

/** `kantei-<n>-<two or three words>` from the title. */
export function branchName(number, title) {
  const words = title
    .toLowerCase()
    .replace(/[`'".,:;()!?]/g, " ")
    .split(/\s+/)
    .filter((w) => /^[a-z0-9_-]+$/.test(w) && !STOP_WORDS.has(w));
  const picked = (words.length > 0 ? words : ["card"]).slice(0, 3);
  return `kantei-${number}-${picked.join("-").replace(/-+/g, "-")}`;
}

// --- State outside the repository ---------------------------------------------

export function stateDir(env = process.env) {
  const dir =
    env.KANTEI_DISPATCH_DIR ??
    path.join(env.LOCALAPPDATA ?? path.join(env.HOME ?? ".", ".local"), "kantei-dispatch");
  mkdirSync(dir, { recursive: true });
  return dir;
}

/**
 * The limits in effect: `LIMITS`, with the values of `limits.json` in the state
 * folder while its optional `until` (ISO 8601) is in the future. A file that
 * does not parse, or a value that is not a positive number, is ignored; each
 * reason is in `notes`.
 */
export function limits(env = process.env, now = new Date()) {
  const file = path.join(stateDir(env), "limits.json");
  const result = { values: { ...LIMITS }, file: null, until: null, notes: [] };
  if (!existsSync(file)) return result;
  let data;
  try {
    // Windows PowerShell 5.1 writes UTF-8 with a byte order mark.
    data = JSON.parse(readFileSync(file, "utf8").replace(/^\uFEFF/, ""));
  } catch (error) {
    result.notes.push(`${file} ignored: it does not parse (${error.message})`);
    return result;
  }
  if (data === null || typeof data !== "object" || Array.isArray(data)) {
    result.notes.push(`${file} ignored: it is not a JSON object`);
    return result;
  }
  if (data.until !== undefined) {
    const until = typeof data.until === "string" ? Date.parse(data.until) : Number.NaN;
    if (Number.isNaN(until)) {
      result.notes.push(`${file} ignored: until ${JSON.stringify(data.until)} is not a date`);
      return result;
    }
    if (until <= now.getTime()) {
      result.notes.push(`${file} ignored: until ${data.until} is past`);
      return result;
    }
    result.until = data.until;
  }
  for (const [key, value] of Object.entries(data)) {
    if (key === "until") continue;
    if (!Object.hasOwn(LIMITS, key)) {
      result.notes.push(`${file}: key ${key} ignored, not a limit`);
    } else if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
      result.notes.push(`${file}: ${key} ${JSON.stringify(value)} ignored, not a positive number`);
    } else {
      result.values[key] = value;
      result.file = file;
    }
  }
  return result;
}

/** One line: the limits in effect, and the file when it applies. */
export function describeLimits(l) {
  const values = Object.entries(l.values)
    .map(([k, v]) => `${k} ${v}`)
    .join(", ");
  const source = l.file ? ` (from ${l.file}${l.until ? ` until ${l.until}` : ""})` : " (defaults)";
  return `limits: ${values}${source}`;
}

export function log(phase, decision, why, evidence, result, env = process.env, now = new Date()) {
  const file = path.join(stateDir(env), "decisions.tsv");
  if (!existsSync(file)) appendFileSync(file, "ts\tphase\tdecision\twhy\tevidence\tresult\n");
  const cell = (v) =>
    String(v ?? "")
      .replace(/[\t\r\n]+/g, " ")
      .replace(/^([=+\-@])/, "'$1");
  appendFileSync(
    file,
    `${[now.toISOString(), phase, decision, why, evidence, result].map(cell).join("\t")}\n`,
  );
}

/** Launches in the last 24 hours, from the log. */
export function recentLaunches(env = process.env, now = new Date()) {
  const file = path.join(stateDir(env), "decisions.tsv");
  if (!existsSync(file)) return 0;
  const since = now.getTime() - 24 * 3600 * 1000;
  return readFileSync(file, "utf8")
    .split(/\r?\n/)
    .filter((line) => {
      const [ts, phase, decision] = line.split("\t");
      return phase === "pick" && decision === "launch" && Date.parse(ts) >= since;
    }).length;
}

export function pauseFile(env = process.env, cwd = process.cwd()) {
  if (env.KANTEI_DISPATCH_ROOT) return path.join(env.KANTEI_DISPATCH_ROOT, "PAUSE");
  // The common git dir is `<main checkout>/.git` from every worktree.
  const common = spawnSync("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], {
    cwd,
    encoding: "utf8",
  });
  if (common.status === 0 && common.stdout.trim()) {
    return path.join(path.dirname(common.stdout.trim()), "PAUSE");
  }
  const top = spawnSync("git", ["rev-parse", "--show-toplevel"], { cwd, encoding: "utf8" });
  return path.join(top.status === 0 ? top.stdout.trim() : cwd, "PAUSE");
}

// --- The decisions ------------------------------------------------------------

const ESCALATED = /^Dispatcher: escalated/;

/** The cards in doing, each with its task and whether the dispatcher already escalated it. */
function doingCards(k) {
  return parseList(k.tool("list_tasks", { project: PROJECT, status: "doing" }))
    .filter((c) => c.status === "doing")
    .map((card) => {
      const task = parseTask(k.tool("get_task", { id: card.id }));
      const last = task.comments.at(-1) ?? null;
      return { ...card, task, last, escalated: last ? ESCALATED.test(last.text) : false };
    });
}

/** Whether a run may start. Each reason is one of the limits above. */
export function gate(k, env = process.env, now = new Date()) {
  const max = limits(env, now).values;
  const pause = pauseFile(env);
  if (existsSync(pause)) return { ok: false, why: `PAUSE exists at ${pause}` };
  const launches = recentLaunches(env, now);
  if (launches >= max.launchesPerDay) {
    return {
      ok: false,
      why: `${launches} launches in the last 24 hours (limit ${max.launchesPerDay})`,
    };
  }
  // A card the dispatcher escalated waits for the user; its thread is dead and holds no slot.
  const doing = doingCards(k).filter((c) => !c.escalated);
  if (doing.length >= max.doing) {
    return {
      ok: false,
      why: `${doing.length} cards in doing (limit ${max.doing}): ${doing.map((c) => c.id).join(", ")}`,
    };
  }
  return { ok: true, why: `${doing.length} in doing, ${launches} launches today` };
}

/** Dead leases: a pending lease past its minutes goes back to todo, a silent card to escalated. */
export function sweep(k, env = process.env, now = new Date()) {
  const max = limits(env, now).values;
  const moved = [];
  for (const card of doingCards(k)) {
    if (card.escalated) continue; // already with the user
    const { task, last } = card;
    const lastAt = last?.at ?? (task.updated ? utc(task.updated) : null);
    if (!lastAt) continue;
    const ageMin = (now.getTime() - lastAt.getTime()) / 60000;
    if (last && /thread pending/.test(last.text) && ageMin > max.pendingMinutes) {
      const why = `the lease of ${Math.round(ageMin)} min ago got no thread`;
      k.tool("update_task", {
        id: card.id,
        status: "todo",
        comment: `Dispatcher: back to todo, ${why}. The next run can take it again.`,
      });
      log("sweep", "release", why, card.id, "todo", env, now);
      moved.push({ id: card.id, to: "todo", why });
    } else if (ageMin > max.staleHours * 60) {
      const why = `no comment for ${Math.round(ageMin / 60)} h (limit ${max.staleHours} h)`;
      k.tool("update_task", {
        id: card.id,
        escalated: true,
        comment: `Dispatcher: escalated, ${why}. The thread may be dead; the worktree is kept. The user decides: todo again, or done.`,
      });
      log("sweep", "escalate", why, card.id, "escalated", env, now);
      moved.push({ id: card.id, to: "escalated", why });
    }
  }
  return moved;
}

/** The next card, or null with the reason: todo, not human, waits on nothing open, has a Done when. */
export function choose(k) {
  const todo = parseList(
    k.tool("list_tasks", { project: PROJECT, status: "todo", filter: "-is:waiting" }),
  )
    .filter((c) => c.status === "todo")
    .sort(
      (a, b) => (PRIORITY[a.priority] ?? 9) - (PRIORITY[b.priority] ?? 9) || a.number - b.number,
    );
  const skipped = [];
  for (const card of todo) {
    const task = parseTask(k.tool("get_task", { id: card.id }));
    if (task.human) {
      skipped.push(`${card.id}: human`);
      continue;
    }
    if (!task.sections["done when"]?.trim()) {
      skipped.push(`${card.id}: no Done when`);
      continue;
    }
    const open = task.waitsOn.filter((n) => {
      const status = parseTask(k.tool("get_task", { id: `${PROJECT}#${n}` })).status;
      return status !== "done";
    });
    if (open.length > 0) {
      skipped.push(`${card.id}: waits on #${open.join(", #")}`);
      continue;
    }
    return { task, skipped };
  }
  return { task: null, skipped };
}

export function pick(k, env = process.env, now = new Date()) {
  const pause = pauseFile(env);
  if (existsSync(pause)) {
    const why = `PAUSE exists at ${pause}`;
    log("pick", "none", why, "gate", "no run", env, now);
    return { action: "none", why };
  }
  // Dead leases first: two dead cards must not hold the gate closed for ever.
  const swept = sweep(k, env, now);
  const g = gate(k, env, now);
  if (!g.ok) {
    log("pick", "none", g.why, "gate", "no run", env, now);
    return { action: "none", why: g.why, swept };
  }
  const { task, skipped } = choose(k);
  if (!task) {
    const why = `no card to take${skipped.length > 0 ? ` (${skipped.join("; ")})` : ""}`;
    log("pick", "none", why, "todo", "no run", env, now);
    return { action: "none", why, swept };
  }
  const branch = branchName(task.number, task.title);
  const lease = `Dispatcher: lease ${now.toISOString()}, thread pending. Branch \`${branch}\`, worktree from origin/main.`;
  k.tool("update_task", { id: task.id, status: "doing", comment: lease });
  // Two runs at the same time: the newest lease comment wins; the other run backs out.
  const after = parseTask(k.tool("get_task", { id: task.id }));
  const leases = after.comments.filter((c) => /^Dispatcher: lease /.test(c.text));
  if (leases.length > 0 && !leases.at(-1).text.includes(now.toISOString())) {
    const why = `lost the race for ${task.id}: another run leased it`;
    log("pick", "none", why, task.id, "no run", env, now);
    return { action: "none", why, swept };
  }
  log("pick", "launch", `priority ${task.priority ?? "none"}, oldest`, task.id, branch, env, now);
  return {
    action: "launch",
    id: task.id,
    number: task.number,
    title: task.title,
    branch,
    threadTitle: `${task.id} ${task.title}`.slice(0, 120),
    message:
      `Card ${task.id}: ${task.title}. Run the skill \`start-ticket\` for ${task.id}, do the work of the card, ` +
      "then the skill `finish-ticket`. The dispatcher already moved the card to doing with its lease comment: " +
      "that lease is yours, not another thread's, so do not stop at step 2 of start-ticket; add your own comment " +
      "that names this thread and the worktree. This thread is unattended: ask the user nothing. When blocked, " +
      "set the card to escalated with what you need, and stop. Merge only as `finish-ticket` step 10 says.",
    skipped,
    swept,
  };
}

export function confirm(k, id, link, env = process.env, now = new Date()) {
  const body = `Dispatcher: thread ${link} started ${now.toISOString()}.`;
  try {
    k.tool("add_comment", { id, body });
  } catch {
    k.tool("add_comment", { id, body }); // one more try; a second failure is the caller's
  }
  log("confirm", "started", "thread launched", id, link, env, now);
}

export function release(k, id, why, env = process.env, now = new Date()) {
  k.tool("update_task", { id, status: "todo", comment: `Dispatcher: back to todo, ${why}.` });
  log("release", "todo", why, id, "todo", env, now);
}

// --- Command line ---------------------------------------------------------------

if (import.meta.main) {
  const [verb, ...args] = process.argv.slice(2);
  const out = (v) => console.log(JSON.stringify(v, null, 2));
  try {
    const k = new Kanzo();
    run(k, verb, args, out);
  } catch (error) {
    // The run happened and failed: one row says so, and the caller sees exit 1.
    const message = error?.message ?? String(error);
    log(verb ?? "none", "error", message, args[0] ?? "", "exit 1");
    console.error(`dispatch ${verb}: ${message}`);
    process.exit(1);
  }
}

function run(k, verb, args, out) {
  switch (verb) {
    case "gate": {
      const l = limits();
      for (const note of l.notes) console.log(note);
      console.log(describeLimits(l));
      const g = gate(k);
      console.log(g.ok ? `go: ${g.why}` : `no run: ${g.why}`);
      process.exit(g.ok ? 0 : 1);
      break;
    }
    case "sweep":
      out(sweep(k));
      break;
    case "pick":
      out(pick(k));
      break;
    case "confirm":
      confirm(k, args[0], args[1]);
      console.log(`confirmed ${args[0]}`);
      break;
    case "release":
      release(k, args[0], args.slice(1).join(" ") || "the launch failed");
      console.log(`released ${args[0]}`);
      break;
    default:
      console.error(
        "usage: dispatch.mjs gate | sweep | pick | confirm <id> <link> | release <id> <why>",
      );
      process.exit(2);
  }
}

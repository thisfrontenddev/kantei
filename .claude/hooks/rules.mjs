// What the guard refuses, and why. `check` takes a tool call as Claude Code
// describes it and answers with the reason to refuse it, or null.
//
// These rules catch mistakes, not every possible command: a script file, a
// program's own code or an unusual spelling gets past them. When in doubt
// they let a command through.

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { expand, split } from "./shell.mjs";

const BROAD_SEARCH =
  "This searches or lists a large part of repos/ (4 GB of game data). Ask " +
  '`cargo run -q -p nte-cli -- tables --find "<words>"`, `--describe <table> [--row <id>]` ' +
  'or `--text "<words>"` first. When those cannot answer, open one known file; ' +
  "repos/CLAUDE.md is the map. ";
const BROAD_INSIDE = `${BROAD_SEARCH}`.trim();
const BROAD_ROOT =
  `${BROAD_SEARCH}To search the project's own code, use the Grep tool or rg (they skip ` +
  "repos/), or name the folders: apps, crates, scripts.";

const COPY =
  "Use the copy in data/test/ (scripts/refresh-test-data.ps1 makes it; " +
  "with -Captures 2 also the newest captures), " +
  "for example `nte --data-dir data/test log`.";
const INSTALLED_DATA =
  "This touches the installed Kantei's own data (database, captures, videos). " +
  `Only its app.log may be read. ${COPY}`;
const DEFAULT_FOLDER =
  "Without a data folder this opens the installed Kantei's database, and a newer build " +
  `upgrades it so that the installed app refuses it. ${COPY} KANTEI_DATA_DIR works too; scripts/start-test-app.ps1 opens the app on it.`;

const DATA_FOLDER = /\/appdata\/roaming\/dev\.(kantei|ntecompanion)\.desktop(\/|$)/;
const DATA_FILE = /dev\.(kantei|ntecompanion)\.desktop[\\/]+(?!app\.log(?![\w.-]))[\w*]/i;
const DATA_NAME = /^\.?$|sqlite|captures|recordings|backup-before|names\.json|app-errors|\*/i;
const DATA_IN_CODE =
  /(%APPDATA%[\\/]+)?dev\.(?:kantei|ntecompanion)\.desktop["'\s,\\/)]+(?:companion\.sqlite|captures|recordings|backup-before)/gi;

/** Commands that may name the installed data: they show names, not contents. */
const HARMLESS = new Set(
  (
    "ls dir gci get-childitem get-item gi test-path stat du cd chdir pushd popd set-location sl " +
    "echo printf write-output write-host git gh [ [[ test cygpath basename dirname resolve-path " +
    "split-path get-filehash sha256sum md5sum"
  ).split(" "),
);
const INTERPRETERS = /^(python[\d.]*|py|node|bun|deno|ruby|perl|sqlite3)$/;
const READERS = new Set(
  "cat head tail less more bat nl jq sed awk strings sort get-content gc type".split(" "),
);
const LISTS = /^(ls|dir|gci|get-childitem|gi|get-item|find)$/;
// Commands that open the files they are given.
const OPENS_FILES = new Set(
  (
    "cat head tail less more bat nl jq sed awk strings get-content gc type " +
    "grep egrep fgrep rg select-string sls cp copy copy-item cpi mv move move-item mi " +
    "rm del remove-item ri sqlite3 python python3 node bun nte cargo"
  ).split(" "),
);
// PowerShell hands these the files of a listing; Bash only pipes the names.
const TAKES_FILES =
  /^(get-content|gc|cat|type|select-string|sls|(copy|move|remove)-item|copy|cp|cpi|move|mv|mi|rm|del|ri)$/;
const WRAPPERS = new Set(
  "if then do else elif while until ! time sudo command env nohup exec builtin".split(" "),
);

const NEVER_COMMITTED =
  /\.(sqlite3?|db|db3)([-.][\w.-]+)?$|\.(pcap|pcapng|mkv|mp4|webm|mov|avi|log)$|^(data|exports)\//i;
const TEST_CAPTURE = /^crates\/.*\/fixtures\/[^/]+\.pcap$/i;

const DATA_TOOLS = new Set(["Read", "Edit", "Write", "NotebookEdit", "Grep"]);

export function check(input, env = process.env) {
  const tool = input.tool_name;
  const args = input.tool_input ?? {};
  const context = new Context(input.cwd ?? process.cwd(), env, tool === "PowerShell");
  if (tool === "Bash" || tool === "PowerShell") {
    return context.command(String(args.command ?? ""), tool === "PowerShell");
  }
  const target = context.resolve(args.file_path ?? args.notebook_path ?? args.path ?? ".");
  if (DATA_TOOLS.has(tool) && isInstalledData(target)) {
    if (!(tool === "Read" || tool === "Grep") || !target.endsWith(".desktop/app.log")) {
      return INSTALLED_DATA;
    }
  }
  if (tool === "Grep") {
    if (inRepos(target) && !isFile(target)) return BROAD_INSIDE;
    if (namesRepos(args.glob)) return BROAD_INSIDE;
  }
  if (tool === "Glob") {
    const pattern = String(args.pattern ?? "").replaceAll("\\", "/");
    const fixed = pattern.split("/").slice(0, firstWildcard(pattern)).join("/");
    const from = context.resolve(fixed || ".", target);
    const open = pattern.split("/").slice(firstWildcard(pattern));
    if (inRepos(from) && (open.includes("**") || open.length > 1)) return BROAD_INSIDE;
    if (holdsRepos(from, context.project) && open[0] === "**" && isBroad(pattern)) {
      return BROAD_ROOT;
    }
  }
  return null;
}

/** One tool call: the folder it is in and the variables it has set. */
class Context {
  constructor(cwd, env, powershell) {
    this.powershell = powershell;
    this.env = new Map(Object.entries(env).map(([name, value]) => [name.toLowerCase(), value]));
    // Bash exports `_`; `$_` in a command is something else, not known here.
    this.env.delete("_");
    this.cwd = this.resolve(cwd, "c:/");
    this.previous = this.cwd;
    this.project = this.resolve(this.env.get("claude_project_dir") ?? cwd);
    this.added = [];
    this.lints = false;
    // The protected folder whose listing the current pipe carries, if any,
    // and the one that a surrounding loop or block works through.
    this.pipe = null;
    this.outer = null;
    this.blocks = [];
    this.last = "";
  }

  /** A path as one full, lower-case spelling with forward slashes. */
  resolve(text, from = this.cwd) {
    if (from === null && !/^([a-z]:|[\\/~])/i.test(text)) return null;
    const home = this.env.get("userprofile") ?? this.env.get("home") ?? homedir();
    const native = String(text)
      .replace(/^~(?=[\\/]|$)/, () => home)
      .replace(/^\/([a-z])(?=\/|$)/i, "$1:/");
    return path.win32
      .resolve(from ?? "c:/", native)
      .replaceAll("\\", "/")
      .toLowerCase()
      .replace(/(?<!:)\/$/, "");
  }

  command(text, powershell) {
    const scopes = [];
    for (const part of split(text, powershell)) {
      if (part.scope === "open") scopes.push([this.cwd, this.pipe]);
      else if (part.scope === "close") [this.cwd, this.pipe] = scopes.pop() ?? [this.cwd, null];
      else if (part.scope === "{") this.openBlock();
      else if (part.scope === "}") this.closeBlock();
      else {
        if (!powershell && part.words[0] === "done") this.closeBlock();
        if (!part.piped) this.pipe = this.outer;
        const reason = this.part(part, powershell);
        if (reason) return reason;
        if (!powershell && /^(while|until|for)$/.test(part.words[0] ?? "")) this.openBlock();
      }
    }
    return null;
  }

  openBlock() {
    // ForEach-Object prints something of its own; Where-Object passes the
    // files on.
    const prints = /^(%|foreach|foreach-object)$/.test(this.last);
    this.blocks.push({ outer: this.outer, prints });
    this.outer = this.pipe;
  }

  closeBlock() {
    const block = this.blocks.pop();
    this.pipe = this.outer && block?.prints ? { ...this.outer, text: true } : this.outer;
    this.outer = block?.outer ?? null;
  }

  part(part, powershell) {
    const fill = (word) => expand(word, (name) => this.env.get(name.toLowerCase()));
    const raw = [...part.words];
    const own = new Map();
    let exported = false;
    let fromList = false;

    if (powershell) {
      const variable = /^\$(?:env:)?(\w+)(?:=(.*))?$/is.exec(raw[0] ?? "");
      if (variable && (variable[2] !== undefined || raw[1] === "=")) {
        const value = raw.slice(variable[2] === undefined ? 2 : 1);
        if (variable[2]) value.unshift(variable[2]);
        if (value.length === 1) {
          this.env.set(variable[1].toLowerCase(), fill(value[0]));
          return null;
        }
        raw.splice(0, raw.length, ...value);
      }
    }
    while (raw.length > 0) {
      const assignment = powershell ? null : /^(\w+)=(.*)$/s.exec(raw[0]);
      if (assignment) own.set(assignment[1].toLowerCase(), fill(assignment[2]));
      else if (raw[0] === "export") exported = true;
      else if (raw[0] === "timeout") while (/^-|^\d/.test(raw[1] ?? "")) raw.splice(1, 1);
      else if (raw[0] === "xargs") {
        fromList = true;
        while (/^-/.test(raw[1] ?? "")) raw.splice(1, /^-[IdnPLsE]$/.test(raw[1]) ? 2 : 1);
      } else if (!WRAPPERS.has(raw[0])) break;
      raw.shift();
    }
    if (raw.length === 0 || exported) {
      for (const [name, value] of own) this.env.set(name, value);
    }

    const words = raw.map(fill);
    for (const target of part.redirects.map(fill)) {
      if (this.opensInstalled(target)) return INSTALLED_DATA;
    }
    if (words.length === 0) return null;
    const name = programName(words[0]);
    const args = words.slice(1);
    this.last = name;

    const opened = this.listed(name, args, part.piped, powershell, fromList);
    if (opened) return opened;

    const inner = nestedCommand(name, args);
    if (inner) return this.command(inner.text, inner.powershell);

    if (/^(cd|chdir|pushd|set-location|sl)$/.test(name)) {
      const target = args.find((word) => !/^-\w/.test(word)) ?? "~";
      const next = target === "-" ? this.previous : this.resolve(target);
      this.previous = this.cwd;
      // A folder only the shell knows: relative paths cannot be judged.
      this.cwd = target.includes("$") ? null : next;
      return null;
    }

    const dataFolder = own.get("kantei_data_dir") ?? this.env.get("kantei_data_dir");
    return (
      this.installedData(name, words, part) ??
      this.defaultFolder(name, words, dataFolder) ??
      this.search(name, args, part.piped) ??
      this.git(name, args) ??
      this.noteLint(words)
    );
  }

  // --- Listings piped into a command that opens the files ----------------

  /** A listing alone is fine; opening every file of it is not. */
  listed(name, args, piped, powershell, fromList) {
    if (this.pipe) {
      const { reason, text } = this.pipe;
      if (fromList && !HARMLESS.has(name) && name !== "wc") return reason;
      if (piped && powershell && TAKES_FILES.test(name)) {
        // Select-String on printed names searches the names.
        if (!(text && /^(select-string|sls)$/.test(name))) return reason;
      }
      if (!piped && OPENS_FILES.has(name) && args.some((word) => word.includes("$"))) {
        return reason;
      }
      if (/^out-string$/.test(name) || args.some((word) => /^-expand/i.test(word))) {
        this.pipe = { reason, text: true };
      }
    }
    if (!LISTS.test(name)) return null;
    const reason = this.protectedFolder(name, args);
    if (!reason) return null;
    if (name === "find") {
      const run = args.findIndex((word) => /^-(exec|execdir|ok)$/.test(word));
      if (run >= 0 && OPENS_FILES.has(programName(args[run + 1] ?? ""))) return reason;
    }
    this.pipe = { reason, text: args.some((word) => /^-name$/i.test(word)) };
    return null;
  }

  protectedFolder(name, args) {
    if (args.some((word) => /(^|[\\/])app\.log$/i.test(word))) return null;
    const first = args.findIndex((word) => /^[-(!]/.test(word));
    const paths =
      name === "find" && first >= 0
        ? args.slice(0, first)
        : args.filter((word) => !/^-/.test(word)).flatMap((word) => word.split(","));
    for (const text of paths.length > 0 ? paths : ["."]) {
      const target = this.resolve(text);
      if (isInstalledData(target) || this.opensInstalled(text)) return INSTALLED_DATA;
      const folder = target?.replace(/\/[^/]*[*?].*$/, "") ?? null;
      if (inRepos(folder) && (folder !== target || !isFile(target))) return BROAD_INSIDE;
    }
    return null;
  }

  // --- The installed app's data -------------------------------------------

  opensInstalled(word) {
    const texts = [word, ...word.split(",")].map((text) =>
      text.replace(/^--?[\w-]+[=:]/, "").replace(/^file:(\/\/)?(\/(?=[a-z]:))?/i, ""),
    );
    return texts.some((text) => {
      if (!/\s/.test(text) && DATA_FILE.test(text)) return true;
      const relative = !/^([a-z]:|[\\/~])/i.test(text);
      if (relative && !DATA_NAME.test(text)) return false;
      const target = this.resolve(text);
      return isInstalledData(target) && !target.endsWith(".desktop/app.log");
    });
  }

  installedData(name, words, part) {
    if (HARMLESS.has(name)) return null;
    if (name === "find" && !words.some((word) => /^-(exec|ok|delete)/.test(word))) return null;
    let checked = words;
    // The words to look for are not a path.
    if (/^([ef]?grep|rg|ag|ack|sls|select-string|findstr|sed|awk)$/.test(name)) {
      const pattern = words.findIndex((word, at) => at > 0 && !/^[-/]\w/.test(word));
      checked = words.filter((_, at) => at !== pattern);
    }
    if (checked.some((word) => this.opensInstalled(word))) return INSTALLED_DATA;
    if (INTERPRETERS.test(name)) {
      const code = `${words.join(" ")}\n${part.heredoc}`;
      // "%APPDATA%\..." in code is a text about the folder, not a way in.
      for (const found of code.matchAll(DATA_IN_CODE)) if (!found[1]) return INSTALLED_DATA;
    }
    return null;
  }

  /** `nte` and the desktop app use the installed data unless told otherwise. */
  defaultFolder(name, words, dataFolder) {
    const usesDefault = !dataFolder || isInstalledData(this.resolve(dataFolder));
    if (!usesDefault) return null;

    let args = null;
    if (name === "nte") args = words.slice(1);
    if (name === "cargo" && words.some((word) => /^(run|r)$/.test(word))) {
      const line = words.join(" ");
      const own = words.indexOf("--");
      if (/ (-p ?|--package[ =])nte-cli\b| --bin[ =]nte\b/.test(line)) {
        args = own < 0 ? [] : words.slice(own + 1);
      }
      if (/ (-p ?|--package[ =]|--bin[ =])kantei( |$)/.test(line)) return DEFAULT_FOLDER;
    }
    if (args) return needsDatabase(args) ? DEFAULT_FOLDER : null;

    const started = /^(start-process|start|saps)$/.test(name)
      ? (words.slice(1).find((word) => /kantei(\.exe)?$/i.test(word)) ?? "")
      : words[0];
    if (/(^|[\\/])(debug|release)[\\/]kantei(\.exe)?$/i.test(started)) return DEFAULT_FOLDER;

    const tauri = words.findIndex((word) => programName(word) === "tauri");
    if (tauri >= 0 && words[tauri + 1] === "dev" && /^(bunx?|npx|cargo|tauri)$/.test(name)) {
      return DEFAULT_FOLDER;
    }
    return name === "bun" && this.scriptOf(words.slice(1)).includes("tauri dev")
      ? DEFAULT_FOLDER
      : null;
  }

  /** What package.json runs for `bun run <script>`. */
  scriptOf(args) {
    let folder = this.cwd;
    const names = [];
    for (let i = 0; i < args.length && names.length < 1; i++) {
      if (args[i] === "--cwd") folder = this.resolve(args[++i] ?? ".");
      else if (args[i].startsWith("--cwd=")) folder = this.resolve(args[i].slice(6));
      else if (args[i] !== "run" && !args[i].startsWith("-")) names.push(args[i]);
    }
    try {
      const scripts = JSON.parse(readFileSync(`${folder}/package.json`, "utf8")).scripts;
      return String(scripts?.[names[0]] ?? "");
    } catch {
      return "";
    }
  }

  // --- Searches over repos/ -----------------------------------------------

  search(name, args, piped) {
    const flags = args.filter((word) => /^-/.test(word));
    const has = (pattern) => flags.some((flag) => pattern.test(flag));
    let targets = [];
    let recursive = false;
    let skipsRepos = false;
    let depth = Number.POSITIVE_INFINITY;
    let filters = [];

    if (/^([ef]?grep|rgrep)$/.test(name)) {
      recursive = name === "rgrep" || has(/^-[a-z]*r|^--(dereference-)?recursive$/i);
      targets = afterPattern(args, /^-[a-zA-Z]*[efmABC]$|^--(include|exclude|exclude-dir)$/);
      filters = valuesOf(args, /^--include$/);
      if (!recursive && targets.length === 0) return null;
    } else if (/^(rg|ag|ack|fd)$/.test(name)) {
      recursive = true;
      const files = name === "rg" && has(/^--files$/);
      targets = files
        ? args.filter((word, at) => !/^-/.test(word) && !/^(-g|--glob|-t)$/.test(args[at - 1]))
        : afterPattern(args, /^-[a-zA-Z]*[efmgtTABCjrdE]$|^--(glob|type|regexp|max-count)$/);
      filters = valuesOf(args, /^(-g|--glob|--iglob)$/);
      if (filters.some(namesRepos)) return BROAD_INSIDE;
      // They read .ignore, which leaves repos/ out.
      skipsRepos = !has(/^-[a-z]*u|^--(no-ignore|unrestricted)|^-[a-zA-Z]*I/);
      filters = filters.filter((filter) => !filter.startsWith("!"));
    } else if (name === "find") {
      const first = args.findIndex((word) => /^[-(!]/.test(word));
      targets = first < 0 ? args : args.slice(0, first);
      // `find /s` and the like: Windows' own find is no file search.
      if (targets.some((word) => /^\/[a-z]$/i.test(word) && word.length === 2)) return null;
      recursive = true;
      depth = Number(valuesOf(args, /^-maxdepth$/)[0] ?? depth);
      filters = valuesOf(args, /^-i?name$/);
    } else if (name === "tree") {
      recursive = true;
      targets = args.filter((word, at) => !/^[-/]/.test(word) && !/^-[LIP]$/.test(args[at - 1]));
      depth = Number(valuesOf(args, /^-L$/)[0] ?? depth);
    } else if (/^(ls|dir|gci|get-childitem)$/.test(name)) {
      recursive = this.powershell ? has(/^-(r|rec\w*|s)$/i) : has(/^-[a-zA-Z]*R|^--recursive$/);
      if (!recursive) return null;
      const taken = /^-(filter|include|exclude|depth|erroraction|ea|attributes)$/i;
      targets = args.filter((word, at) => !/^-/.test(word) && !taken.test(args[at - 1] ?? ""));
      depth = Number(valuesOf(args, /^-depth$/i)[0] ?? depth) + 1;
      filters = valuesOf(args, /^-(filter|include)$/i);
    } else if (/^(select-string|sls)$/.test(name)) {
      const paths = valuesOf(args, /^-(path|literalpath)$/i);
      const pattern = valuesOf(args, /^-pattern$/i);
      const bare = args.filter((word, at) => !/^-/.test(word) && !/^-/.test(args[at - 1] ?? ""));
      targets = [...paths, ...bare.slice(pattern.length > 0 ? 0 : 1)];
      if (targets.length === 0) return null;
    } else if (name === "findstr") {
      recursive = args.some((word) => /^\/s$/i.test(word));
      targets = args.filter((word) => !/^\//.test(word)).slice(1);
    } else if (name === "git" && gitCall(args).name === "grep") {
      recursive = true;
      targets = afterPattern(gitCall(args).args, /^-[a-zA-Z]*[efmABC]$/);
      if (targets.some((word) => /^:(!|\^|\(exclude\)).*repos/.test(word))) return null;
      targets = targets.filter((word) => !/^:[!^(]/.test(word));
    } else if (READERS.has(name)) {
      targets = args.filter((word) => !/^-/.test(word) && /[*?]/.test(word));
      if (targets.length === 0) return null;
    } else return null;

    if (piped && targets.length === 0) return null;
    if (targets.length === 0) targets = ["."];
    for (const text of targets.flatMap((word) => word.split(","))) {
      const target = this.resolve(text);
      if (target === null) continue;
      const wild = /[*?]/.test(text);
      if (inRepos(target.replace(/\/[^/]*[*?].*$/, "")) && wild) return BROAD_INSIDE;
      if (!recursive) continue;
      if (inRepos(target) && !isFile(target) && depth > 1) return BROAD_INSIDE;
      const narrow = filters.length > 0 && !filters.some(isBroad);
      const leftOut = skipsRepos || narrow || args.some((word) => /^[^$]*\brepos\b/.test(word));
      if (!leftOut && depth > 2 && holdsRepos(target, this.project)) return BROAD_ROOT;
    }
    return null;
  }

  // --- Commits --------------------------------------------------------------

  noteLint(words) {
    if (/\bbiome\b|\bbun run (lint|format|check)\b/.test(words.join(" "))) this.lints = true;
    return null;
  }

  git(name, args) {
    if (name !== "git") return null;
    const call = gitCall(args);
    const folder = call.folder ? this.resolve(call.folder) : this.cwd;
    if (folder === null) return null;
    if (call.name === "add" && !call.args.some((word) => /^(-p|-i|--patch|-e)$/.test(word))) {
      this.added.push({ folder, args: call.args });
    }
    if (call.name !== "commit") return null;
    if (call.args.some((word) => /^(--dry-run|--help|-h)$/.test(word))) return null;

    const top = run("git", ["rev-parse", "--show-toplevel"], folder).out.trim();
    if (!top || !existsSync(`${top}/scripts/update-assets.ps1`)) return null;

    const refused = this.committed(call.args, folder).filter(
      (file) =>
        NEVER_COMMITTED.test(file) && !TEST_CAPTURE.test(file) && !file.startsWith("repos/"),
    );
    if (refused.length > 0) {
      return (
        "Databases, captures, videos and logs are never committed: they can hold account " +
        `identifiers. Take these out of the commit: ${refused.slice(0, 10).join(", ")}`
      );
    }
    const biome = biomeOf(top);
    // A command that runs the lint or the formatter first judges itself.
    if (!biome || this.lints) return null;
    const problems = biomeProblems(biome, ["."], top);
    return problems === null
      ? null
      : `The lint fails, so nothing was committed. Fix it (\`bun run format\` does most):\n${problems}`;
  }

  /** The files the commit would hold, also those added earlier in the command. */
  committed(args, folder) {
    const list = (more) =>
      run("git", ["diff", "--name-only", "--diff-filter=ACMR", "-z", ...more], folder)
        .out.split("\0")
        .filter(Boolean);
    const files = list(["--cached"]);
    if (args.some((word) => /^-[a-zA-Z]*a|^--all$/.test(word))) files.push(...list(["HEAD"]));
    for (const add of this.added) {
      const prefix = run("git", ["rev-parse", "--show-prefix"], add.folder).out.trim();
      const dry = run("git", ["add", "--dry-run", ...add.args], add.folder).out;
      for (const [, file] of dry.matchAll(/^add '(.*)'$/gm)) {
        files.push(file);
        if (prefix && !file.startsWith(prefix)) files.push(prefix + file);
      }
    }
    return [...new Set(files)];
  }
}

// --- Helpers ----------------------------------------------------------------

function programName(word) {
  return word
    .split(/[\\/]/)
    .at(-1)
    .toLowerCase()
    .replace(/\.(exe|cmd|bat)$/, "");
}

/** The command given to another shell: `bash -c "..."`, `powershell -Command ...`. */
function nestedCommand(name, args) {
  if (name === "eval") return { text: args.join(" "), powershell: false };
  if (/^(bash|sh|zsh)$/.test(name)) {
    const at = args.findIndex((word) => /^-[a-z]*c$/.test(word));
    return at < 0 ? null : { text: args[at + 1] ?? "", powershell: false };
  }
  if (/^(powershell|pwsh)$/.test(name)) {
    const at = args.findIndex((word) => /^-c(ommand)?$/i.test(word));
    return at < 0 ? null : { text: args.slice(at + 1).join(" "), powershell: true };
  }
  return null;
}

/** Whether this `nte` call opens the database (crates/nte-cli/src/main.rs). */
function needsDatabase(args) {
  if (args.some((word) => /^(--help|-h|--version|-V)$/.test(word))) return false;
  const at = args.findIndex((word) => /^--data-dir(=|$)/.test(word));
  // A folder was named; whether it may be used was looked at before.
  if (at >= 0) return false;
  const command = args.find((word) => !word.startsWith("-"));
  if (command === "pulls") {
    const own = args.slice(args.indexOf("pulls") + 1);
    return !own.some(
      (word, i) => !word.startsWith("-") && !/^--(limit|csv)$/.test(own[i - 1] ?? ""),
    );
  }
  return /^(capture|inspect|log|sessions|record-fights)$/.test(command ?? "");
}

function gitCall(args) {
  let folder = null;
  let at = 0;
  while (at < args.length && args[at].startsWith("-")) {
    if (args[at] === "-C") folder = args[at + 1];
    at += /^(-C|-c|--git-dir|--work-tree)$/.test(args[at]) ? 2 : 1;
  }
  return { folder, name: args[at] ?? "", args: args.slice(at + 1) };
}

/** The paths of a search: what follows the pattern, without the flags' values. */
function afterPattern(args, takesValue) {
  const bare = args.filter((word, at) => {
    if (/^-./.test(word)) return false;
    return !takesValue.test(args[at - 1] ?? "");
  });
  const separate = args.some((word) => /^-[a-zA-Z]*[ef]$|^--(regexp|file)(=|$)/.test(word));
  return separate ? bare : bare.slice(1);
}

/** The values of a flag, written `--flag value` or `--flag=value`. */
function valuesOf(args, flag) {
  return args.flatMap((word, at) => {
    if (flag.test(args[at - 1] ?? "")) return word.split(",");
    const joined = /^(--?[\w-]+)[=:](.*)$/.exec(word);
    return joined && flag.test(joined[1]) ? joined[2].split(",") : [];
  });
}

function isInstalledData(target) {
  return target !== null && DATA_FOLDER.test(target);
}

function firstWildcard(pattern) {
  const at = pattern.split("/").findIndex((segment) => /[*?{[]/.test(segment));
  return at < 0 ? pattern.split("/").length : at;
}

/** A file pattern that takes in most of repos/, such as `*` or `*.json`. */
function isBroad(pattern) {
  const last = pattern.split(/[\\/]/).at(-1);
  return /^\*+(\.\*)?$|^\*+\.(json|png)$|^\*+\.\{[^}]*\b(json|png)\b/.test(last);
}

function namesRepos(glob) {
  return /^[\\/]?(\*\*[\\/])?(repos|NTE_Assets)[\\/].*[*?]/i.test(String(glob ?? ""));
}

function inRepos(target) {
  if (target === null) return false;
  if (/\/repos\/nte_assets(\/|$)/.test(target)) return true;
  return target.endsWith("/repos") && existsSync(`${target}/nte_assets`);
}

/** Whether the folder has the game data somewhere below it. */
function holdsRepos(target, project) {
  if (target === null) return false;
  if (existsSync(`${target}/repos/nte_assets`)) return true;
  return project.startsWith(`${target}/`) && existsSync(`${project}/repos/nte_assets`);
}

function isFile(target) {
  try {
    return statSync(target).isFile();
  } catch {
    return /\.\w{2,5}$/.test(target);
  }
}

export function biomeOf(top) {
  if (!existsSync(`${top}/biome.json`)) return null;
  const names = process.platform === "win32" ? ["biome.exe"] : ["biome"];
  return names.map((name) => `${top}/node_modules/.bin/${name}`).find(existsSync) ?? null;
}

/** What biome finds wrong, or null. A biome that does not work finds nothing. */
export function biomeProblems(biome, args, top) {
  const done = run(biome, ["check", "--colors=off", ...args], top);
  const text = `${done.out}\n${done.err}`.trim();
  const judged = !done.failed && done.code !== 0 && /\bFound \d+ error/.test(text);
  return judged ? text.slice(0, 3000) : null;
}

function run(program, args, cwd) {
  const done = spawnSync(program, args, {
    cwd,
    encoding: "utf8",
    timeout: 20_000,
    windowsHide: true,
    maxBuffer: 32 * 1024 * 1024,
  });
  return {
    code: done.status,
    failed: done.error !== undefined || done.status === null,
    out: done.stdout ?? "",
    err: done.stderr ?? "",
  };
}

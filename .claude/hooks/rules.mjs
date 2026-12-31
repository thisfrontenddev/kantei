// What the guard refuses, and why. `check` takes a tool call as Claude Code
// describes it and answers with the reason to refuse it, or null.
//
// These rules catch mistakes, not every possible command: a script file, a
// program's own code or an unusual spelling gets past them. When in doubt
// they let a command through.

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { checksOf, pullRequestJson } from "./flow.mjs";
import { expand, split } from "./shell.mjs";

const BROAD_SEARCH =
  "This searches or lists a large part of the game data (the clone of NTE_Assets, 4 GB of files). Ask " +
  '`cargo run -q -p nte-cli -- tables --find "<words>"`, `--describe <table> [--row <id>]` ' +
  'or `--text "<words>"` first. When those cannot answer, open one known file; ' +
  ".claude/skills/game-data/map.md is the map. ";
const BROAD_INSIDE = `${BROAD_SEARCH}`.trim();
const BROAD_ROOT = `${BROAD_SEARCH}The folder searched here holds the game data: name the project's folder instead.`;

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

const VENDORED =
  "The game data is another project's and is never edited here: " +
  "scripts/update-assets.ps1 updates it. A value the app needs comes from the generator (nte-gamedata).";

const DATA_FOLDER = /\/appdata\/roaming\/dev\.(kantei|ntecompanion)\.desktop(\/|$)/;
// The folder's name where the place is not known: at the start, or after a
// variable or $( ). Below another named folder it is a made-up one.
const DATA_FILE =
  /(^|^\$[^\\/]+[\\/]+|appdata[\\/]+roaming[\\/]+)dev\.(kantei|ntecompanion)\.desktop[\\/]+(?!app\.log(?![\w.-]))[\w*]/i;
const DATA_NAME = /^\.?$|sqlite|captures|recordings|backup-before|names\.json|app-errors|\*/i;
// The same in a program's text, which must also say where: "%APPDATA%\..."
// there is a text about the folder, not a way in.
const DATA_IN_CODE =
  /(^|["'`\s(}][\\/]*|appdata[\\/]+roaming[\\/]+)dev\.(kantei|ntecompanion)\.desktop["'\s,\\/)]+(companion\.sqlite|captures|recordings|backup-before)/i;

/** Commands that may name the installed data: they show names, not contents. */
const HARMLESS = new Set(
  (
    "ls dir gci get-childitem get-item gi test-path stat du cd chdir pushd popd set-location sl " +
    "echo printf write-output write-host git gh [ [[ test cygpath basename dirname resolve-path " +
    "split-path get-filehash sha256sum md5sum"
  ).split(" "),
);
// These show a folder; a file they would open.
const SHOWS_FOLDER = /^(explorer|invoke-item|ii)$/;
const CHANGES_FILES =
  /^(rm|del|erase|ri|remove-item|mv|move|move-item|tee|tee-object|truncate|out-file|(set|add|clear)-content|sc|ac|clc)$/;
// git commands that change the files or the commits of a clone. A fetch, a
// fast-forward and a push are what scripts/update-assets.ps1 does.
const GIT_CHANGES =
  /^(reset|clean|checkout|restore|switch|rm|mv|stash|commit|add|apply|am|rebase|revert|cherry-pick|gc|prune)$/;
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
// Flags of a search whose next word is no path and not the pattern.
const GREP_VALUES = /^-[a-zA-Z]*[efmABC]$|^--(include|exclude|exclude-dir)$/;
const RG_VALUES = /^-[a-zA-Z]*[efmgtTABCjrdE]$|^--(glob|iglob|type|regexp|max-count)$/;
const SEARCHES = /^([ef]?grep|rg|ag|ack|sls|select-string|findstr|sed|awk)$/;
const WRAPPERS = new Set(
  "if then do else elif while until ! time sudo command env nohup exec builtin".split(" "),
);

const NEVER_COMMITTED =
  /\.(sqlite3?|db|db3)([-.][\w.-]+)?$|\.(pcap|pcapng|mkv|mp4|webm|mov|avi|log)$|^(data|exports)\//i;
const TEST_CAPTURE = /^crates\/.*\/fixtures\/[^/]+\.pcap$/i;

const DATA_TOOLS = new Set(["Read", "Edit", "Write", "NotebookEdit", "Grep"]);

const MAIN = /^(main|master)$/;

// Windows opens `claude.md` as the same file, so the case does not count.
const CLAUDE_MD =
  "This file is a CLAUDE.md. Use the skill `write-claude-md` for this change, if you did not " +
  "do so in this session: it holds the rules for these files and the checks to do at the end.";

// The ticket flow (CLAUDE.md): work happens on a branch `kantei-<number>-<name>`
// in a worktree, a PR is opened, and `finish-ticket` merges it when CI passed
// and the review said ready. The guard checks both at the merge.
const ON_MAIN =
  "This changes `main`. The main checkout stays on `main` and clean; the work of a card " +
  "happens on a branch `kantei-<number>-<short-name>` in a worktree (CLAUDE.md, Ticket flow). " +
  "Make that branch first: `git switch -c kantei-<number>-<short-name>`.";
const PUSH_MAIN =
  "This pushes to `main`. Nothing is pushed to `main` directly: open a PR from the card's " +
  "branch; `finish-ticket` merges it when CI passed and the review said ready (CLAUDE.md, Ticket flow).";
const FORCE_PUSH =
  "This rewrites the history on the remote. After a rebase, push the card's branch with " +
  "`--force-with-lease`. `main` is never force-pushed.";
const NO_VERIFY =
  "`--no-verify` skips the checks of git. Correct the cause instead, or tell the user " +
  "what refuses the commit.";
const MERGE_FORM = "gh pr merge <n> --squash --delete-branch";
const MERGE_RULE =
  `A PR merges only as \`${MERGE_FORM}\`, from the card's thread, after CI passed on the head ` +
  "and the review summary said ready (CLAUDE.md, Ticket flow, step 4; skill `finish-ticket`, step 10). " +
  "The guard checks both before the merge.";
const MERGE_BYPASS = `This merge goes around the check of the guard. ${MERGE_RULE}`;
const PR_OPEN =
  "A PR is not the end of a card. Next (skill `finish-ticket`): watch the PR and wait for " +
  "CI; if CI fails, read the log, correct the cause and push. When CI passes, get a review " +
  "from a second agent that did not write the code. Then merge, and move the card to done.";
const MERGED =
  "After the merge (skill `finish-ticket`, step 11): read the squash commit with " +
  "`gh pr view <n> --json state,mergeCommit`, and move the card to done with the comment that " +
  "names it, the CI link, the review link and what was not checked. A card whose change is in " +
  "the app says that the install is the user's.";

/** The fields of `gh pr view` that the merge gate reads. */
export const MERGE_FIELDS = "state,isDraft,headRefOid,statusCheckRollup,comments,commits";
const REVIEW_MARK = "<!-- kantei-review -->";

/** What to tell Claude about a call that goes through, or null. Refuses nothing. */
export function remind(input) {
  if (/^(Bash|PowerShell)$/.test(input.tool_name)) {
    const command = String(input.tool_input?.command ?? "");
    if (/(^|[\s;&|(])gh\s+pr\s+create(\s|$)/.test(command)) return PR_OPEN;
    return /(^|[\s;&|(])gh\s+(-R\s+\S+\s+|--repo\s+\S+\s+)?pr\s+merge(\s|$)/.test(command)
      ? MERGED
      : null;
  }
  if (!/^(Edit|Write)$/.test(input.tool_name)) return null;
  const file = String(input.tool_input?.file_path ?? "");
  return /(^|[\\/])CLAUDE\.md$/i.test(file) ? CLAUDE_MD : null;
}

// The folder of the game data in this call, as Context.resolve spells it.
let assets = null;

export function check(input, env = process.env) {
  const tool = input.tool_name;
  const args = input.tool_input ?? {};
  const context = new Context(input.cwd ?? process.cwd(), env, tool === "PowerShell");
  // As `nte tables` finds it (default_assets in crates/nte-gamedata).
  assets = context.resolve(context.env.get("kantei_assets") || "~/Projects/nte-assets");
  if (tool === "Bash" || tool === "PowerShell" || tool === "Monitor") {
    return context.command(String(args.command ?? ""), tool === "PowerShell");
  }
  const target = context.resolve(args.file_path ?? args.notebook_path ?? args.path ?? ".");
  if (DATA_TOOLS.has(tool) && isInstalledData(target)) {
    if (!(tool === "Read" || tool === "Grep") || !target.endsWith(".desktop/app.log")) {
      return INSTALLED_DATA;
    }
  }
  if (/^(Edit|Write|NotebookEdit)$/.test(tool) && inAssets(target)) return VENDORED;
  if (tool === "Grep") {
    if (inAssets(target) && !isFile(target)) return BROAD_INSIDE;
    if (namesAssets(args.glob)) return BROAD_INSIDE;
    // A folder above the game data, searched whole.
    if (holdsAssets(target) && (!args.glob || isBroad(String(args.glob)))) return BROAD_ROOT;
  }
  if (tool === "Glob") {
    const pattern = String(args.pattern ?? "").replaceAll("\\", "/");
    const fixed = pattern.split("/").slice(0, firstWildcard(pattern)).join("/");
    const from = context.resolve(fixed || ".", target);
    const open = pattern.split("/").slice(firstWildcard(pattern));
    if (inAssets(from) && (open.includes("**") || open.length > 1)) return BROAD_INSIDE;
    if (open.includes("**") && isBroad(pattern) && reachesAssets(from, open[0])) {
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
    // The stand-in for `gh pr view` (the tests) comes from the hook's own
    // process, never from an assignment in the command: a command could
    // else feed the gate a made-up PR.
    this.standIn = env.KANTEI_HOOK_PR_JSON ?? null;
    // Bash exports `_`; `$_` in a command is something else, not known here.
    this.env.delete("_");
    this.cwd = this.resolve(cwd, "c:/");
    this.previous = this.cwd;
    this.added = [];
    this.lints = false;
    // The protected folder whose listing the current pipe carries, if any,
    // and the one that a surrounding loop or block works through.
    this.pipe = null;
    this.outer = null;
    this.blocks = [];
    this.last = "";
    // The protected folder that a $( ) just listed, for the command around it.
    this.substituted = null;
    // The variable that waits for the value in brackets: `$x = (...)`.
    this.assigning = null;
    // The branch a `git switch` or `git checkout` earlier in the command
    // went to, by folder.
    this.branches = new Map();
  }

  variable(name) {
    const key = name.toLowerCase();
    // Bash runs in this.cwd, whatever folder the hook was started in.
    if (key === "pwd") return this.cwd ?? undefined;
    if (key === "home") return this.env.get("userprofile") ?? this.env.get("home");
    return this.env.get(key);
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
    const outside = this.powershell;
    this.powershell = powershell;
    for (const part of split(text, powershell)) {
      if (part.scope === "open") {
        scopes.push([this.cwd, this.pipe]);
      } else if (part.scope === "close") {
        if (this.pipe !== this.outer) this.substituted = this.pipe;
        [this.cwd, this.pipe] = scopes.pop() ?? [this.cwd, null];
      } else if (part.scope === "{") this.openBlock();
      else if (part.scope === "}") this.closeBlock();
      else {
        if (!powershell && part.words[0] === "done") this.closeBlock();
        // `(gci ...)[0] | ...` goes on with what stood in the brackets.
        const goesOn = powershell && /^(\[-?\d+\]$|\.\w)/.test(part.words[0] ?? "");
        if (!part.piped && !goesOn) this.pipe = this.outer;
        const reason = this.part(part, powershell);
        this.substituted = null;
        if (reason) return reason;
        if (!powershell && /^(while|until|for)$/.test(part.words[0] ?? "")) this.openBlock();
      }
    }
    this.powershell = outside;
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
    const fill = (word) => expand(word, (name) => this.variable(name));
    const raw = [...part.words];
    const own = new Map();
    let exported = false;
    let fromList = false;

    if (powershell) {
      const variable = /^\$(?:env:)?(\w+)(?:=(.*))?$/is.exec(raw[0] ?? "");
      if (variable && (variable[2] !== undefined || raw[1] === "=")) {
        const value = raw.slice(variable[2] === undefined ? 2 : 1);
        if (variable[2]) value.unshift(variable[2]);
        this.assigning = variable[1].toLowerCase();
        raw.splice(0, raw.length, ...value);
      }
      const value = simpleValue(raw.map(fill));
      if (this.assigning && raw.length > 0) {
        const name = this.assigning;
        this.assigning = null;
        if (value !== null) {
          this.env.set(name, value);
          return null;
        }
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
      } else if (raw[0] === "nice") {
        while (/^-|^\d+$/.test(raw[1] ?? "")) raw.splice(1, 1);
      } else if (!WRAPPERS.has(raw[0])) break;
      raw.shift();
    }
    if (raw.length === 0 || exported) {
      for (const [name, value] of own) this.env.set(name, value);
    }

    const words = this.started(raw.map(fill));
    for (const target of part.redirects.map(fill)) {
      if (this.opensInstalled(target)) return INSTALLED_DATA;
    }
    if (part.writes.map(fill).some((word) => this.isLog(word))) return INSTALLED_DATA;
    if (part.writes.map(fill).some((word) => inAssets(this.resolve(word)))) return VENDORED;
    if (words.length === 0) return null;
    const name = programName(words[0]);
    const args = words.slice(1);
    this.last = name;
    if (this.changesAssets(name, args)) return VENDORED;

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
      this.github(name, args) ??
      this.noteLint(words)
    );
  }

  /** What `cmd /c`, `start` and `Start-Process` run, as words of its own. */
  started(words) {
    const name = programName(words[0] ?? "");
    if (name === "cmd" && /^\/\/?[ck]$/i.test(words[1] ?? "")) {
      const rest = words
        .slice(2)
        .map((word) => word.replace(/%(\w+)%/g, (all, variable) => this.variable(variable) ?? all));
      // One quoted text is a command to read on its own.
      if (rest.length === 1 && /\s/.test(rest[0])) return ["cmd", "/c", rest[0]];
      if (rest[0] !== "start") return rest;
      return rest.slice(1).filter((word, at, all) => word && !all.slice(0, at + 1).every(isSwitch));
    }
    if (!/^(start-process|start|saps)$/.test(name)) return words;
    const flags = /^-(filepath|argumentlist|args|wait|nonewwindow|passthru|verb|windowstyle)$/i;
    const [program, ...args] = words
      .slice(1)
      .filter((word) => !flags.test(word))
      .flatMap((word, at) => (at === 0 ? [word] : word.split(/[\s,]+/)))
      .filter(Boolean);
    if (!program) return words;
    return args.length > 0 || /\.exe$/i.test(program) ? [program, ...args] : ["ii", program];
  }

  // --- Listings piped into a command that opens the files ----------------

  /** A listing alone is fine; opening every file of it is not. */
  listed(name, args, piped, powershell, fromList) {
    if (this.substituted && args.some((word) => word.includes("$()"))) {
      if (OPENS_FILES.has(name)) return this.substituted.reason;
      if (name === "for") this.pipe = this.substituted;
    }
    if (this.pipe) {
      const { reason, text } = this.pipe;
      // One file of the game data may be opened.
      if (reason === BROAD_INSIDE && takesOne(name, args)) this.pipe = null;
      // A count names no file.
      if (/^(wc|measure-object|measure)$/.test(name)) this.pipe = null;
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
      if (inAssets(folder) && (folder !== target || !isFile(target))) return BROAD_INSIDE;
    }
    return null;
  }

  // --- The installed app's data -------------------------------------------

  opensInstalled(word) {
    const texts = [word, ...word.split(",")].map((text) =>
      text.replace(/^--?[\w-]+[=:]/, "").replace(/^file:(\/\/)?(\/(?=[a-z]:))?/i, ""),
    );
    return texts.some((text) => {
      const relative = !/^([a-z]:|[\\/~])/i.test(text);
      if (relative && !/\s/.test(text) && DATA_FILE.test(text)) return true;
      if (relative && !DATA_NAME.test(text)) return false;
      const target = this.resolve(text);
      return isInstalledData(target) && !target.endsWith(".desktop/app.log");
    });
  }

  isLog(word) {
    const target = this.resolve(word);
    return isInstalledData(target) && target.endsWith(".desktop/app.log");
  }

  installedData(name, words, part) {
    if (HARMLESS.has(name)) return null;
    const opensFile = words.slice(1).some((word) => /\.(?!desktop$)\w+$/.test(word));
    if (SHOWS_FOLDER.test(name) && !opensFile) return null;
    if (CHANGES_FILES.test(name) && words.some((word) => this.isLog(word))) return INSTALLED_DATA;
    if (name === "join-path") {
      return DATA_FILE.test(simpleValue(words) ?? "") ? INSTALLED_DATA : null;
    }
    if (name === "find" && !words.some((word) => /^-(exec|ok|delete)/.test(word))) return null;
    // The words to look for are not a path.
    const checked = SEARCHES.test(name) ? searchedPaths(name, words.slice(1)) : words;
    if (checked.some((word) => this.opensInstalled(word))) return INSTALLED_DATA;
    if (INTERPRETERS.test(name)) {
      // A word without spaces is a path, and was looked at above.
      const code = [...words.filter((word) => /[\s(]/.test(word)), part.heredoc];
      if (code.some((text) => /appdata/i.test(text) && DATA_IN_CODE.test(text))) {
        return INSTALLED_DATA;
      }
    }
    return null;
  }

  /** `nte` and the desktop app use the installed data unless told otherwise. */
  defaultFolder(name, words, dataFolder) {
    const usesDefault = !dataFolder || isInstalledData(this.resolve(dataFolder));
    if (!usesDefault) return null;

    let args = null;
    if (name === "nte") args = words.slice(1);
    if (name === "cargo") {
      const run = this.cargoRun(words.slice(1));
      if (run?.program === "kantei") return DEFAULT_FOLDER;
      if (run?.program === "nte") args = run.args;
    }
    if (args) return needsDatabase(args) ? DEFAULT_FOLDER : null;
    if (/(^|[\\/])(debug|release)[\\/]kantei(\.exe)?$/i.test(words[0])) return DEFAULT_FOLDER;

    const tauri = words.findIndex((word) => programName(word) === "tauri");
    if (tauri >= 0 && words[tauri + 1] === "dev" && /^(bunx?|npx|cargo|tauri)$/.test(name)) {
      return DEFAULT_FOLDER;
    }
    // `bun run dev` runs scripts/dev.ts, which starts the app; so does
    // `bun scripts/dev.ts`. With `--test-data <folder>` the app opens that
    // folder in its test mode, and refuses the installed one by itself.
    if (name !== "bun") return null;
    const script = this.scriptOf(words.slice(1));
    const startsApp =
      script.includes("tauri dev") ||
      DEV_SCRIPT.test(script) ||
      words.some((word) => DEV_SCRIPT.test(word));
    if (!startsApp || words.includes("--test-data")) return null;
    return DEFAULT_FOLDER;
  }

  /** Which of the two programs `cargo run` starts, and with which words. */
  cargoRun(words) {
    const at = words.findIndex((word) => !/^[-+]/.test(word));
    if (!/^(run|r)$/.test(words[at] ?? "")) return null;
    let wanted = null;
    let folder = this.cwd;
    let i = at + 1;
    for (; i < words.length && words[i].startsWith("-") && words[i] !== "--"; i++) {
      const [flag, joined] = words[i].split(/=(.*)/s);
      const takesValue =
        /^(-[a-z]*p|-j|-F|--(package|bin|example|manifest-path|features|profile|target|jobs|target-dir))$/;
      const value = joined ?? (takesValue.test(flag) ? words[++i] : "");
      if (/^(-[a-z]*p|--(package|bin|example))$/.test(flag)) wanted = value;
      if (flag === "--manifest-path") folder = this.resolve(path.win32.dirname(value ?? "."));
    }
    const args = words.slice(words[i] === "--" ? i + 1 : i);
    if (wanted !== null) {
      const program = { "nte-cli": "nte", nte: "nte", kantei: "kantei" }[wanted];
      return program ? { program, args } : null;
    }
    // Without a name, the folder decides: `nte` is the workspace's only
    // program besides the app.
    if (folder === null) return null;
    if (/\/apps\/desktop\/src-tauri(\/|$)/.test(folder)) return { program: "kantei", args };
    const isCli = /\/crates\/nte-cli(\/|$)/.test(folder);
    return isCli || existsSync(`${folder}/crates/nte-cli`) ? { program: "nte", args } : null;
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

  // --- Changes to the game data --------------------------------------------

  /** A command that changes or deletes files of the game data, or its clone. */
  changesAssets(name, args) {
    const paths = args.filter((word) => !/^-/.test(word));
    const inside = (word) => inAssets(this.resolve(word));
    if (CHANGES_FILES.test(name) || (name === "sed" && args.some((word) => /^-[a-z]*i/.test(word))))
      return paths.some(inside);
    // A copy changes the place it goes to.
    if (/^(cp|copy|copy-item|cpi|robocopy|xcopy)$/.test(name)) {
      const to = valuesOf(args, /^-destination$/i)[0] ?? paths.at(-1);
      return paths.length > 0 && inside(to);
    }
    if (name !== "git") return false;
    const call = gitCall(args);
    const folder = call.folder ? this.resolve(call.folder) : this.cwd;
    return inAssets(folder) && GIT_CHANGES.test(call.name);
  }

  // --- Searches over the game data -----------------------------------------

  search(name, args, piped) {
    const flags = args.filter((word) => /^-/.test(word));
    const has = (pattern) => flags.some((flag) => pattern.test(flag));
    let targets = [];
    let recursive = false;
    let ownRepository = false;
    let depth = Number.POSITIVE_INFINITY;
    let filters = [];

    if (/^([ef]?grep|rgrep)$/.test(name)) {
      recursive = name === "rgrep" || has(/^-[a-z]*r|^--(dereference-)?recursive$/i);
      targets = afterPattern(args, GREP_VALUES);
      filters = valuesOf(args, /^--include$/);
      if (!recursive && targets.length === 0) return null;
    } else if (/^(rg|ag|ack|fd)$/.test(name)) {
      recursive = true;
      const files = name === "rg" && has(/^--files$/);
      targets = files
        ? args.filter((word, at) => !/^-/.test(word) && !/^(-g|--glob|-t)$/.test(args[at - 1]))
        : afterPattern(args, RG_VALUES);
      filters = valuesOf(args, /^(-g|--glob|--iglob)$/);
      if (filters.some(namesAssets)) return BROAD_INSIDE;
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
      recursive = this.powershell
        ? has(/^-(r|rec\w*|s|depth)$/i)
        : has(/^-[a-zA-Z]*R|^--recursive$/);
      // cmd's `dir /s`.
      if (name === "dir" && args.some((word) => /^\/s$/i.test(word))) recursive = true;
      const taken = /^-(filter|include|exclude|depth|erroraction|ea|attributes)$/i;
      targets = args.filter(
        (word, at) => !/^-|^\/[a-z]$/i.test(word) && !taken.test(args[at - 1] ?? ""),
      );
      if (!recursive) {
        const whole = !this.powershell && !has(/^-[a-zA-Z]*d|^--directory$/);
        return targets.some((word) => this.isWideListing(word, whole)) ? BROAD_INSIDE : null;
      }
      depth = Number(valuesOf(args, /^-depth$/i)[0] ?? depth) + 1;
      filters = valuesOf(args, /^-(filter|include)$/i);
    } else if (name === "du") {
      if (!has(/^-[a-z]*a|^--all$/)) return null;
      recursive = true;
      targets = args.filter((word) => !/^-/.test(word));
    } else if (/^(select-string|sls)$/.test(name)) {
      targets = searchedPaths(name, args);
      if (targets.length === 0) return null;
    } else if (name === "findstr") {
      recursive = args.some((word) => /^\/s$/i.test(word));
      targets = searchedPaths(name, args);
    } else if (name === "git" && gitCall(args).name === "grep") {
      // It searches the repository it is in: only the clone itself is too much.
      const call = gitCall(args);
      recursive = true;
      ownRepository = true;
      targets = afterPattern(call.args, /^-[a-zA-Z]*[efmABC]$/).filter(
        (word) => !/^:[!^(]/.test(word),
      );
      if (call.folder) {
        const folder = this.resolve(call.folder);
        targets = targets.length > 0 ? targets.map((word) => this.resolve(word, folder)) : [folder];
        if (targets.includes(null)) return null;
      }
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
      // What stands before the first wildcard, and the pattern after it.
      const folder = target.replace(/\/[^/]*[*?].*$/, "");
      const open = wild ? target.slice(folder.length + 1).split("/") : [];
      if (inAssets(folder) && wild) return BROAD_INSIDE;
      // `*/*/*.json` from the folder above opens the files of each table.
      if (wild && !recursive && open.length > 2 && reachesAssets(folder, open[0])) {
        return BROAD_ROOT;
      }
      if (!recursive) continue;
      if (inAssets(target) && !isFile(target) && depth > 1) return BROAD_INSIDE;
      if (ownRepository) continue;
      const narrow = filters.length > 0 && !filters.some(isBroad);
      const leftOut = narrow || leavesAssetsOut(args);
      const above = wild ? reachesAssets(folder, open[0]) : holdsAssets(target);
      if (!leftOut && (wild || depth > 2) && above) return BROAD_ROOT;
    }
    return null;
  }

  /** `*` over folders lists each of them; so do two wildcards. */
  isWideListing(text, whole) {
    const target = this.resolve(text);
    const folder = target?.replace(/\/[^/]*[*?].*$/, "") ?? null;
    if (folder === target || !inAssets(folder)) return false;
    const rest = target.slice(folder.length + 1);
    return rest.includes("/") || (whole && rest === "*" && hasFolders(folder));
  }

  // --- Commits --------------------------------------------------------------

  /** A command that formats first may well mend what the lint would refuse. */
  noteLint(words) {
    const line = words.join(" ");
    if (/^(bunx? |npx )?(\S*biome\S* .*--(write|fix)\b|run format\b)/.test(line)) this.lints = true;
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
    if (!/^(commit|push|merge|switch|checkout|branch|rebase|cherry-pick|revert)$/.test(call.name)) {
      return null;
    }
    if (call.args.some((word) => /^(--dry-run|--help|-h)$/.test(word))) return null;

    const top = run("git", ["rev-parse", "--show-toplevel"], folder).out.trim();
    if (!top || !existsSync(`${top}/scripts/update-assets.ps1`)) return null;

    const flow = this.ticketFlow(call, top);
    if (flow !== null) return flow;
    if (call.name !== "commit") return null;

    const files = this.committed(call.args, folder);
    const refused = files.filter((file) => NEVER_COMMITTED.test(file) && !TEST_CAPTURE.test(file));
    if (refused.length > 0) {
      return (
        "Databases, captures, videos and logs are never committed: they can hold account " +
        `identifiers. Take these out of the commit: ${refused.slice(0, 10).join(", ")}`
      );
    }
    const biome = biomeOf(top);
    if (!biome || this.lints) return null;
    // Only what is committed: another session's half-done file is not ours.
    const judged = files.filter((file) => existsSync(`${top}/${file}`));
    if (judged.length === 0) return null;
    const all = judged.length > 100 || judged.includes("biome.json");
    const problems = biomeProblems(
      biome,
      ["--no-errors-on-unmatched", ...(all ? ["."] : judged)],
      top,
    );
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
    const paths = commitPaths(args);
    if (paths.length > 0) files.push(...list(["HEAD", "--", ...paths]));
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

  // --- The ticket flow ------------------------------------------------------

  /** The branch of a checkout, as the command has left it so far. */
  branchOf(top) {
    if (!this.branches.has(top)) {
      this.branches.set(top, run("git", ["rev-parse", "--abbrev-ref", "HEAD"], top).out.trim());
    }
    return this.branches.get(top);
  }

  /** What a git command does to `main` or to the remote, against the ticket flow. */
  ticketFlow(call, top) {
    const { name, args } = call;
    const dash = args.indexOf("--");
    const options = dash < 0 ? args : args.slice(0, dash);
    const bare = options.filter((word) => !/^-/.test(word));
    if (/^(switch|checkout)$/.test(name)) {
      // `-c`, `-C`, `-b`, `-B` make a branch; without them the branch is the
      // first word. `checkout <branch> -- <file>` and `--detach` switch nothing.
      const makes = options.findIndex((word) => /^-[cCbB]$/.test(word));
      const target = makes >= 0 ? options[makes + 1] : bare[0];
      const files = dash >= 0 || options.some((word) => /^(--detach|-d)$/.test(word));
      // `checkout <file>` restores a file: only a name that is a branch switches.
      const branch = makes >= 0 || name === "switch" || isBranch(target, top);
      if (target && !files && branch) this.branches.set(top, target);
      return null;
    }
    // Ends an operation; changes no branch.
    if (options.some((word) => /^--(abort|continue|quit|skip)$/.test(word))) return null;
    // `-n` is `--no-verify` for a commit only, alone or bundled (`-anm`).
    const noVerify = options.some(
      (word) =>
        word === "--no-verify" || (name === "commit" && /^-[a-zA-Z]*n[a-zA-Z]*$/.test(word)),
    );
    if (noVerify && /^(commit|push|merge)$/.test(name)) return NO_VERIFY;
    if (name === "push" && options.some((word) => /^(-n|--dry-run)$/.test(word))) return null;
    const branch = this.branchOf(top);
    const onMain = MAIN.test(branch);
    if (name === "branch") {
      const acts = options.some((word) =>
        /^(-[a-zA-Z]*[fdDmM]|--force|--delete|--move)$/.test(word),
      );
      return acts && MAIN.test(bare[0] ?? "") ? ON_MAIN : null;
    }
    if (name === "push") {
      // `HEAD` and `@` are the checkout's branch; a destination may be spelled in full.
      const refs = bare.slice(1).map((ref) => {
        const [source, destination] = ref.split(/:(.*)/s);
        const named = (text) =>
          /^(HEAD|@)$/.test(text) ? branch : text.replace(/^refs\/heads\//, "");
        return { source: named(source), destination: named(destination ?? source) };
      });
      const forced = options.some((word) => /^-[a-zA-Z]*f[a-zA-Z]*$|^--force$/.test(word));
      const deletes = options.some((word) => /^-[a-zA-Z]*d[a-zA-Z]*$|^--delete$/.test(word));
      if (bare.slice(1).some((ref) => /^\+/.test(ref))) return FORCE_PUSH;
      if (deletes) return refs.some((ref) => MAIN.test(ref.source)) ? ON_MAIN : null;
      const all = options.some((word) => /^--(all|mirror|branches)$/.test(word));
      const toMain =
        refs.some((ref) => MAIN.test(ref.destination)) || (refs.length === 0 && onMain);
      if (toMain || all) return PUSH_MAIN;
      return forced ? FORCE_PUSH : null;
    }
    // A fast-forward of `main` after the user's merge is how an install starts.
    if (name === "merge" && options.includes("--ff-only")) return null;
    // commit, merge, rebase, cherry-pick, revert: they change the checkout's branch.
    return onMain ? ON_MAIN : null;
  }

  /** `gh`: a PR merges through the gate only; every other way around it is refused. */
  github(name, args) {
    if (name !== "gh") return null;
    // Global options come before the command: `gh --repo o/r pr merge`.
    let at = 0;
    let repo = null;
    while (at < args.length && args[at].startsWith("-")) {
      if (/^(-R|--repo)$/.test(args[at])) repo = args[at + 1] ?? null;
      at += /^(-R|--repo)$/.test(args[at]) ? 2 : 1;
    }
    const [command, action, ...rest] = args.slice(at);
    if (command === "pr" && action === "merge") return this.merge(rest, repo);
    if (command === "api") {
      const words = [action, ...rest].filter(Boolean);
      const method =
        valuesOf(words, /^(-X|--method)$/)[0] ??
        words.find((word) => /^-X./.test(word))?.slice(2) ??
        "";
      const merges = words.some((word) => /\/pulls\/[^/\s]+\/merge(\?|$)/.test(word));
      if (merges && /^put$/i.test(method)) return MERGE_BYPASS;
      // The GraphQL mutations that merge, or that let GitHub merge later.
      if (words.some((word) => /\b(mergePullRequest|enablePullRequestAutoMerge)\b/.test(word))) {
        return MERGE_BYPASS;
      }
    }
    return null;
  }

  /** `gh pr merge`: only the one form, and only when the PR passes the gate. */
  merge(words, repo) {
    const flags = words.filter((word) => word.startsWith("-"));
    const bare = words.filter((word) => !word.startsWith("-"));
    const number = bare.length === 1 && /^\d+$/.test(bare[0]) ? bare[0] : null;
    const wanted = ["--squash", "--delete-branch"];
    const form =
      number !== null &&
      flags.length === wanted.length &&
      wanted.every((flag) => flags.includes(flag));
    if (!form) return `This is not the one allowed form of a merge. ${MERGE_RULE}`;
    const cwd = this.cwd === null ? process.cwd() : this.cwd;
    const file = this.standIn;
    return mergeGate(pullRequestJson(cwd, number, MERGE_FIELDS, { file, repo }), number);
  }
}

// --- The merge gate ---------------------------------------------------------

/**
 * Why PR `number` may not merge, or null when it may: it is open, every
 * check passed on its head, and the newest review summary
 * (`<!-- kantei-review -->`) is for that head and says `Verdict: ready`.
 * `pr` is the answer of `gh pr view --json MERGE_FIELDS`, or null.
 */
export function mergeGate(pr, number) {
  const where = `PR #${number}`;
  if (pr === null || typeof pr !== "object") {
    return (
      `${where} could not be read (\`gh pr view ${number} --json ${MERGE_FIELDS}\`). ` +
      "The merge is refused while the checks cannot be seen."
    );
  }
  const state = String(pr.state ?? "").toUpperCase();
  if (state !== "OPEN") return `${where} is ${state || "in an unknown state"}, not open.`;
  if (pr.isDraft) return `${where} is a draft: mark it ready for review first.`;
  const head = String(pr.headRefOid ?? "");
  const short = head.slice(0, 7) || "the head";
  const checks = checksOf(pr);
  if (checks.length === 0) return `No check has reported on ${short} of ${where} yet: wait for CI.`;
  const notGreen = checks.filter((check) => check.state !== "success");
  if (notGreen.length > 0) {
    const list = notGreen.map((check) => `${check.name} (${check.state})`).join(", ");
    return `CI is not green on ${short} of ${where}: ${list}. Correct the cause or wait, then merge.`;
  }
  const comments = Array.isArray(pr.comments) ? pr.comments : [];
  const summaries = comments
    .filter((comment) => String(comment.body ?? "").includes(REVIEW_MARK))
    .sort((a, b) => Date.parse(a.createdAt ?? 0) - Date.parse(b.createdAt ?? 0));
  const review = summaries.at(-1);
  if (!review) {
    return (
      `${where} has no review summary (a comment with \`${REVIEW_MARK}\`): run the skill ` +
      `\`review ${number} --unattended\` first.`
    );
  }
  const body = String(review.body ?? "");
  // The summary writes the head it read on a `Head:` line (skill `review`).
  // When that line is there, it decides: a summary of another head is
  // refused, also when it was posted after this head. Without the line, the
  // summary is for this head when it names the head, or when it was posted
  // after the head's commit.
  const commits = Array.isArray(pr.commits) ? pr.commits : [];
  const headCommit = commits.find((commit) => commit.oid === head) ?? commits.at(-1);
  const headDate = Date.parse(headCommit?.committedDate ?? "");
  const posted = Date.parse(review.createdAt ?? "");
  const read = /^\s*(?:[*_]*\s*)?Head:[*_\s]*`?([0-9a-f]{7,40})(?![0-9a-f])/im
    .exec(body)?.[1]
    ?.toLowerCase();
  if (!read && /(^|\s)Head:/i.test(body)) {
    return (
      `The \`Head:\` line of the review summary on ${where} could not be read: it needs the full ` +
      "headRefOid at the start of its own line. Edit the summary, or review again: skill " +
      `\`review ${number} --unattended\`.`
    );
  }
  if (read) {
    if (!head.toLowerCase().startsWith(read) && !read.startsWith(head.toLowerCase())) {
      return (
        `The review summary on ${where} read ${read.slice(0, 7)}, not the head ${short}. ` +
        `Review again: skill \`review ${number} --unattended\`.`
      );
    }
  } else {
    const namesHead =
      head.length >= 7 &&
      new RegExp(`(^|[^0-9a-f])${head.slice(0, 7)}[0-9a-f]*(?![0-9a-f])`, "i").test(body);
    const after = Number.isFinite(headDate) && Number.isFinite(posted) && posted > headDate;
    if (!namesHead && !after) {
      return (
        `The review summary on ${where} is older than ${short} and does not name it: it was posted ` +
        `${review.createdAt ?? "at an unknown time"}, the head is from ${headCommit?.committedDate ?? "an unknown time"}. ` +
        `Review again: skill \`review ${number} --unattended\`.`
      );
    }
  }
  const verdict = /^\s*(?:[*_]*\s*)?Verdict:\s*(.*)$/im.exec(body)?.[1]?.trim() ?? "";
  if (!/^[*_\s]*ready\b/i.test(verdict)) {
    const said = verdict ? `"Verdict: ${verdict.slice(0, 80)}"` : "no Verdict line";
    return (
      `The review of ${where} says ${said}, not ready. Correct the open findings, push, and review ` +
      `again (skill \`finish-ticket\`, step 8); a finding that stays open puts the card in review.`
    );
  }
  return null;
}

// --- Helpers ----------------------------------------------------------------

/** Whether `name` is a local branch or a remote-tracking branch of the checkout. */
function isBranch(name, top) {
  if (!name || /^-/.test(name)) return false;
  if (run("git", ["rev-parse", "--verify", "--quiet", `refs/heads/${name}`], top).code === 0) {
    return true;
  }
  const remotes = run("git", ["for-each-ref", "--format=%(refname)", "refs/remotes"], top).out;
  return remotes.split(/\r?\n/).some((ref) => ref.endsWith(`/${name}`));
}

function programName(word) {
  return word
    .split(/[\\/]/)
    .at(-1)
    .toLowerCase()
    .replace(/\.(exe|cmd|bat)$/, "");
}

/** A switch of cmd's `start`, or its empty title. */
function isSwitch(word) {
  return word === "" || word.startsWith("/");
}

/** The value of a PowerShell expression that is one word or one path, else null. */
function simpleValue(words) {
  if (words.length === 1) return words[0];
  const paths = words.slice(1).filter((word) => !/^-/.test(word));
  if (/^join-path$/i.test(words[0] ?? "") && paths.length > 1) return paths.join("\\");
  if (/^(resolve-path|rvpa)$/i.test(words[0] ?? "") && paths.length === 1) return paths[0];
  return null;
}

/** Whether a pipe step keeps one file: `head -1`, `Select-Object -First 1`. */
function takesOne(name, args) {
  if (/^(head|tail)$/.test(name)) return /^-(n ?)?1$/.test(args.join(" "));
  return /^select(-object)?$/.test(name) && /-(first|last) 1( |$)/i.test(args.join(" "));
}

/** The command given to another shell: `bash -c "..."`, `powershell -Command ...`. */
function nestedCommand(name, args) {
  if (name === "cmd" && args.length === 2) return { text: args[1], powershell: true };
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

/** The script behind `bun run dev`: it starts the desktop app. */
const DEV_SCRIPT = /(^|[\s\\/])scripts[\\/]dev\.ts$/;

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

/** Where a search looks: its words without the pattern. */
function searchedPaths(name, args) {
  if (/grep$/.test(name)) return afterPattern(args, GREP_VALUES);
  if (/^(rg|ag|ack)$/.test(name)) return afterPattern(args, RG_VALUES);
  if (name === "findstr") return args.filter((word) => !/^\//.test(word)).slice(1);
  if (/^(sed|awk)$/.test(name)) {
    const pattern = args.findIndex((word) => !/^-/.test(word));
    return args.filter((_, at) => at !== pattern);
  }
  const paths = valuesOf(args, /^-(path|literalpath)$/i);
  const named = args.some((word) => /^-pattern$/i.test(word));
  const bare = args.filter((word, at) => !/^-/.test(word) && !/^-/.test(args[at - 1] ?? ""));
  return [...paths, ...bare.slice(named ? 0 : 1)];
}

/** The files that `git commit <file>` names. */
function commitPaths(args) {
  const values = /^-[a-zA-Z]*[mFCct]$|^--(message|file|author|date|template|trailer|cleanup)$/;
  return args.filter((word, at) => !/^-/.test(word) && !values.test(args[at - 1] ?? ""));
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

/** A file pattern that takes in most of the game data, such as `*` or `*.json`. */
function isBroad(pattern) {
  const last = pattern.split(/[\\/]/).at(-1);
  return /^\*+(\.\*)?$|^\*+\.(json|png)$|^\*+\.\{[^}]*\b(json|png)\b/.test(last);
}

/** A file pattern that names the game data's folder. */
function namesAssets(glob) {
  return /^[\\/]?(\*\*[\\/])?(nte-assets|NTE_Assets)[\\/].*[*?]/i.test(String(glob ?? ""));
}

/** Whether this is the game data's folder or something in it. */
function inAssets(target) {
  if (target === null || assets === null) return false;
  return target === assets || target.startsWith(`${assets}/`);
}

/** Whether a pattern that starts in `folder` with this first part can go into the game data. */
function reachesAssets(folder, first) {
  if (!holdsAssets(folder)) return false;
  if (first === "**") return true;
  const next = assets.slice(folder.replace(/\/$/, "").length + 1).split("/")[0];
  const pattern = String(first)
    .toLowerCase()
    .replace(/[.+^${}()|[\]\\]/g, "\\$&")
    .replace(/\*/g, ".*")
    .replace(/\?/g, ".");
  return new RegExp(`^${pattern}$`).test(next);
}

/** Whether the command names the game data's folder as one to leave out. */
function leavesAssetsOut(args) {
  const name = assets.split("/").at(-1);
  return args.some((word, at) => {
    if (!word.toLowerCase().includes(name)) return false;
    if (/^--exclude-dir=|^(-g|--i?glob=)?!/.test(word)) return true;
    return /^(--exclude-dir|-g|--i?glob|-path|-wholename|-exclude)$/i.test(args[at - 1] ?? "")
      ? /^--exclude-dir$|^-exclude$|^-(path|wholename)$/i.test(args[at - 1]) || word.startsWith("!")
      : false;
  });
}

/** Whether the folder has the game data somewhere below it. */
function holdsAssets(target) {
  if (target === null || assets === null) return false;
  return assets.startsWith(`${target.replace(/\/$/, "")}/`) && existsSync(assets);
}

function hasFolders(target) {
  try {
    return readdirSync(target, { withFileTypes: true }).some((entry) => entry.isDirectory());
  } catch {
    return false;
  }
}

function isFile(target) {
  try {
    return statSync(target).isFile();
  } catch {
    return /\.\w{2,5}$/.test(target);
  }
}

/** Kantei's own biome, when this is a checkout of it and it is installed. */
export function biomeOf(top) {
  if (!existsSync(`${top}/biome.json`) || !existsSync(`${top}/scripts/update-assets.ps1`))
    return null;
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

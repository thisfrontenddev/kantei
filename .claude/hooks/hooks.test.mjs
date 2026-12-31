// Run with: bun run test:hooks
// Commands the hooks must refuse and commands they must let through. No
// command is run: the guard only reads it. The folders are made up.

import { afterAll, describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { biomeOf, check, remind } from "./rules.mjs";

const HERE = import.meta.dir;
const PROJECT = path.resolve(HERE, "../..");
const base = mkdtempSync(path.join(tmpdir(), "kantei-hooks-"));
afterAll(() => {
  const link = path.join(base, "kantei/node_modules");
  if (existsSync(link)) unlinkSync(link);
  if (!existsSync(link)) rmSync(base, { recursive: true, force: true });
});

// A checkout, and next to it the clone of the game data that all checkouts share.
const root = path.join(base, "kantei");
const assets = path.join(base, "nte-assets");
const put = (file, text = "") => {
  mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
  writeFileSync(path.join(root, file), text);
};
put("../nte-assets/README.md");
put("../nte-assets/.git/HEAD");
put("../nte-assets/DataTable/Reaction/DT_ReactionData.json", "[]");
put("../nte-assets/UI/Skill/a.png");
put(".claude/skills/game-data/map.md");
put("scripts/update-assets.ps1");
put("crates/nte-cli/Cargo.toml");
put("apps/desktop/src-tauri/Cargo.toml");
put("apps/desktop/package.json", '{ "scripts": { "dev": "vite", "tauri": "tauri" } }');
put(
  "package.json",
  '{ "scripts": { "dev": "bun run --cwd apps/desktop tauri dev", "web:dev": "bun run --cwd apps/desktop dev" } }',
);

const env = {
  // Set by Git Bash, and not what `$_` means in a command.
  _: "C:/Program Files/Git/usr/bin/bun",
  APPDATA: "C:\\Users\\player\\AppData\\Roaming",
  USERPROFILE: "C:\\Users\\player",
  LOCALAPPDATA: "C:\\Users\\player\\AppData\\Local",
  CLAUDE_PROJECT_DIR: root,
  KANTEI_ASSETS: assets,
};
const call = (tool_name, tool_input, cwd = root) => check({ tool_name, tool_input, cwd }, env);
const slashes = root.replaceAll("\\", "/");
// The game data as Bash and as PowerShell name it, and the folder above it.
const A = assets.replaceAll("\\", "/");
const W = assets.replaceAll("/", "\\");
const ABOVE = base.replaceAll("\\", "/");

function shell(tool, refused, allowed) {
  describe(tool, () => {
    for (const command of refused) {
      test(`refuses ${command}`, () => expect(call(tool, { command })).toBeString());
    }
    for (const command of allowed) {
      test(`allows ${command}`, () => expect(call(tool, { command })).toBeNull());
    }
  });
}

const NTE = "cargo run -q -p nte-cli --";

describe("searches over the game data", () => {
  shell(
    "Bash",
    [
      `grep -rn Zankou ${A}/`,
      `grep -rn Zankou ${ABOVE}`,
      "grep -rn Zankou ..",
      "cd .. && grep -r Zankou",
      `grep -rn Zankou ${A}/DataTable`,
      'grep -rn Zankou "$KANTEI_ASSETS/DataTable"',
      `cd ${A} && grep -rl Zankou . | head`,
      "cd ../nte-assets && grep -r Zankou",
      `grep Zankou ${A}/DataTable/Reaction/*.json`,
      `cat ${A}/DataTable/Reaction/*.json | head -5`,
      `rg Zankou ${A}`,
      "rg Zankou ..",
      "rg --no-ignore Zankou ..",
      "rg -g 'nte-assets/**' Zankou ..",
      "cd .. && find . -type f",
      `find ${A} -name '*Reaction*'`,
      `find ${ABOVE} -name '*.json'`,
      `ls -R ${A}`,
      `cd ${A} && git grep Zankou`,
      `git -C ${A} grep Zankou`,
      `D=${A}; grep -r Zankou "$D/UI"`,
      `bash -c "grep -r Zankou ${A}"`,
      `echo $(find ${A} -type f | wc -l)`,
      `tree ${A}`,
      "tree ..",
      // A wildcard in the folder above.
      `grep -r Zankou ${ABOVE}/*`,
      `grep -r Zankou ${ABOVE}/nte-*`,
      `rg Zankou ${ABOVE}/nte-a*/DataTable`,
      `grep Zankou ${ABOVE}/*/DataTable/Reaction/*.json`,
      // The folder's name as the words to look for leaves nothing out.
      `rg nte-assets ${ABOVE}`,
      "grep -rn 'nte-assets' ..",
    ],
    [
      `${NTE} tables --find "reaction element"`,
      `${NTE} tables --describe Reaction/DT_ReactionData --row 1`,
      `head -50 ${A}/DataTable/Reaction/DT_ReactionData.json`,
      `grep -n Zankou ${A}/DataTable/Reaction/DT_ReactionData.json`,
      "cat .claude/skills/game-data/map.md",
      `ls ${A}/DataTable/Reaction`,
      `git -C ${A} log -1 --format=%H`,
      // The project holds no game data: all of it may be searched.
      "grep -rn Zankou .",
      "grep -r Zankou",
      "grep -rn Zankou crates apps",
      "rg Zankou",
      "rg --no-ignore Zankou",
      "find . -type f",
      "find . -name '*.json'",
      "git grep Zankou",
      "git grep Zankou -- crates",
      `git -C ${slashes} grep Zankou`,
      `grep -rn --include='*.rs' Zankou ${ABOVE}`,
      `grep -rn --exclude-dir=nte-assets Zankou ${ABOVE}`,
      "grep -rn 'NTE_Assets' README.md crates",
      "rg 'nte-assets/' README.md",
      "rg -g '!nte-assets/**' Zankou ..",
      `find ${ABOVE} -path ./nte-assets -prune -o -type f -print`,
      `find ${ABOVE} -maxdepth 2 -type d`,
      "find crates -type f",
      `grep -r Zankou ${ABOVE}/kan*`,
      `grep Zankou ${ABOVE}/*/README.md`,
      "cd .. && git grep Zankou",
      "git log --oneline | grep -i nte-assets",
      "cargo test 2>&1 | grep -E 'FAILED|nte-assets'",
      `git commit -m 'Do not grep -r ${A}/*'`,
      `git commit -F - <<'MSG'\nfind ${A} -type f; grep -r x ${A}/\nMSG`,
      `cat > notes.md <<EOF\ngrep -r Zankou ${A}/\nEOF`,
      "(cd crates && grep -r Zankou .); ls",
      "ls -la && wc -l README.md",
    ],
  );
  shell(
    "PowerShell",
    [
      `Get-ChildItem -Recurse ${W}`,
      "Get-ChildItem -Recurse ..",
      "Set-Location ..; Get-ChildItem -Recurse",
      `gci ${W} -Recurse -Filter *.json | Select-String Zankou`,
      `ls -r ${W}\\UI`,
      `Select-String -Path ${W}\\DataTable\\Reaction\\*.json -Pattern Zankou`,
      `Get-Content ${W}\\DataTable\\Reaction\\*.json`,
      `$d = '${W}'; Get-ChildItem $d -Recurse`,
      "Get-ChildItem $env:KANTEI_ASSETS -Recurse",
      `Set-Location ${W}; Get-ChildItem -Recurse -File`,
      `findstr /s Zankou ${W}\\*.json`,
      `Get-ChildItem -Path "${W}" -Recurse | Measure-Object`,
      `rg Zankou ${W}`,
      "Get-ChildItem ..\\* -Recurse",
      "Select-String -Path ..\\*\\*\\*\\*.json -Pattern x",
    ],
    [
      `${NTE} tables --text "support skill"`,
      `Get-Content ${W}\\DataTable\\Reaction\\DT_ReactionData.json -TotalCount 40`,
      `Select-String -Path ${W}\\DataTable\\Reaction\\DT_ReactionData.json -Pattern Fire`,
      `Get-ChildItem ${W}`,
      "Get-ChildItem -Recurse",
      "Get-ChildItem crates -Recurse",
      "Get-ChildItem .. -Recurse -Filter *.rs",
      "Get-ChildItem .. -Recurse -Depth 1",
      "Select-String -Path README.md -Pattern 'NTE_Assets'",
      ".\\scripts\\update-assets.ps1",
      `git commit -m @'\nGet-ChildItem -Recurse ${W}\n'@`,
      "Get-Process | Select-String nte-assets",
    ],
  );
  test("the search tools", () => {
    const file = path.join(assets, "DataTable", "Reaction", "DT_ReactionData.json");
    expect(call("Grep", { pattern: "x", path: assets })).toBeString();
    expect(call("Grep", { pattern: "x", path: base, glob: "nte-assets/**/*.json" })).toBeString();
    expect(call("Glob", { pattern: "nte-assets/**/*.png", path: base })).toBeString();
    expect(call("Glob", { pattern: "**/*.json", path: assets })).toBeString();
    expect(call("Glob", { pattern: "**/*", path: base })).toBeString();
    expect(call("Glob", { pattern: "**/*.json", path: base })).toBeString();
    // The folder above, searched whole or through a wildcard.
    expect(call("Grep", { pattern: "x", path: base })).toBeString();
    expect(call("Grep", { pattern: "x", path: base, glob: "*.json" })).toBeString();
    expect(call("Grep", { pattern: "x", path: ".." })).toBeString();
    expect(call("Glob", { pattern: "nte-*/**/*.json", path: base })).toBeString();
    expect(call("Glob", { pattern: "*/**/*.json", path: base })).toBeString();
    expect(call("Glob", { pattern: "*/DataTable/**/*.json", path: base })).toBeString();
    expect(call("Grep", { pattern: "x", path: base, glob: "*.rs" })).toBeNull();
    expect(call("Glob", { pattern: "kan*/**/*.json", path: base })).toBeNull();
    expect(call("Grep", { pattern: "x", path: file })).toBeNull();
    expect(call("Grep", { pattern: "nte-assets/" })).toBeNull();
    expect(call("Grep", { pattern: "x", glob: "*.rs" })).toBeNull();
    expect(call("Read", { file_path: file })).toBeNull();
    // The project itself holds no game data.
    expect(call("Glob", { pattern: "**/*" })).toBeNull();
    expect(call("Glob", { pattern: "**/*.json" })).toBeNull();
    expect(call("Glob", { pattern: "**/*.rs", path: base })).toBeNull();
    expect(call("Glob", { pattern: "crates/**/*.json" })).toBeNull();
    expect(call("Glob", { pattern: `${A}/DataTable/Reaction/*` })).toBeNull();
  });
  test("without KANTEI_ASSETS it is Projects/nte-assets in the home folder", () => {
    const usual = { ...env, KANTEI_ASSETS: "" };
    const bash = (command) =>
      check({ tool_name: "Bash", tool_input: { command }, cwd: root }, usual);
    expect(bash("grep -rn Zankou ~/Projects/nte-assets/DataTable")).toBeString();
    expect(bash("ls -R /c/Users/player/Projects/nte-assets")).toBeString();
    expect(bash('find "$HOME/Projects/nte-assets" -type f')).toBeString();
    expect(bash("head -5 ~/Projects/nte-assets/README.md")).toBeNull();
    const tool = (tool_name, tool_input) => check({ tool_name, tool_input, cwd: root }, usual);
    const usualFolder = "C:\\Users\\player\\Projects\\nte-assets";
    const file = `${usualFolder}\\DataTable\\Reaction\\DT_ReactionData.json`;
    expect(tool("Read", { file_path: file })).toBeNull();
    expect(tool("Grep", { pattern: "x", path: file })).toBeNull();
    expect(tool("Grep", { pattern: "x", path: usualFolder })).toBeString();
    expect(tool("Glob", { pattern: "**/*.json", path: usualFolder })).toBeString();
    expect(tool("Edit", { file_path: file })).toBeString();
    expect(tool("Write", { file_path: `${usualFolder}\\notes.md`, content: "" })).toBeString();
    // The made-up one is then a folder like any other.
    expect(bash(`grep -rn Zankou ${A}`)).toBeNull();
  });
});

describe("the installed app's data", () => {
  shell(
    "Bash",
    [
      'sqlite3 "$APPDATA/dev.kantei.desktop/companion.sqlite" .tables',
      "sqlite3 'file:/c/Users/player/AppData/Roaming/dev.kantei.desktop/companion.sqlite?mode=ro' .tables",
      'cp "$APPDATA/dev.kantei.desktop/companion.sqlite" data/test/',
      "cp -r ~/AppData/Roaming/dev.kantei.desktop data/test",
      "rm -rf /c/Users/player/AppData/Roaming/dev.kantei.desktop",
      'cd "$APPDATA/dev.kantei.desktop" && sqlite3 companion.sqlite .tables',
      'cat "$APPDATA/dev.kantei.desktop/app-errors.log"',
      'echo x > "$APPDATA/dev.kantei.desktop/app.sqlite"',
      `python -c "import sqlite3; sqlite3.connect(r'C:\\Users\\player\\AppData\\Roaming\\dev.kantei.desktop\\companion.sqlite')"`,
      "python - <<'EOF'\nimport os, sqlite3\nsqlite3.connect(os.path.join(os.environ['APPDATA'], 'dev.kantei.desktop', 'companion.sqlite'))\nEOF",
      `${NTE} log`,
      `${NTE} log 12 --json out.json`,
      `${NTE} pulls`,
      `${NTE} pulls --limit 5`,
      `${NTE} sessions`,
      `${NTE} inspect a.pcap`,
      `${NTE} --data-dir "$APPDATA/dev.kantei.desktop" log`,
      `KANTEI_DATA_DIR="$APPDATA/dev.kantei.desktop" ${NTE} log`,
      "./target/release/nte.exe sessions",
      `${NTE} hits "$APPDATA/dev.kantei.desktop/captures/a.pcap"`,
      "bun run dev",
      "cd apps/desktop && bun run tauri dev",
      "./target/release/kantei.exe",
      "cargo run -p kantei",
    ],
    [
      'tail -n 20 "$APPDATA/dev.kantei.desktop/app.log"',
      'cd "$APPDATA/dev.kantei.desktop" && tail -n 20 app.log',
      'ls -la "$APPDATA/dev.kantei.desktop"',
      'sha256sum "$APPDATA/dev.kantei.desktop/companion.sqlite"',
      "grep -rn 'dev.kantei.desktop/companion.sqlite' README.md crates",
      "sqlite3 data/test/companion.sqlite .tables",
      `${NTE} --data-dir data/test log`,
      `${NTE} log 3 --data-dir=data/test`,
      `KANTEI_DATA_DIR=data/test ${NTE} sessions`,
      `export KANTEI_DATA_DIR=data/test; ${NTE} log`,
      `${NTE} fights a.pcap`,
      `${NTE} hits a.pcap --fight 2`,
      `${NTE} calls a.pcap`,
      `${NTE} pulls a.pcap`,
      `${NTE} kit Zankou`,
      `${NTE} doctor`,
      `${NTE} log --help`,
      "powershell -NoProfile -File scripts/refresh-test-data.ps1",
      "bun run web:dev",
      "cd apps/desktop && bun run dev",
      "KANTEI_DATA_DIR=data/test bun run dev",
      "bun run --cwd apps/desktop tauri build --no-bundle",
      "sha256sum target/release/kantei.exe",
      "cargo test -p nte-cli",
      "git commit -m 'Read dev.kantei.desktop/companion.sqlite only through the copy'",
    ],
  );
  shell(
    "PowerShell",
    [
      'Copy-Item "$env:APPDATA\\dev.kantei.desktop\\companion.sqlite" data\\test',
      '$db = "$env:APPDATA\\dev.kantei.desktop\\companion.sqlite"; sqlite3 $db .tables',
      "Get-Content (Join-Path $env:APPDATA 'dev.kantei.desktop\\companion.sqlite')",
      "Remove-Item -Recurse $env:APPDATA\\dev.kantei.desktop\\captures",
      `${NTE} log`,
      `$env:KANTEI_DATA_DIR = "$env:APPDATA\\dev.kantei.desktop"; ${NTE} log`,
      "Start-Process .\\target\\release\\kantei.exe",
      "& .\\target\\release\\nte.exe sessions",
      "bun run dev",
      "cmd /c copy C:\\Users\\player\\AppData\\Roaming\\dev.kantei.desktop\\companion.sqlite x",
    ],
    [
      'Get-Content "$env:APPDATA\\dev.kantei.desktop\\app.log" -Tail 20',
      "$log = Join-Path $env:APPDATA 'dev.kantei.desktop\\app.log'; Get-Content $log -Tail 5",
      "Get-ChildItem $env:APPDATA\\dev.kantei.desktop",
      "Test-Path $env:APPDATA\\dev.kantei.desktop\\companion.sqlite",
      ".\\scripts\\refresh-test-data.ps1 -Captures 2 -Videos 1",
      ".\\scripts\\start-test-app.ps1",
      `$env:KANTEI_DATA_DIR = 'data\\test'; ${NTE} log`,
      `${NTE} --data-dir data\\test pulls`,
      "powershell -NoProfile -ExecutionPolicy Bypass -File .\\scripts\\update.ps1",
      "Get-FileHash $env:LOCALAPPDATA\\Programs\\Kantei\\kantei.exe, target\\release\\kantei.exe",
      "Get-Content data\\test\\companion.sqlite -TotalCount 1",
    ],
  );
  test("the file tools", () => {
    const data = "C:\\Users\\player\\AppData\\Roaming\\dev.kantei.desktop";
    expect(call("Read", { file_path: `${data}\\companion.sqlite` })).toBeString();
    expect(call("Read", { file_path: `${data}\\captures\\a.pcap` })).toBeString();
    expect(call("Write", { file_path: `${data}\\app.log`, content: "" })).toBeString();
    expect(call("Grep", { pattern: "x", path: data })).toBeString();
    expect(call("Read", { file_path: `${data}\\app.log` })).toBeNull();
    expect(call("Grep", { pattern: "x", path: `${data}\\app.log` })).toBeNull();
    expect(call("Read", { file_path: path.join(root, "data/test/a.json") })).toBeNull();
  });
});

describe("listings piped into something that opens the files", () => {
  const data = "$APPDATA/dev.kantei.desktop";
  const folder = `${A}/DataTable/Reaction`;
  shell(
    "Bash",
    [
      `ls "${data}/captures" | xargs cat`,
      `ls "${data}"/captures/*.pcap | head -3 | xargs -I {} cp {} data/test/`,
      `ls -d "${data}"/captures/* | xargs -n 1 sh -c 'cat "$0"'`,
      `ls "${data}/captures" | while read -r f; do cat "$f"; done`,
      `find "${data}/captures" -name '*.pcap' | while read f; do ${NTE} hits "$f"; done`,
      `find "${data}/captures" -name '*.pcap' -exec cat {} +`,
      `find "${data}" -type f -print0 | xargs -0 grep -l Zankou`,
      `cd "${data}/captures" && ls | xargs cat`,
      `ls ${folder} | xargs cat`,
      `ls ${folder}/*.json | xargs grep Zankou`,
      `find ${folder} -maxdepth 1 -exec grep Zankou {} +`,
      `ls ${folder} | while read f; do cat "${folder}/$f"; done`,
    ],
    [
      `ls "${data}/captures" | wc -l`,
      `ls -t "${data}/captures" | sort | head -5`,
      `ls "${data}/captures" | grep 2026-12`,
      `ls "${data}/captures" | cat`,
      `ls "${data}"/captures/* | xargs du -ch | tail -1`,
      `ls "${data}/captures" | while read f; do echo "$f"; done | sort`,
      `ls "${data}/captures"; cat README.md`,
      `ls "${data}/captures" | wc -l; for f in a b; do cat "$f"; done`,
      `ls "${data}/app.log" | xargs tail -5`,
      `find "${data}" -type f | sort`,
      `ls ${folder} | head`,
      `ls ${folder}/DT_ReactionData.json | xargs head -5`,
      "ls crates | xargs cat",
      "find crates -name '*.rs' | xargs grep -n Zankou",
      "find crates -name '*.rs' -exec cat {} +",
      'ls data/test/captures | while read f; do cat "$f"; done',
    ],
  );
  const windows = "$env:APPDATA\\dev.kantei.desktop";
  const table = `${W}\\DataTable\\Reaction`;
  shell(
    "PowerShell",
    [
      `gci ${windows}\\captures | % { Get-Content $_ }`,
      `gci ${windows}\\captures | ForEach-Object { gc $_.FullName -TotalCount 1 }`,
      `Get-ChildItem ${windows}\\captures | foreach { Copy-Item $_ data\\test }`,
      `Get-ChildItem ${windows}\\captures | Sort-Object Length | Select-Object -First 1 | Get-Content`,
      `gci ${windows}\\recordings | Copy-Item -Destination data\\test`,
      `gci ${windows} | Select-String Zankou`,
      `ls ${windows} | cat`,
      `gci ${windows}\\captures | ? { $_.Length -gt 1 } | sls Zankou`,
      `gci ${windows}\\captures | % { $n = $_.Name; ${NTE} hits $_.FullName }`,
      `gci ${table} | Select-String Zankou`,
      `gci ${table} -Filter *.json | % { Get-Content $_.FullName }`,
      `powershell -Command "gci '${windows}\\captures' | gc"`,
    ],
    [
      `gci ${windows}\\captures | Sort-Object Length | Select-Object -First 5`,
      `gci ${windows}\\captures | Measure-Object Length -Sum`,
      `gci ${windows}\\captures | % { $_.Name }`,
      `gci ${windows}\\captures | % { $_.Name } | Select-String 2026`,
      `gci ${windows}\\captures -Name | Select-String 2026`,
      `gci ${windows}\\captures | Where-Object { $_.Length -gt 1MB } | Format-Table Name`,
      `gci ${windows}\\captures | Select-Object Name, @{n='MB';e={$_.Length/1MB}}`,
      `gci ${windows}\\captures | Get-FileHash`,
      `gci ${windows}\\captures; Get-Content README.md`,
      `gci ${windows}\\app.log | Get-Content -Tail 5`,
      `gci ${windows} -Filter app.log | Get-Content -Tail 5`,
      `gci ${table} | Select-Object Name`,
      "gci crates -Recurse -Filter *.rs | Select-String Zankou",
      "gci data\\test\\captures | % { Get-Content $_ }",
    ],
  );
});

describe("found in review", () => {
  const data = "$APPDATA/dev.kantei.desktop";
  const newest = `$(ls -t "${data}/captures"/*.pcap | head -1)`;
  shell(
    "Bash",
    [
      "cargo run -- log",
      "cargo run -qp nte-cli -- log",
      "cd crates/nte-cli && cargo run -q -- log",
      "cargo run -q --manifest-path crates/nte-cli/Cargo.toml -- log",
      "cd apps/desktop/src-tauri && cargo run",
      `nice -n 10 ${NTE} log`,
      `cmd //c start //low //b //wait ${NTE} log`,
      'cmd /c "cargo run -q -p nte-cli -- log"',
      'cd "$HOME/AppData/Roaming/dev.kantei.desktop" && sqlite3 companion.sqlite .schema',
      `ls ${A}/UI/*`,
      `ls ${A}/*/*`,
      `du -a ${A}`,
      `cmd /c dir /s /b ${A}`,
      `powershell -Command "ls -r ${W}"`,
      `cp "${newest}" data/test/`,
      `${NTE} hits "${newest}"`,
      `for f in $(ls "${data}/captures"); do cat "$f"; done`,
      'cat "$SOMEWHERE/dev.kantei.desktop/companion.sqlite"',
      `python -c "import os; open(f\\"{os.environ['APPDATA']}/dev.kantei.desktop/companion.sqlite\\")"`,
      `echo hi > "${data}/app.log"`,
      `rm "${data}/app.log"`,
      `git commit --dry-run -m "$(cat <<'EOF'\nDon't open it\nEOF\n)" && ${NTE} log`,
    ],
    [
      "cargo run -- fights a.pcap",
      "cargo run -- --data-dir data/test log",
      "cargo run --example log",
      "cargo test run log",
      `nice ${NTE} kit Zankou`,
      `cmd //c start //low //b //wait ${NTE} fights a.pcap`,
      `ls ${A}/DataTable/Reaction/*`,
      `ls -d ${A}/UI/*`,
      `du -sh ${A}`,
      `ls ${A}/DataTable/Reaction | head -1 | xargs -I{} head -c 300 ${A}/DataTable/Reaction/{}`,
      `echo "${newest}"`,
      `echo "$(ls "${data}/captures" | wc -l) captures"`,
      `while read -r line; do echo "$line"; done < "${data}/app.log"`,
      "rg -I open_engine",
      "rg -n -g '*.rs' 'dev.kantei.desktop/captures'",
      'rm -rf "$LOCALAPPDATA/dev.kantei.desktop/EBWebView"',
      `explorer.exe "${data}"`,
      'cat "$HOME/notes.txt"',
      // Made-up folders of the same name, and texts about the real one.
      'W=$(cygpath -w x); bun tools/mk.ts "$W/fake/dev.kantei.desktop/companion.sqlite"',
      'rm -rf "$W/fake/Roaming/dev.kantei.desktop/captures"',
      'bun -e "open(process.argv[1])" "$W/fake/dev.kantei.desktop/companion.sqlite"',
      `python - <<'E'\nold = r"%APPDATA%\\dev.kantei.desktop\\captures"\nE`,
      `python - <<'E'\nnew = 'join(base, "dev.kantei.desktop", "companion.sqlite")'\nE`,
      `git commit --dry-run -m "$(cat <<'EOF'\nDon't (yet) run nte log\nEOF\n)" && ls`,
    ],
  );
  shell(
    "PowerShell",
    [
      "Start-Process cargo -ArgumentList 'run -q -p nte-cli -- log' -Wait",
      "Start-Process -FilePath cargo -ArgumentList 'run','-q','-p','nte-cli','--','log'",
      'Copy-Item "$HOME\\AppData\\Roaming\\dev.kantei.desktop\\companion.sqlite" data\\test',
      `Get-ChildItem ${W} -Depth 3`,
      `Get-ChildItem ${W}\\*\\*`,
      "$d = Join-Path $env:APPDATA 'dev.kantei.desktop'; Copy-Item (Join-Path $d 'companion.sqlite') data\\test",
      "(Get-ChildItem $env:APPDATA\\dev.kantei.desktop\\captures)[-1] | Get-Content -TotalCount 1",
      "Clear-Content $env:APPDATA\\dev.kantei.desktop\\app.log",
      "Select-String -Path $env:APPDATA\\dev.kantei.desktop\\names.json -Pattern x",
      `$env:KANTEI_DATA_DIR = (Join-Path $env:APPDATA 'dev.kantei.desktop'); ${NTE} log`,
    ],
    [
      `$env:KANTEI_DATA_DIR = (Resolve-Path data\\test).Path; ${NTE} log`,
      `$env:KANTEI_DATA_DIR = Join-Path $PWD 'data\\test'; ${NTE} log`,
      `Get-ChildItem ${W}\\DataTable\\Reaction | Sort-Object Length | Select-Object -Last 1 | Get-Content -TotalCount 5`,
      "Invoke-Item $env:APPDATA\\dev.kantei.desktop",
      "Start-Process $env:APPDATA\\dev.kantei.desktop",
      "Start-Process notepad README.md",
      `<# old:\nGet-ChildItem -Recurse ${W}\n#> Get-ChildItem crates`,
      "$d = Join-Path $env:APPDATA 'dev.kantei.desktop'; Get-Content (Join-Path $d 'app.log') -Tail 5",
      "(Get-Content README.md)[0] | Select-String Kantei",
    ],
  );
  test("the game data is not edited, and Monitor is read as Bash", () => {
    const file = path.join(assets, "README.md");
    expect(call("Edit", { file_path: file })).toBeString();
    expect(call("Write", { file_path: path.join(assets, "CLAUDE.md"), content: "" })).toBeString();
    const map = path.join(root, ".claude/skills/game-data/map.md");
    expect(call("Edit", { file_path: map })).toBeNull();
    expect(call("Monitor", { command: `grep -r x ${A}` })).toBeString();
  });
  describe("commands do not change the game data either", () => {
    const one = `${A}/DataTable/Reaction/DT_ReactionData.json`;
    shell(
      "Bash",
      [
        `rm -rf ${A}`,
        `rm ${one}`,
        `sed -i s/a/b/ ${one}`,
        `echo x > ${one}`,
        `echo x >> ${A}/notes.md`,
        `mv ${one} ${one}.old`,
        `cp README.md ${A}/README.md`,
        `cd ${A} && rm README.md`,
        `git -C ${A} reset --hard HEAD~1`,
        `git -C ${A} clean -fdx`,
        `cd ${A} && git checkout -- .`,
      ],
      [
        `cp ${one} data/test/`,
        `sed -n 1,5p ${one}`,
        `git -C ${A} status --porcelain`,
        `git -C ${A} fetch origin main`,
        `git -C ${A} remote -v`,
        "git reset --hard HEAD~1",
        "rm -rf target/tmp",
        "echo x > notes.md",
      ],
    );
    shell(
      "PowerShell",
      [
        `Remove-Item -Recurse -Force ${W}`,
        `Set-Content ${W}\\README.md x`,
        `'x' | Out-File ${W}\\notes.md`,
        `Move-Item ${W}\\README.md ${W}\\R.md`,
        `Copy-Item README.md -Destination ${W}`,
      ],
      [`Copy-Item ${W}\\README.md data\\test`, "Remove-Item -Recurse target\\tmp"],
    );
    expect(call("Monitor", { ws: { url: "wss://example.com" } })).toBeNull();
  });
});

describe("commits", () => {
  const git = (...args) => {
    const done = spawnSync("git", args, { cwd: root, encoding: "utf8" });
    if (done.status !== 0) throw new Error(done.stderr);
  };
  const commit = (command, tool = "Bash") => call(tool, { command });

  test("refuse data files, wherever they were added", () => {
    git("init", "-q");
    git("config", "user.email", "test@example.invalid");
    git("config", "user.name", "Test");
    put("src.txt", "one");
    put("fight.mkv");
    put("app.log");
    put("companion.sqlite");
    put("crates/nte-capture/fixtures/small.pcap");
    git("add", "src.txt", "crates");
    expect(commit("git commit -m 'Fine'")).toBeNull();
    expect(commit("git add src.txt && git commit -m 'About app.log'")).toBeNull();
    for (const tool of ["Bash", "PowerShell"]) {
      expect(commit("git add fight.mkv; git commit -m x", tool)).toContain("fight.mkv");
      expect(commit("git add -A; git commit -m x", tool)).toContain("companion.sqlite");
    }
    expect(commit('git add "$PWD/app.log" && git commit -m x')).toContain("app.log");
    git("add", "app.log");
    expect(commit("git commit -m x")).toContain("app.log");
    expect(commit(`cd / && git -C "${slashes}" commit -m x`)).toContain("app.log");
    git("commit", "-qm", "x");
    put("app.log", "more");
    expect(commit("git commit -m x")).toBeNull();
    expect(commit("git commit -am x")).toContain("app.log");
    git("rm", "-qf", "app.log");
    expect(commit("git commit -m 'Remove the log'")).toBeNull();
  });

  const biome = biomeOf(PROJECT.replaceAll("\\", "/"));
  test.skipIf(!biome)("wait for the lint, and an edited file is formatted", () => {
    // A link, taken away again before the folder is deleted.
    symlinkSync(path.join(PROJECT, "node_modules"), path.join(root, "node_modules"), "junction");
    put("biome.json", '{ "files": { "includes": ["src/**"] } }\n');
    put("src/bad.js", "export  const a = 1\n");
    // Not part of the commit: somebody else's.
    expect(commit("git add src.txt && git commit -m x")).toBeNull();
    git("add", "src/bad.js");
    expect(commit("git commit -m x")).toContain("lint fails");
    expect(commit("bun run lint; git commit -m x")).toContain("lint fails");
    expect(commit("git add biome.json && git commit -m x")).toContain("lint fails");
    expect(commit("bun run format && git commit -m x")).toBeNull();

    const file = path.join(root, "src/bad.js");
    const edit = hook("format.mjs", { tool_name: "Edit", tool_input: { file_path: file } });
    expect([edit.status, edit.stderr]).toEqual([0, ""]);
    expect(readFileSync(file, "utf8")).toBe("export const a = 1;\n");
    expect(commit("git commit -m x")).toBeNull();

    put("src/notes.md", "* one\n* two\n");
    const notes = path.join(root, "src/notes.md");
    hook("format.mjs", { tool_name: "Write", tool_input: { file_path: notes } });
    expect(readFileSync(notes, "utf8")).toBe("- one\n- two\n");

    put("src/bad.js", "export const = ;\n");
    const broken = hook("format.mjs", { tool_name: "Edit", tool_input: { file_path: file } });
    expect(broken.status).toBe(2);
    expect(broken.stderr).toContain("could not format");
  });
});

function hook(script, input) {
  return spawnSync("bun", [path.join(HERE, script)], {
    input: typeof input === "string" ? input : JSON.stringify(input),
    encoding: "utf8",
    env: { ...process.env, ...env },
  });
}

describe("the scripts", () => {
  test("a refusal has the form Claude Code reads", () => {
    const done = hook("guard.mjs", {
      tool_name: "Bash",
      tool_input: { command: `grep -r x ${A}` },
      cwd: root,
    });
    expect(done.status).toBe(0);
    const answer = JSON.parse(done.stdout).hookSpecificOutput;
    expect(answer.hookEventName).toBe("PreToolUse");
    expect(answer.permissionDecision).toBe("deny");
    expect(answer.permissionDecisionReason).toContain("nte-cli -- tables");
  });
  test("a call that is fine gets no answer", () => {
    const done = hook("guard.mjs", { tool_name: "Bash", tool_input: { command: "ls" }, cwd: root });
    expect([done.status, done.stdout]).toEqual([0, ""]);
  });
  test("an edit of a CLAUDE.md gets a reminder and no decision", () => {
    for (const file of ["CLAUDE.md", "crates/CLAUDE.md", "apps/desktop/CLAUDE.md"]) {
      for (const tool_name of ["Edit", "Write"]) {
        const done = hook("guard.mjs", {
          tool_name,
          tool_input: { file_path: path.join(root, file) },
          cwd: root,
        });
        expect(done.status).toBe(0);
        const answer = JSON.parse(done.stdout).hookSpecificOutput;
        expect(answer.hookEventName).toBe("PreToolUse");
        expect(answer.additionalContext).toContain("write-claude-md");
        expect(answer.permissionDecision).toBeUndefined();
      }
    }
    // Windows opens these as the same file, so the case does not count.
    for (const file_path of ["C:\\x\\CLAUDE.md", "claude.md", "docs/Claude.md"]) {
      expect(remind({ tool_name: "Edit", tool_input: { file_path } })).toBeString();
    }
  });
  test("other files and other tools get no reminder", () => {
    const quiet = [
      ["Read", "CLAUDE.md"],
      ["Grep", "CLAUDE.md"],
      ["Edit", "README.md"],
      ["Edit", "docs/NOT-CLAUDE.md"],
      ["Write", "CLAUDE.md.bak"],
      ["Edit", ".claude/skills/write-claude-md/SKILL.md"],
    ];
    for (const [tool_name, file] of quiet) {
      const tool_input = { file_path: path.join(root, file), path: path.join(root, file) };
      expect(remind({ tool_name, tool_input })).toBeNull();
      const done = hook("guard.mjs", { tool_name, tool_input, cwd: root });
      expect([done.status, done.stdout]).toEqual([0, ""]);
    }
  });
  test("a refused edit gets the refusal, not the reminder", () => {
    const done = hook("guard.mjs", {
      tool_name: "Write",
      tool_input: { file_path: path.join(assets, "CLAUDE.md") },
      cwd: root,
    });
    const answer = JSON.parse(done.stdout).hookSpecificOutput;
    expect(answer.permissionDecision).toBe("deny");
    expect(answer.additionalContext).toBeUndefined();
  });
  test("a hook that fails does not refuse", () => {
    for (const script of ["guard.mjs", "format.mjs"]) {
      const done = hook(script, "not json");
      expect([done.status, done.stdout]).toEqual([1, ""]);
    }
  });
});

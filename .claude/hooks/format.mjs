// After an edit (PostToolUse): let biome format the file and sort its
// imports. Lint rules wait for the commit, so that a half-done change (an
// import whose use comes with the next edit) is left alone.

import { existsSync } from "node:fs";
import path from "node:path";
import { biomeOf, biomeProblems } from "./rules.mjs";

const FORMATTED = /\.([cm]?[jt]sx?|jsonc?|css|html|md|ya?ml)$/i;

try {
  const input = JSON.parse(await Bun.stdin.text());
  const file = String(input.tool_input?.file_path ?? "");
  if (FORMATTED.test(file) && existsSync(file)) {
    let top = path.dirname(file);
    while (!existsSync(path.join(top, "biome.json")) && top !== path.dirname(top)) {
      top = path.dirname(top);
    }
    const biome = biomeOf(top);
    if (biome) {
      const flags = ["--write", "--linter-enabled=false", "--no-errors-on-unmatched"];
      const problems = biomeProblems(biome, [...flags, file], top);
      if (problems) {
        console.error(`biome could not format ${file}:\n${problems}`);
        // Exit code 2 shows the message to Claude; the edit stays.
        process.exitCode = 2;
      }
    }
  }
} catch (error) {
  console.error(`The format hook failed; the edit stays as it is: ${error?.stack ?? error}`);
  process.exitCode = 1;
}

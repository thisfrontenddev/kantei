---
name: write-claude-md
description: Rules for a change to a CLAUDE.md file. Use before you create, edit or shorten any CLAUDE.md - the root one or one in a subfolder - and when the user says "add this to CLAUDE.md", "remember this rule" or "update the project instructions".
---

# Write a CLAUDE.md

An agent reads a `CLAUDE.md` in every session. Each line costs tokens in
every session, so each line must be necessary.

## Rules

| Rule | Source |
| --- | --- |
| Keep the file below 200 lines. The root file of this project aims at about 80. | Anthropic docs, memory page: "target under 200 lines per CLAUDE.md file" (read 2026-12-30) |
| Write only what an agent cannot find in the code. Give exact commands. Do not describe the architecture or the file layout. | Anthropic docs, best practices: "Only write down what Claude can't find by reading the repo" (read 2026-12-30) |
| Add a rule only after a mistake that occurred, or after the user corrected the same thing two times. Remove old rules often. | Boris Cherny, 2025-12-13: "keep it under 1k tokens or so" |
| Put a procedure of several steps in a skill. Put a rule that must always be true in a hook. Then the file needs one line for it, or none. | Anthropic docs, memory and best practices pages (read 2026-12-30) |
| Do not use capital letters for emphasis. Do not write two rules that disagree. | Anthropic docs, memory and best practices pages (read 2026-12-30) |
| Context files do not generally increase the success rate, and they increase the inference cost by more than 20%. Thus delete a line that changes nothing. | arXiv 2602.11988, 2026-02 |
| Write in Simplified Technical English. Use the skill `asd-ste100`. | User decision, 2026-12-30 |
| Do not write rules for reply length or reading style. The user's own `~/.claude/CLAUDE.md` contains them. | User decision, 2026-12-30 |

## Procedure

1. Read the full file before you change it.
2. Find where the new text belongs: this file, a skill, a hook or the README.
3. Make the change. Delete a line if the new line replaces it.
4. Count the lines: `wc -l <file>`.
5. Make sure that each skill, file and command that the file names exists.
6. Run `bun run check`.
7. Tell the user the line count and each line that you deleted.

## Other CLAUDE.md files

- `scripts/update-assets.ps1` writes the map of the game data,
  `.claude/skills/game-data/map.md`. To change that file, change the script.
- A `CLAUDE.md` in a subfolder contains only rules for that subfolder.

The guard hook (`.claude/hooks/rules.mjs`, `remind`) names this skill when an
agent edits or writes a file with the name `CLAUDE.md`. The hook does not
refuse the edit.

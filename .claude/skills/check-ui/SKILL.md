---
name: check-ui
description: Check a change to Kantei's pages, first with made-up data in the browser preview and then with the copy of the real data, before calling it done. Use after any edit under apps/desktop/src that changes what a page looks like, and before a commit of such a change.
---

# Check the pages

Read `apps/desktop/DESIGN.md` first: it holds the colors, the fonts, the
32px margin and the rules below in full.

1. **Start the preview:** the `web-preview` entry of `.claude/launch.json`
   (`bun run web:dev`). Vite prints the address: port 1420, or the next free
   one when another worktree has it. All data there is made up. The address
   chooses the set of fights: `/?seed=empty`, `quiet` (no damage), `short`,
   `long`, `crowd` (over fifty enemies), `gaps` (missing values); without it,
   one of each kind.
2. **Look at all five pages** (Live, Fights, Pulls, Sessions, Settings) at
   two window sizes: 1440×900 (the default) and 1180×700 (the smallest the
   window allows). Look at the Fights page with every seed, and at the
   others with `empty` too.
3. **Measure, do not guess.** On each page and size:
   - left, right and bottom margin of the content: 32px
   - header left and right: 32px, and the header fits on one line
   - no scroll bar on a page whose content fits
   - the fight map scrolls sideways when it gets too narrow
4. **Hover and focus.** Every button, bar and mark you touched still shows
   its hover and focus state. An element added before another one can steal
   a `:first-child` rule.
5. **Colors.** A new or changed series color is checked with the dataviz
   skill's `validate_palette.js` on the surface `#1a1a1a`, `--pairs all`.
   Element colors are fixed in `src/lib/pictures.ts`; a character's color is
   its element's color.
6. **Then the real data.** Real names, lengths and gaps are not like the
   made-up ones. Refresh the copy (`refresh-test-data` skill), open the test
   app on it (`test-window` skill, with `-Port`), and look at the pages you
   changed at both sizes with `scripts/test-data/look.ts`. Keep the pictures
   in `data/test`. Something that only shows there gets a seed in
   `src/lib/mockFights.ts`, made up, so that it is tested from then on.
7. **Then** `bun run check` at the repository root.

Report what you measured and what you only saw, and with which data. The preview does not show
the window frame, the drag zone or the window buttons: for those, use the
`test-window` skill.

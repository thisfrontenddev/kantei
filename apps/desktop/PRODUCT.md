# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

A Windows desktop app: a Tauri shell around a web interface. It is not a website and has no mobile version.

## Users

- **First: its maker**, an experienced player of Neverness to Everness who knows the game's words, reads detailed numbers and also uses the app to learn how the game works.
- **Later: a few friends** who play the same game. They did not see the app being built, so a screen must make sense without its maker explaining it.

A public release is not a goal today.

They look at the main window in three situations, and all three count:

- **Between fights**: a few seconds, then back to the game.
- **After playing**: calm study, with time to go into detail.
- **On a second screen**: visible beside the game while playing.

## Product Purpose

Kantei listens to what the game sends over the network and turns it into a record the game itself does not keep: every fight with its damage, and the history of character draws ("pulls").

For a fight, it must answer four questions:

1. How well did I do? (the result: total damage, damage per second, best character)
2. What should I improve? (wasted time, late attacks, a wrong order of skills)
3. Which team is better? (comparing characters, teams or gear over many fights)
4. How does the game work? (what each attack does, critical hits, the Break bar, exact numbers)

It works when the player finishes a fight, sees the result at a glance, and can keep going into detail for as long as they want to.

## Positioning

- It reads real fights from the game's own traffic, hit by hit, with nothing typed in by the player.
- It is strictly passive: it never changes the game, reads its memory, or sends or changes a packet.
- It uses the game's own words for attacks where the game data has them.

## Operating Context

- **Main window**: opens at 1440 × 900, never smaller than 1180 × 700. It can stay in the notification area and record by itself while the game runs.
- **Overlay**: a separate, see-through window over the game with a status line, the pressed keys and a damage meter. It never takes a click. It has five looks the player can choose from, and its widgets can be moved.
- **Pages today**: Live, Fights, Pulls, Sessions, Settings.
- Recording needs administrator rights. Looking at stored data does not.
- Everything stays on the player's computer.

## Capabilities and Constraints

- **Fights and Pulls are the product.** Live (raw packets) and Sessions (recordings of the traffic) are tools for decoding the game. They belong in a tools or debug area that is rarely opened. Decided, not built yet.
- A fight has: place, length, enemies, damage by character, attack, enemy and time, critical hits, Break bar, the buffs the game names (when each started and ended), and a timeline of keys, skills, hits and buffs. Some fights also have a video.
- Some values can be missing: old fights lack critical hits and Break data until they are read again, some attacks and enemies have no known name, and a fight can have no damage at all.
- The app shows when a buff was on, not what it changed in the numbers, so it cannot explain every difference in damage. A buff's end is a guess when its removal was not seen, and the card says so.
- The game's own fonts and images belong to its publisher. The interface does not use its fonts.
- **Undecided**: how two fights are compared (backlog, kantei#4), and what help a friend needs on first use.

## Brand Commitments

- **Name**: Kantei, from the Japanese 鑑定, "appraisal": judging the true value of something. The app was called NTE Companion until 28 December 2026.
- **Language**: English, in plain words.
- The app icon (blue and orange bars) dates from before the name and has no link to it.
- **Look**: after the game's own menus, approved by its owner on 28 December 2026 and written down in [DESIGN.md](DESIGN.md). They are open to offering several themes later.

## Evidence on Hand

- Made-up fights, pulls and overlay data: `src/lib/mockFights.ts`, `src/lib/mockPulls.ts`, `src/lib/mockOverlay.ts`, shown by `bun run web:dev`. Its sets of fights (`SEEDS`) cover what real data may not have: no fights, no damage, very short, very long, many enemies, missing values.
- A copy of the maker's real data for checks on this computer: `scripts/refresh-test-data.ps1` makes it in `data/test`, `scripts/start-test-app.ps1` opens the app on it.
- The game's own ability texts and attack names: `crates/nte-engine/data/kits.json` and `effects.json`.
- Real data is fine for local checks, and a design should be looked at with it before it is called done. It contains account identifiers, so it stays in `data/test`: committed files, automatic tests, examples and pictures that leave this computer use made-up data only.
- There are no testimonials, user numbers or reviews. Do not invent any.

## Product Principles

1. **The verdict first, the evidence below.** Answer "how well did I do?" at a glance, then let the player go as deep as they want.
2. **Honest numbers.** Show what was measured. Say when something is missing, uncertain or counted in a special way, and never fill a gap with a guess.
3. **Point at the next improvement.** A number is most useful when it shows the player what to do differently.
4. **Clear without its maker.** A friend who plays the game understands a screen without asking.
5. **The game comes first.** The app never disturbs play, and a look between fights takes seconds.

## Accessibility & Inclusion

- **Colour blindness**: colour is never the only way to tell things apart. This matters most for characters in charts, critical hits and warnings.
- Otherwise normal good practice: clear contrast, readable sizes, and everything reachable with the keyboard.

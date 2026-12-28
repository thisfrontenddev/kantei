---
name: Kantei
description: The game's own menu look, around numbers that are easy to read.
colors:
  plane: "#1b1b1b"
  band: "#151515"
  surface: "#1a1a1a"
  raised: "#242424"
  line: "#333333"
  axis: "#555555"
  ink: "#f7f5f1"
  dim: "#ababab"
  paper: "#e0e0e0"
  print: "#141414"
  accent: "#fa4c8b"
  accent-deep: "#69203f"
  inbound: "#338ced"
  outbound: "#e76624"
  good: "#0aac23"
  warning: "#f3b21f"
  critical: "#dc3c3d"
  cosmos: "#e9eedd"
  anima: "#2fcf9f"
  incantation: "#f43c5c"
  chaos: "#9a55f0"
  psyche: "#2fb4f0"
  lakshana: "#ecd83a"
typography:
  body:
    fontFamily: "Barlow, system-ui, sans-serif"
    fontSize: "13px"
    lineHeight: 1.4
  band:
    fontFamily: "Barlow Condensed, Barlow, sans-serif"
    fontWeight: 800
rounded:
  window: "28px"
  card: "12px"
  menu: "8px"
  pill: "9999px"
spacing:
  gutter: "32px"
components:
  button-primary:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.print}"
    rounded: "{rounded.pill}"
    height: "28px"
  button-quiet:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.pill}"
    height: "28px"
---

# Design System: Kantei

The main window. The overlay over the game has five looks of its own and does
not follow this file. The values live in `src/styles.css` (`@theme`) and, for
the elements, in `src/lib/pictures.ts`; change them there and here together.

## Overview

The window sits next to the game and looks like its menus: near-black, light
grey pills for what is chosen, one pink, and large slanted words that slide
slowly behind everything. The background may be loud. The content is calm: dark
cards, few lines, and numbers first.

- The result is the largest thing on a page; the evidence is below it.
- The game's own faces, ability pictures and element signs name things faster
  than words, and stand next to a name, not in place of it.

## Colors

- **Accent** (pink) is for the one thing on a page that is "yours now": this
  fight in a list of fights, a checkbox that is on. It is never a character's
  or a chart series' colour.
- **Paper** with **print** on it is what is chosen, and the main button.
- **Ink** is text, **dim** is text that supports it. **Surface** is a card,
  **raised** a menu, **line** and **axis** are borders.
- **Element colours** are a character's colour everywhere: outline, line and
  circles. Characters of one fight who share an element get shades of it
  (`teamColors`). White text on an element uses `elementFill`, which is darker.
- **Inbound** and **outbound** are the two directions of the traffic only.

**The second sign rule.** Colour is never the only sign. Characters also have a
row, a face and an element's sign; a reaction that did not come has a struck
circle. New chart colours are checked on `#1a1a1a` for colour-blind eyes, pair
by pair, before use: the game's own violet and blue did not pass.

## Typography

Barlow for everything that is read, Barlow Condensed (800, slanted) only for the
sliding words. Both are bundled (`src/assets/fonts`, open licence); the game's
own fonts are not used.

## Layout

The window opens at 1440 x 900 and is never smaller than 1180 x 700. The main
result fits without scrolling at 1440 x 900.

One margin, `gutter` (32px), lies between the window and everything in it: the
header, notices and every page (`px-gutter`, `pb-gutter`, or `page-scroll` for a
page that scrolls). Left and right edges line up from the header down.

What grows with time, such as the
map of a fight, scrolls sideways inside its card while its row names stay.

## Elevation & Depth

Cards are flat. Menus and the map's cards float above the page with a shadow.
A 50% black tint lies between the sliding words and the content, and text that
stands right on the background has a dark edge (`edged`).

The words move without pause but slowly. They stop when the window has no focus
and for a player who asked Windows for less motion.

## Shapes

The window has 28px corners. Controls are full pills; cards have 12px corners; characters, abilities and
checkboxes are circles.

## Components

- **Buttons**: 28px high pills. The main one is striped paper with a double
  ring; the others are dark with a thin border.
- **Window buttons**: 28px circles like the quiet buttons. Close turns red under
  the mouse only, because the red button beside it stops the capture. The whole
  header moves the window, so a new control there must be a real button.
- **Tabs**: plain words; the chosen one is a paper pill.
- **Checkbox**: a ringed grey dot, pink with a white tick when on. A setting on
  the Settings page is a switch.
- **Notices**: rounded cards inside the page, never a strip from edge to edge.
- **Map of a fight**: a row for each character, thick while on the field; a
  circle for each ability, larger with more damage; Esper Cycles where the
  switch happened. Everything on it can be reached with the keyboard.

## Do's and Don'ts

- **Do** say why, in plain words, when something is missing or did not happen.
- **Do** mark a guess as one ("most likely").
- **Don't** put text on the sliding words without a card or a dark edge.
- **Don't** use pink for decoration inside a card.
- **Don't** cut the window into strips: it breaks the background in two.

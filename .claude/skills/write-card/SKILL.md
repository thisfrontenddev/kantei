---
name: write-card
description: Write a card on the Kanzo board of the project kantei, with the fields an agent needs to pick it and do it. Use for a new finding during a card, for an idea of the user, or when the user says "make a card", "add a ticket" or "note that for later".
---

# Write a card

One card is one result that a thread can deliver in one PR. A finding that
is not part of the current card gets its own card: do not do it now.

## The template

| Field | Needed | What it holds |
| --- | --- | --- |
| Title | yes | The result, not the activity. "Every enemy has its name", not "Fix enemy names". 60 characters at most. |
| Priority | yes | P0 (now) to P3 (some day). A bug the user sees is P1. |
| Goal | yes | Two sentences: what the user gets and why. |
| Done when | yes | A list of checks. Each one is true or false after the work, with no judgement. The last ones are always: `bun run check` passes, the PR is merged, the card is in done with the report. |
| Limits | when not obvious | What the card does not change. A file, a page, a decision that the user keeps. |
| How to check | when not obvious | How the result is proven: a test, a picture of made-up data, a measured number. |
| Tags | optional | The area (`fights`, `pulls`, `overlay`, `protocol`, `store`, `game-data`, `workflow`, `ci`, `docs`) and the size (`size-s`: under an hour, `size-m`: a few hours, `size-l`: a day or more). |
| Waits on | when true | The cards that must be done first, like `kantei#16`. |
| Human | when true | Only the user can do it (a purchase, an account, a decision). Agents do not pick it. |

The description is Markdown with the headings `## Goal`, `## Done when`,
and, when present, `## Limits` and `## How to check`.

## Procedure

1. Read the open cards first: `list_tasks` with `project: "kantei"`,
   `status: "all"`. A card that already covers the finding gets a comment,
   not a twin.
2. Write the card with `create_task`, `project: "kantei"`. It goes to todo.
3. Name the new card in the comment or the PR of the card that found it:
   "New card for it: kantei#43".

## Rules

- Write in Simplified Technical English (skill `asd-ste100`): short
  sentences, one instruction each, the same word for the same thing.
- A card for a bug gives: what was seen, where (file, page, fight number in
  the copy of the real data), and what was expected. Never an account
  identifier.
- A routine picks work with these fields alone: the highest priority in
  todo, not human, that waits on nothing. A card without `Done when` is not
  picked.

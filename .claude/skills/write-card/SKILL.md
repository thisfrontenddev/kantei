---
name: write-card
description: Write a card on the Kanzo board of the project kantei, with the fields an agent needs to pick it and do it. Use for a new finding during a card, for an idea of the user, or when the user says "make a card", "add a ticket" or "note that for later". A card from an agent's own finding is a proposal (human, tag proposal) until the user accepts it.
---

# Write a card

One card is one result that a thread can deliver in one PR. A finding that
is not part of the current card gets its own card: do not do it now.

## Two kinds of cards

| Kind | Who asked | Fields | Who picks it |
| --- | --- | --- | --- |
| Request | the user asked for the card | as the template | the dispatcher, from todo |
| Proposal | an agent found it by itself | the template, plus `human: true`, the tag `proposal`, and the key | nobody, until the user clears `human` |

No idea of an agent is built without a decision of the user. The dispatcher
never takes a human card. The user accepts a proposal: the user clears
`human`. The user rejects a proposal: the user moves it to done with the tag
`rejected`. The card stays on the board, so the same finding is not
proposed again.

## The template

| Field | Needed | What it holds |
| --- | --- | --- |
| Title | yes | The result, not the activity. "Every enemy has its name", not "Fix enemy names". 60 characters at most. |
| Priority | yes | P0 (now) to P3 (some day). A bug the user sees is P1. |
| Goal | yes | Two sentences: what the user gets and why. |
| Done when | yes | A list of checks. Each one is true or false after the work, with no judgement. The last ones are always: `bun run check` passes, the PR is merged, the card is in done with the report. |
| Limits | when not obvious | What the card does not change. A file, a page, a decision that the user keeps. |
| How to check | when not obvious | How the result is proven: a test, a picture of made-up data, a measured number. |
| Key | proposal only | The dedupe key: the area tag, a bar, and the claim in quotation marks. See "The key". |
| Tags | optional | The area (`fights`, `pulls`, `overlay`, `protocol`, `store`, `game-data`, `workflow`, `ci`, `docs`) and the size (`size-s`: under an hour, `size-m`: a few hours, `size-l`: a day or more). A proposal also has `proposal`. |
| Waits on | when true | The cards that must be done first, like `kantei#16`. |
| Human | when true | Only the user can do it (a purchase, an account, a decision). Agents do not pick it. Always true for a proposal. |

The description is Markdown with the headings `## Goal`, `## Done when`,
and, when present, `## Limits`, `## How to check` and `## Key`.

A proposal starts with this line, before `## Goal`:

```
Proposal of an agent. To accept it, clear `human`. To reject it, move it to done with the tag `rejected`.
```

## The key

The key names the finding, so that two agents do not propose it twice. It
is one line under `## Key`:

```
Key: <area> | "<claim>"
```

- `<area>` is the area tag of the card, like `docs`.
- `<claim>` is the one sentence that the finding contradicts or extends,
  quoted from its source: a README line, a test name, a log line, a rule.
  120 characters at most. Keep the words of the source. Remove each `"`
  inside the claim: it breaks the filter of step 2. Never an account
  identifier.

Example: `Key: workflow | "A card that write-card writes goes to todo"`.

## Procedure

1. Read the open cards first: `list_tasks` with `project: "kantei"`,
   `status: "all"`. A card that already covers the finding gets a comment,
   not a twin.
2. For a proposal, search the key before you create. A proposal is human,
   and `list_tasks` does not show human cards. The list of step 1 ends
   with a note "(N human tasks not shown)": N is the count of all hidden
   cards. Search in two places:
   - The shown cards: `list_tasks` with `project: "kantei"`,
     `status: "all"`, `filter: 'description:"<claim>"'`. This filtered
     list ends with its own note: the count of the hidden cards that hold
     the claim. No note: no hidden card holds the claim. A count above 0:
     a hidden twin exists, and the scan below finds it.
   - The hidden cards: `get_task` on each number that the list of step 1
     does not show. Start at 1. Go on past the highest shown number. Stop
     when you found the N cards of the note of step 1. "no task" is a
     deleted card. Ten "no task" answers in a row above the highest shown
     number: run step 1 again and take its new N. Read the `## Key` line
     of each hidden card.
   A card with the same key, in any column (open, done, or done with the
   tag `rejected`): write no card. Name that card in the PR or the thread:
   "Already on the board: kantei#43 (rejected)".
3. For a proposal, count the open proposals: the hidden cards with the tag
   `proposal` whose status is not done. Three or more: write no card.
   Report the finding in the PR text or in the thread instead, with its
   key, so the user sees it when the proposals are decided.
4. Write the card with `create_task`, `project: "kantei"`. Both kinds go
   to todo. A proposal gets `human: true`, the tag `proposal`, the first
   line, and the `## Key` section. `human` keeps it from the dispatcher.
5. Name the new card in the comment or the PR of the card that found it:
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
- The user's words make a request. A finding, a review comment, a failed
  test or an idea of an agent makes a proposal. In doubt, write a proposal.

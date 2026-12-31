// The shapes of the data the pages work with. All of them come from the Rust
// side: `wire.ts` is made from its types, and `bun run types` makes it anew.
// To change a field, change it in Rust.

import type { FightEntry } from "./wire";

export type * from "./wire";

/** A hit the server confirmed, as a line of a fight's timeline. */
export type FightHit = Omit<Extract<FightEntry, { kind: "hit" }>, "atUs">;
/** A buff put on a character's part, as the record keeps it. */
export type FightBuff = Extract<FightEntry, { kind: "buff" }>;

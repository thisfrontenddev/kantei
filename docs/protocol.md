# What the traffic means

This file says what Kantei reads from the game's traffic, and how each
reading was proved. A layout lives in the module that reads it: this file
links to the module and does not repeat it. A proof keeps its figures. The
figures are from captures of one game version and do not change.

Two things belong to one game build or one session, and a reader must not
depend on them:

- **Call numbers** belong to one game build. An update that adds or removes
  calls on a class moves them. Where a number is used, it is a constant in
  the module, and the module says so.
- **Channel numbers** and the handles of abilities belong to one session.
  They mean nothing in another capture.

Readers that find a message by a type name or a shape survive a game update.
Readers that use a call number do not. `crates/nte-engine/src/drift.rs` checks
the shape of what each reader reads and writes a report when the traffic does
not match, instead of reading wrong in silence. Its header lists the shapes.
A sample in a report never holds the undocumented start of a message, where
an account identifier could sit. Reports stay on this machine.

## The channel

Nearly all game data travels on one UDP connection that uses Unreal Engine's
own network layer, unencrypted. About half the packets of the first capture
carried readable names. The login sends one block of about 1 MB in Unreal's
self-describing property format. Combat uses Unreal's Gameplay Ability
System: ability tags, effect names and asset paths are in the traffic as
text. Replies on TCP connections were not captured: Windows Firewall can
hide inbound packets from a raw socket. Most of those connections are HTTPS.

[`unreal.rs`](../crates/nte-protocol/src/unreal.rs) splits the channel into
packets, bunches, messages, content blocks and remote calls. Its header
documents every field. What was learned about the framing:

- A call is identified by a number. The number is written in only as many
  bits as the receiving class's count of calls and properties needs, and
  that count is not sent. `nte calls` finds the count per channel: the range
  of counts under which every block divides exactly.
- The client and the server head a block for a part of an actor differently.
  The server adds whether the part has a stable name, and its class if not.
  The client sends the part's id alone. Reading the client's blocks the
  server's way left 962 of 13,208 client messages of one capture unsplit.
  With the client's header read, all of them split.
- Blocks of replicated properties carry no lengths. Reading them needs each
  class's property list, which the traffic does not carry.
- Proof: of 11,076 packets on the game channel of the first capture, all but
  the 4 that open the connection split to their last bit. All 8,819 packets
  of a later capture do.

## In combat or not

The game client tells the server when the team enters and leaves a fight.
The call carries one bit: 1 on entering, 0 on leaving.
[`combat.rs`](../crates/nte-protocol/src/combat.rs) recognizes it and holds
its number. [`combat.rs`](../crates/nte-engine/src/combat.rs) in the engine
turns the signals into fights:

- The call starts and ends a fight. This is the game's own state, not a
  guess.
- A hit report while no fight is on starts one too, marked as started by
  hits. It ends when the call says so, or after 8 seconds without a hit
  report. This covers a capture that began mid-fight and a game update that
  moved the call: hit reports are found by a type name.
- In the 6 seconds after the call ended a fight, a hit report starts
  nothing. An effect left on the field still ticks then. Over all captures,
  such stray reports came 1.8 to 5.0 s after a leave. The soonest real fight
  noticed by its hits came 9.4 s after a leave.
- Hit reports with no call at all are the character hitting a breakable
  object in the world. A recording showed it: damage numbers and pickups,
  no enemy. The game does not count that as a fight. Kantei lists it as an
  8-second fight started by hits. A breakable object is a target with a
  maximum health of 1.
- An instance can send no enter call. In one recorded "Anomalous Realm"
  challenge the capture holds only the leave, 0.08 s after the last hit. The
  fight was noticed at its first hit report and ended by the leave.

Proof: in two sessions, 11 fights were each bracketed by an enter and a
leave, with all 390 of their hit reports inside. In the open world the leave
came 1.9 to 2.0 s after the last hit. In an instance it came 0.1 s after.

## Where you are

The game calls its instanced challenges ("Anomalous Realm" on screen)
_clones_. The server keeps the player's save data as named entries and sends
an entry when it changes, and all of them at login.
[`instance.rs`](../crates/nte-protocol/src/instance.rs) holds the layouts and
reads two entries:

- `CurCloneSaveData` holds the instance the player is in. It arrives with an
  id on entering, and with "None" on leaving and in the login data. An id
  that ends in `_` and a number without leading zeros is sent in two parts:
  the text before it, and that number plus one. `Abyss_16` arrives as
  `Abyss` with 17.
  The entry is found by its name at any bit position of a server message, so
  it does not depend on call numbers.
- **A world boss's arena is not a clone.** It is part of the open world's
  map, and `CurCloneSaveData` does not change on entering it. The server
  marks it with `CurrentGameplayID`, a row of the game's `DT_GameplayEntrance`
  table on entering and no name on leaving. The server clears it about 5 s
  after the exit teleport, so the location says the arena that long after
  the player is out. It is not in the login data: a capture that starts
  inside an arena says "open world" until the player leaves and comes back.

The number after the instance id is shown as the difficulty, and as a level
for a "Beyond the Rails" stage. That it is the difficulty is a belief, not a
proof. The runs seen had level-60 enemies and the value 6, and the game's
instance table gives that instance six stages with `DifficultyLevel` 1 to 6.
"Beyond the Rails" is
called "Abyss" inside the game. A stage is `Abyss_<circle>`, named in the text
table `ST_AbyssBattle`. The game names the two halves of a run
`Abyss_16_12_0` and `Abyss_16_12_1`.

A capture that starts in the middle of a session saw neither the login nor a
change. Its location is not known until the player enters or leaves an
instance. [`location.rs`](../crates/nte-engine/src/location.rs) keeps the
last location with the game's process id, so a restart of the app takes it
up again. Names and kinds come from `instances.json` (see
[game-data.md](game-data.md)). An id the table lacks is shown as it is.

Proof, on recorded captures: the equipment instances were entered 5 to 8 s
before their fight, and "None" came 4 s after it. A session that starts with
a login reads "None" from the login data, so every fight in it is "open
world". A "Beyond the Rails" stage read `Abyss_16` with 12 for both of its
fights. Live, "Sculpture Gallery" was logged on entering, and "open world"
10 s after leaving, with the game's own exit message.

## Pull history

The game sends only the history pages the player opens, five entries to a
page, newest first. Each page is one request and one reply that holds
`FMonopolyLotteryRecordData` records.
[`pulls.rs`](../crates/nte-protocol/src/pulls.rs) decodes them. The record
layout was checked against the in-game history: page 1 matched row for row.

- **The page count means pages.** When the history opens, the game asks the
  server how many pages it has, just before it requests page 1. It is the
  "1 / N" the game shows. It was first read as a count of entries. Paging to
  the end disproved that: the last page had the announced number, and the
  entries were five times as many.
- **0 as the first number of a record is the Points Gift.** In the first
  capture those rows came exactly every 10 dice rolls, 35 times out of 36.
  All of them were A-rank arcs or characters, which is the game's Points Gift
  rule.
- **Pity.** The game's rule text for limited boards (version 1.6.6) says
  four things. The featured S-rank character is guaranteed within 90 rolls.
  The rate goes up after 70 rolls without one. All limited boards share that
  counter. Every 10 rolls grant a Points Gift. `summarize` in
  [`pulls.rs`](../crates/nte-engine/src/pulls.rs) counts those from the
  stored history.

### The game's own counters

The server sends the board state once, in the login data. A capture has to
run when the game logs in to hold it, which is why automatic capture starts
with the game. [`boards.rs`](../crates/nte-protocol/src/boards.rs) holds the
layout. The database keeps the latest state per kind of board
(`board_state`). The Pulls page shows it beside the counts made from the
history, and says whether the two agree. The numbers are as old as the login
they came with.

Which number means what, and how the labels were checked on one login:

- The first number equalled the rolls since the latest S-rank character, as
  counted from the history.
- The third number equalled the Points Gift progress counted from the
  history, and in both boards it equalled the second number modulo 10.
- The second and fourth numbers are the rolls ever made on that kind of
  board. The same login data lists every board with its own roll count
  (`FMonopolyLotteryGiftData`). Every board that the stored history holds
  agreed exactly with the dice rolls counted from it. The per-board counts
  of all limited boards added up to the second number.
- A second login the same day carried the same numbers, with no roll in
  between. That shows the block is read reliably, not which number is
  which. The labels rest on the agreement above. A login after a known
  number of rolls would settle them.

The history does not reach back to the first roll. The server's total was
larger than the rolls in a history with nothing missing, so the oldest
stretch began before the history does. Kantei shows the count up to the
oldest S-rank character as a minimum and leaves it out of the average.

## Hits

Every hit is one exchange on the game channel. The client reports it, in a
call whose arguments name the type `FCharacterForNet`. The server answers
with the same request number. [`hits.rs`](../crates/nte-protocol/src/hits.rs)
holds both layouts, and [`hits.rs`](../crates/nte-engine/src/hits.rs) in the
engine pairs the two. The answer is decoded in full. The report is decoded
where its layout is known. That is the request number, three numbers per
hit, the effect that dealt it, and the calculation of the damage.

What the decoded hits show:

- **The number the game shows is the health change the server sends.** Six
  damage numbers were read off the first fight video. Each was in a server
  packet of the same second, as a negative 32-bit integer at the same
  position of the answer. The server's number is the one Kantei lists.
- **The server usually applies the client's damage as it is**, but not
  always. Where it applies 5 or 10 times as much, the effect has 5 or 10
  stacks. The report gives the stacks, the client's number is for one, and
  the server multiplies (Heartwrench at 48.4 a stack lands as 242 or 484).
  Smaller differences, 1.03 to 1.4 times, come right after a buff changed. In
  several cases the ratio is exactly the one by which the client's own next
  calculation grew. That the server had the buff first is a guess. The two
  never differ by the critical factor.
- **The client's "health before" lags** while earlier hits are unanswered,
  so it is not used.
- **A unit of kind 2** is something that belongs to a monster and has health
  of its own. The cage of red threads the Nestbound Bird wraps itself in is
  one. The
  decoder dropped such answers at first, 26 of 155 in one capture. With kind
  2 read, all 155 decode, and the cage's health adds up hit by hit. The
  numbers on the video (12,078 three times, 2,903, 17,818, 7,749) are decoded
  hits. The cage is listed as an enemy of its own.
- **Removal.** After a defeat the server sends a record with state 2, no
  changes and the target as its own attacker. These are counted, not listed.
  When the game ends an encounter, it hits each monster for its whole health
  in the same instant. Such hits are listed under "(the game)" and not
  counted as damage.
- **Monsters hitting the player** use the same exchange, with the monster as
  attacker and the character as target.
- **No damage is missing between hits.** The server puts a table of names in
  front of some messages, and the answers behind one were not read at first.
  A boss then lost 2,000 to 10,000 more than its hits added up to. With the
  table skipped, over nine captures (1,874 hits) the health is what the
  previous hit left in 1,775 of 1,787 cases. The other 12 are characters who
  had regained health and bosses starting anew.

Proof: on six captures, all 1,251 answers read to their last bit, giving
1,457 hits. Every answer paired with a report by request number. A target's
health equalled its previous health minus the damage in 1,306 of 1,322 hits
on a target seen before.

### Critical hits

The client rolls for critical hits itself and says so in its report. After
each hit's effect comes the calculation of its damage. Its first factor is 1
for a normal hit and the attacker's critical damage for a critical one. A
hit is critical when the factor is above 1. The client rolls, and the server
keeps the roll.

- **Checked against the video** of a boss fight. The game draws a critical
  number large with a burst of spikes, a normal one small and plain. 29 hits
  with a factor above 1 had the burst. 9 hits with a factor of 1 did not,
  across three characters and the boss. None disagreed. Size does not tell:
  72,212 was plain, and a hit of 1 was critical.
- **Break damage is never critical.** The client rolls for it too, but the
  damage does not use the roll. The game draws it plain (589,610 with an
  unused factor of 4.715).
- **Not every hit has a calculation**: 12 of 1,874 in nine captures had
  none, or their report could not be matched. They are listed as neither
  critical nor normal.

### Break bar

The server tells the client the attributes of each unit by name, in a call
of its own. It sends all of them when the unit appears, then each one that
changes.
[`attributes.rs`](../crates/nte-protocol/src/attributes.rs) holds the layout
and the names. The game's word for Break there is "Unbal".

The message names no hit. It comes with the hit's answer or up to a tenth of
a second later, one value for all hits since the last.
[`break_bar.rs`](../crates/nte-engine/src/break_bar.rs) gives what the bar
lost to the last hit before it and says how many hits share it.

- **Each attack takes a fixed amount.** 72 effects took something more than
  once as the only hit. Each took the same every time, whoever the enemy was
  and critical or not. Examples: 0.160 for Zankou's Flickering Shadow, 0.900
  for each strike of Sanguine Dash, 1.300 for
  `GE_Player_Nitsa_Sup_Skill_3_Damage`. No table was used for this, so it is
  the strongest sign that the pairing is right.
- **Checked against the video**: the bar on screen measured 89.4% where the
  decoder had 62.467 of 70 (89.2%). One frame was measured.
- **The Break.** An attack that hits for 1 (Zankou's Sanguine Dash in its
  last form) empties what is left of the bar at once. So does the boss's own
  `reduceHP` effect. Break damage followed each of the 45 emptied bars, 0.1
  to 0.2 s later. On the video the bar shatters there.
- **While Broken** the bar fills up again, ten updates a second, and hits
  take nothing. Damage over time took nothing in the captures seen, and is
  left out.
- Proof: in nine captures the bar went down 1,104 times, never without a hit.
  919 times there was one hit only.

## What dealt a hit

**One hit is one target damaged once**: one damage number on screen. An
attack that strikes three enemies is three hits, each naming its target.

The client's report names the gameplay effect that dealt each hit, by its
`UniqueIndex` in the game's `DT_GameplayEffectMappingData` table.
`effects.json` gives the number its name, its ability, its element and its
kind of damage (see [game-data.md](game-data.md)). The kind is a letter in
the data. Which abilities' effects carry which letter gives its meaning. A
is a basic attack, X a plunge, E a skill, Q an ultimate. H is a support
skill, Z a critical riposte, R an Esper Cycle. The reading held for the
eleven characters checked. No table spells it out.

[`effects.rs`](../crates/nte-engine/src/effects.rs) names a hit by the first
of these that applies:

1. The label of the kit's damage ratio that lists the effect ("Flickering
   Shadow").
2. The ability with the effect's short name ("Wildfire (Branch2)").
3. The monster, for a monster's own effect.
4. The effect's own name.
5. Without a report, the section its attacker started last (see "Skill
   use").

- **It is read, not guessed.** Naming a hit by the section started last put
  12 of Zankou's lingering ticks under the wrong attack in one fight. The
  effect says "Heartwrench" for each.
- **Break damage** is the effect `Buff_Tenacity_damage`, shared by all
  characters. In the recorded boss fight its hit of 589,610 lands in the
  frame in which the bar under the boss's health empties. The screen
  shatters in that frame.
- **The boss's own effect** (`reduceHP`) is listed as a hit by the character
  on the field: the boss losing health through its own mechanic.
- **A hit counts for the character whose kit its effect belongs to.** The
  game reports what a character off the field does under the one on the
  field. Blackbird's coordinated attack came with three other characters as
  its attacker, 8 hits in two captures. The effect's name says whose it is,
  so those hits are Blackbird's. The reported attacker is kept (`reportedBy`
  in the record, `reported_by` in the CSV).
- **One effect per report is assumed** when a report lists fewer effects
  than hits.
- Proof: in five captures, every one of the 843 hits by a character carried
  an effect number, and the game data named every one.

## Which monster

A hit names its target by the spawner that made it, a group and a member,
not by what it is. [`monsters.rs`](../crates/nte-engine/src/monsters.rs)
turns that into a name from four sources, in order. The first is the
spawner: the game's handbook lists the spawners of each monster. The second
is the city event the spawner belongs to. The third is the stage the server
announces in an instance. The fourth is the arena, for a world boss. The
wire side is in [`monsters.rs`](../crates/nte-protocol/src/monsters.rs).

- **A spawner is named, not a monster.** Everything one spawner makes gets
  one name. In one open-world group six targets shared a spawner, five with
  71,347 health and one with 329,069. All six read "The Vishnus", and one of
  them is probably something else.
- **A city event's spawners** (`CityEvent_Gardua_SH_005_003_ModsSpawn`) are
  in no handbook row. The game data gives a city event two families of
  monsters, and the game shows both as "The Vishnus". Seen on two spawners
  of one session, seven targets, all with 71,347 health.
- **The two halves of a "Beyond the Rails" stage share one spawner.** The
  second stage entry is what makes the same target the second half's
  monster.
- **A stage with several kinds of monsters** is read by max health: the
  stage's rows in the game data give each monster's, and the client's hit
  report gives the target's. In the tables, two rows of one stage and wave
  share a max health only when they are one monster. The wire does not say
  the wave, and in 7 of the 97 mixed stages (`Abyss_11_11_0`,
  `Abyss_12_11_0`, `Abyss_2_5_0`, `Abyss_3_2_0`, `Abyss_3_4_1`,
  `Abyss_5_6_1`, `Abyss_6_7_0`) the two waves give one max health to two
  kinds: those stay by id. Not seen in a capture yet: the one "Beyond the
  Rails" run recorded had one kind per half.
- **A monster named late** (it struck before any hit report gave its max
  health) was first written under its id. The fight's entries under that
  id are rewritten with the name, so it stays one enemy.
- **A summon** (the Nestbound Bird's cage) is named for its class, which the
  client sends with the summon: "Nestbound Bird summon". The game has no name
  of its own for it.
- Enemies of one name are numbered from the second. A monster whose kind is
  known but has no name in the language shows the kind (`mon_35`). One that
  nothing names shows the first of its spawner's four numbers (`49be4de0`),
  so the spawner can be looked up in the game data later.
- Proof: every target was named in a Console instance, in an open-world
  capture with four kinds of monsters, and in a "Beyond the Rails" run. The
  same held in three boss fights. Only the boss's name was checked against
  the game's own on screen.
- **What stays unnamed** in the open world: a spawner that no table lists.
  Its max health cannot name it, because every normal monster has the same
  max health at one world level (71,347 at the highest, for about 20
  kinds).

## Skill use

Each character of the team has a channel of its own. On it the client tells
the server every animation section the character starts: `Melee1`, `Skill2`,
`PowerSkill1`, `FrontEvade`. [`skills.rs`](../crates/nte-protocol/src/skills.rs)
holds the layout. An animation with one section uses the built-in name
`Default`. Nitsa's ultimate is such a call, and was dropped while the number
was read as a single byte.

**Which ability a call is for** comes from the server
([`abilities.rs`](../crates/nte-protocol/src/abilities.rs)). It names each
ability class once, in the export table a message starts with. It lists a
character's abilities on that character's channel. A capture that starts
mid-session only learns the abilities granted while it runs. Proof: in a
capture that starts with a login, 415 of 437 hits follow a call whose ability
is known this way. None was wrong among the 14 abilities checked by hand.
The rest are abilities all characters share.

**Whose call it is** is not in the call. The engine finds it in one of two
ways ([`hits.rs`](../crates/nte-engine/src/hits.rs)):

- **By name.** The server mentions a character's blueprint, or one of its
  animations, a first time in each session. It then sends the asset's path
  on that character's channel. The path holds the character's id. This is
  certain.
- **By its hits.** A capture that starts mid-session can lack those paths.
  Then each hit reported within 1.5 seconds of a skill call is a vote that
  the call was its attacker's. This worked for two characters taking turns.
  With a full team's effects landing at once it gave wrong answers, until the
  names were used.

What the link between a section and a hit is, and is not:

- **A link by time, not by cause.** A hit gets the section its attacker
  started last, up to 15 seconds before. Damage from an effect that lingers
  is listed under whatever its owner did last. A character's ticking damage
  after it leaves the field shows up under `DissolveMontage`, the animation
  of leaving.
- **Hits do not depend on it.** A hit by a character is named by the effect
  in its report. The section is kept beside it and names a hit only when no
  report was seen.
- **The game's section names, not display names.** `Melee1` to `Melee5` are
  the basic attack chain, `Skill` and `Skill1` to `Skill3` the skill,
  `UltraSkill` the ultimate, `Appear` and `AppearMelee` switching in, `QTE`
  the assist. These readings are from the names alone. No table of the game
  data lists sections.
- **A hit right after a section starts may belong to the one before.** 124
  of 1,373 linked hits (9%) were reported less than 0.1 s after their attacker
  started a new section. An attack that had not finished could have dealt
  them. The traffic read does not say.

**Checked against a video.** The first recorded fight (12 seconds, Zankou
then Nitsa, 41 hits) was compared frame by frame with its video:

- Each of the 20 damage numbers appeared 0.2 to 0.3 s after its decoded hit
  report, in the decoded order. Each number had its decoded attacker's
  colour, Zankou's off-field ticks included.
- The cooldown of Zankou's skill button started in the frame after his
  `PowerSkill1` call. Nitsa's skill button flashed within 0.1 s of each of
  `Skill1`, `Skill2` and `Skill3`, and the interface switched to her 0.15 s
  before `AppearMelee`.
- Her section-less animation came with a pulse of her skill button and the
  start of a cinematic. It is a cast of her skill that has no section name.
  The 128,678 hit under `Skill3` ended that cinematic.
- Five hits of this fight (9% of its damage) came under 0.1 s after a
  section change, one only 0.03 s after. A video cannot say which section
  dealt those.

## Buffs

A character's active gameplay effects (buffs, debuffs, cooldowns, counters)
are a list the server replicates as a fast array, inside a custom-delta
property of the character's part. [`buffs.rs`](../crates/nte-protocol/src/buffs.rs)
holds the layout and the handles it reads. The list rides in its own block,
or beside other properties: a block whose header says it has no properties
can still carry the change of a list. A reader that skips those blocks
misses every removal that came alone.

A message that names an effect's class for the first time says the receiver
must know that object before it reads the content: a "must be mapped" list
(a 16-bit count, then packed ids) sits in front of the blocks, after the
export table when there is one
([`must_map`](../crates/nte-protocol/src/unreal.rs)). Every reader of
blocks skips it. In a split message the engine sets the list's flag on the
last fragment and the exports flag on the first: 1,175 of the 4,393 split
server messages of the ten captures were laid out so, and the joined
message carries both flags.

The game's own bits after the effect's context are not understood. The
reader therefore walks a new item up to handle 11 and finds the next item by
its signature: an id within 256 of the last, the set bit, handle 1 with a
class the export tables named (or handle 2 or 3 right behind it). An item
that cannot be found this way is counted as not read; the class and
duration of the items before it are still taken. A change whose items name
no class is taken for the list its key builds on, or the one that holds the
items it names. A list whose items are `GA_` classes is the character's
abilities, not its effects, and is left alone.

**Proof.** The reader was proven on a recorded addition (789 bits, one
`GE_CoolDownBase` of 0.1 s) and its removal, and run over the ten captures
of the copy of the real data. The four with combat gave 3,971 effects put
on and 3,821 of them removed; 29 times a character left the view with
effects on. The items not read are of classes exported before the capture
began, and the changes behind them. The six captures without combat gave
nothing. The classes read most were `Buff_Oneiroi075_Level1_Moon` (put on
2,828 times in one session), `Buff_Fork_DemonBlade_CD`, `GE_CoolDown_Evade`,
`Buff_WishWell_Vehicle` and `GE_CoolDownBase`. The buffs were not checked
against a video.

An effect put on again keeps its item: the server sends the new start time
alone, and the item's duration counts from then. An item sent again with
its class, in a change built on an older state, is the same effect.

A character off the field leaves the player's view: the server closes its
channel, and its effects go with it. What is on it when it is back comes on
a new part. The tracker then forgets the part's effects
([`buffs.rs`](../crates/nte-engine/src/buffs.rs)), and the record keeps
the time the character left. A part can also stop without a word. A buff
whose duration ran out before a fight, or one with no duration on a part
that sent no change for ten minutes, is taken as gone when the fight
starts.

The record of a fight keeps each buff
([`combat_log.rs`](../crates/nte-engine/src/combat_log.rs)): the part, the
character once its owner is known, the item's id, the class, the game's name
and description when it shows the buff to the player, the duration, the
stack count, when it was put on again, when the server removed it, and when
its character left the view with it on. A buff on since before a fight is
in the fight's record with its real start. Buffs on the enemies are kept
only when the game names them; their cooldowns and counters are dropped.
Between fights the buffs are kept apart from the key presses and skill
calls that lead to a fight, so that they do not push those out.
What the game calls a buff comes from its table of buff tips
(`Skill/Buffer/GameplayEffectTipsDataTable`, 133 classes named in English,
8 rows without an English name), generated into
[`buffs.json`](../crates/nte-engine/data/buffs.json) by `nte tables`. Most
effects have no name there: the game does not show them.

Not read: what a buff changes in the numbers (handle 2 is read, not kept),
the game's own bits after the context, and the attribute changes outside
these lists. A buff whose class was exported before the capture began shows
without a class or a name.

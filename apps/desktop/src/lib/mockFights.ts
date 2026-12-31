// Made-up fights, in sets that each show one kind of data the pages must cope
// with (see `SEEDS`). The browser preview shows them, automatic tests use
// them, and `scripts/test-data/seeds.ts` writes them to databases for the test
// app. Never used by the app itself inside the Tauri shell.

import type { Backend } from "./backend";
import { REACTIONS, reactionBetween } from "./fightMap";
import { elementOf } from "./pictures";
import type { EnemyTaken, FightDetail, FightEntry, Place, StoredFight } from "./types";

const SECOND = 1_000_000;
/** How long the made-up clean-up keeps a video. */
const KEPT_FOR = 7 * 24 * 3_600 * SECOND;
/** The number the game gives each element of damage. */
const ELEMENT: Record<string, number> = {
  Cosmos: 1,
  Anima: 2,
  Incantation: 3,
  Chaos: 4,
  Psyche: 5,
  Lakshana: 6,
};
/** A full Break bar in the made-up fights. */
const BREAK_BAR = 80;
const HOUR = 3_600 * SECOND;

interface Move {
  key: string;
  action: string;
  held: number;
  section: string;
  attack: string;
  /** Damage of one hit, before the random part. */
  damage: number;
  hits: number;
  /** Seconds the move takes. */
  takes: number;
  /** The game hides its interface for this long first. */
  hides?: number;
}

/** The buff a character's skill or ultimate puts on them, made up. */
interface BuffPlan {
  name: string;
  class: string;
  desc: string;
  /** How long it lasts by itself; null for one that lasts until removed. */
  seconds: number | null;
  /** Its removal is in the record when it ran out during the fight. */
  removed: boolean;
  /** Each use adds a stack, up to five. */
  stacks: boolean;
}

const BUFFS: Record<string, BuffPlan> = {
  Zankou: {
    name: "Ember Edge",
    class: "Buff_Sample_Zankou_EmberEdge",
    desc: "Crit DMG up by 30% for 15 s after a skill.",
    seconds: 15,
    removed: true,
    stacks: false,
  },
  Nitsa: {
    name: "Ledger Bonus",
    class: "Buff_Sample_Nitsa_Ledger",
    desc: "Skill DMG up by 20% for 25 s.",
    seconds: 25,
    removed: false,
    stacks: false,
  },
  Daffodill: {
    name: "Resonance Hold",
    class: "Buff_Sample_Daffodill_Hold",
    desc: "Echoes deal more damage while it lasts.",
    seconds: null,
    removed: false,
    stacks: false,
  },
  Blackbird: {
    name: "Feather Count",
    class: "Buff_Sample_Blackbird_Feathers",
    desc: "One stack for each skill, up to 5. Each stack adds 4% ATK for 20 s.",
    seconds: 20,
    removed: true,
    stacks: true,
  },
};

const MOVES: Record<string, Move[]> = {
  Zankou: [
    move("LMB", "Attack", 0.12, "Melee1", "Wildfire", 2_300, 2, 0.6),
    move("LMB", "Attack", 0.94, "Branch1", "Flickering Shadow", 4_100, 3, 1.4),
    move("E", "Skill", 0.2, "PowerSkill1", "Burning Trail", 14_000, 4, 1.8),
    move("Q", "Ultimate", 0.25, "UltraSkill", "Pyre of the Last Lantern", 148_000, 2, 2.4, 3.1),
  ],
  Nitsa: [
    move("LMB", "Attack", 0.15, "Melee2", "Paper Cut", 3_200, 1, 0.5),
    move("E", "Skill", 0.2, "Skill1", "Moonlit Ledger", 43_000, 1, 1.2),
    move("E", "Skill", 0.2, "Skill3", "Moonlit Ledger: Final Entry", 128_000, 1, 1.6),
  ],
  Daffodill: [
    move("LMB", "Attack", 0.13, "Melee1", "Still Waters", 2_900, 3, 0.9),
    move("E", "Skill", 0.2, "Skill1", "Resonance", 9_100, 4, 1.2),
    move("E", "Skill", 0.2, "Skill2", "Echoes", 24_000, 3, 1.3),
    move("Q", "Ultimate", 0.22, "UltraSkill", "Finale", 13_500, 8, 2.1, 2.4),
  ],
  Blackbird: [
    move("LMB", "Attack", 0.12, "Melee1", "Pyreflame", 6_300, 4, 1.2),
    move("E", "Skill", 0.2, "Skill1", "Coordinated Attack", 9_800, 5, 1.1),
    move("RMB", "Dodge", 0.14, "FrontEvade", "Feather Counter", 21_000, 1, 0.9),
  ],
};

function move(
  key: string,
  action: string,
  held: number,
  section: string,
  attack: string,
  damage: number,
  hits: number,
  takes: number,
  hides?: number,
): Move {
  return { key, action, held, section, attack, damage, hits, takes, hides };
}

interface Plan {
  hoursAgo: number;
  seconds: number;
  place: Place | null;
  team: string[];
  enemies: string[];
  /** How many of them are defeated, first ones first. */
  defeated: number;
  /** Nobody hits anything before this second. */
  quiet?: number;
  /** Nobody hits anything after this second. */
  until?: number;
  video?: "there" | "deleted";
  /** The capture it came from is still there. */
  capture: boolean;
  /** The damage one enemy takes before it is defeated, when not the usual. */
  tough?: number;
  /** Recorded by an early build, or read badly: values are missing. */
  gaps?: "old" | "noNames" | "noEnd";
}

const BIRD: Place = {
  kind: "activity",
  id: "Sample_WorldBoss",
  name: "Nestbound Bird",
  category: "Anomaly Hunt",
};
const TRICKS: Place = {
  kind: "instance",
  id: "Sample_Equipment",
  name: "Clock Tricks",
  category: "Sample Domain",
  level: 6,
};

const MIXED: Plan[] = [
  {
    hoursAgo: 0.2,
    seconds: 8,
    place: { kind: "openWorld" },
    team: [],
    enemies: [],
    defeated: 0,
    capture: true,
  },
  {
    hoursAgo: 0.6,
    seconds: 68.4,
    place: BIRD,
    team: ["Zankou", "Daffodill", "Blackbird"],
    enemies: ["Nestbound Bird"],
    defeated: 1,
    video: "there",
    capture: true,
  },
  {
    hoursAgo: 1.4,
    seconds: 24.7,
    place: TRICKS,
    team: ["Zankou", "Nitsa"],
    enemies: ["Octowpus", "Octowpus 2", "Octowpus 3", "Cone Head", "Cone Head 2", "Shutterling"],
    defeated: 4,
    video: "deleted",
    capture: true,
  },
  {
    hoursAgo: 3,
    seconds: 3.6,
    place: { kind: "openWorld" },
    team: ["Zankou"],
    enemies: ["Shutterling"],
    defeated: 1,
    capture: true,
  },
  {
    hoursAgo: 25,
    seconds: 302.6,
    place: { ...BIRD, name: "Black Tome" },
    team: ["Zankou", "Nitsa"],
    enemies: ["Black Tome"],
    defeated: 0,
    quiet: 111,
    until: 138,
    capture: true,
  },
  {
    hoursAgo: 26,
    seconds: 245,
    place: TRICKS,
    team: ["Zankou", "Daffodill", "Blackbird", "Nitsa"],
    enemies: ["Octowpus", "Cone Head"],
    defeated: 0,
    capture: true,
  },
  ...[27, 28.5, 51].map((hoursAgo) => ({
    hoursAgo,
    seconds: 74 + (hoursAgo % 7) * 3,
    place: BIRD,
    team: ["Zankou", "Daffodill", "Blackbird"],
    enemies: ["Nestbound Bird"],
    defeated: hoursAgo === 51 ? 0 : 1,
    capture: true,
  })),
  {
    hoursAgo: 73,
    seconds: 16.2,
    place: null,
    team: ["Nitsa"],
    enemies: ["Cone Head", "Cone Head 2"],
    defeated: 2,
    capture: false,
  },
];

const TEAM = ["Zankou", "Daffodill", "Blackbird", "Nitsa"];

const crowd = (name: string, count: number) =>
  Array.from({ length: count }, (_, index) => (index === 0 ? name : `${name} ${index + 1}`));

/**
 * The sets of fights by name. `empty` has none, as on a first start. `mixed`
 * has one of each kind and is what the preview shows when nothing is asked.
 */
export const SEEDS = {
  empty: [],
  mixed: MIXED,
  /** Fights in which nobody dealt damage, and nothing else. */
  quiet: [
    { hoursAgo: 0.3, seconds: 8, place: { kind: "openWorld" }, capture: true },
    { hoursAgo: 2, seconds: 95, place: BIRD, capture: true },
    { hoursAgo: 30, seconds: 0.4, place: null, capture: false },
  ].map((plan): Plan => ({ ...(plan as Plan), team: [], enemies: [], defeated: 0 })),
  /** One fight of a few seconds. */
  short: [
    {
      hoursAgo: 0.1,
      seconds: 2.9,
      place: { kind: "openWorld" },
      team: ["Blackbird"],
      enemies: ["Shutterling"],
      defeated: 1,
      capture: true,
    },
  ],
  /** One fight of twenty minutes, whose video was deleted. */
  long: [
    {
      hoursAgo: 1,
      seconds: 1_200,
      place: { ...BIRD, name: "Black Tome" },
      team: TEAM,
      enemies: ["Black Tome", "Cone Head"],
      defeated: 1,
      tough: 40_000_000,
      video: "deleted",
      capture: true,
    },
  ],
  /** One fight with more than fifty enemies of three kinds. */
  crowd: [
    {
      hoursAgo: 0.5,
      seconds: 210,
      place: TRICKS,
      team: TEAM,
      enemies: [...crowd("Octowpus", 24), ...crowd("Cone Head", 20), ...crowd("Shutterling", 16)],
      defeated: 52,
      tough: 60_000,
      capture: true,
    },
  ],
  /** Fights with values missing: old records, unknown names, no end. */
  gaps: [
    {
      hoursAgo: 2,
      seconds: 41,
      place: { kind: "openWorld" },
      team: ["Zankou", "Nitsa"],
      enemies: ["Cone Head", "49be4de0"],
      defeated: 1,
      capture: true,
      gaps: "noEnd",
    },
    {
      hoursAgo: 20,
      seconds: 63,
      place: BIRD,
      team: ["Zankou", "Daffodill"],
      enemies: ["2383a94b", "2383a94b 2", "boss_12"],
      defeated: 1,
      capture: true,
      gaps: "noNames",
    },
    {
      hoursAgo: 400,
      seconds: 77,
      place: null,
      team: ["Zankou", "Daffodill", "Blackbird"],
      enemies: ["Nestbound Bird"],
      defeated: 1,
      video: "deleted",
      capture: false,
      gaps: "old",
    },
  ],
} satisfies Record<string, Plan[]>;

export type SeedName = keyof typeof SEEDS;

export const isSeed = (name: string | null): name is SeedName =>
  name !== null && Object.hasOwn(SEEDS, name);

/** Take out of a fight what its record would lack. */
function withGaps(detail: FightDetail, gaps: Plan["gaps"]): FightDetail {
  const { fight } = detail;
  if (gaps === "noEnd") {
    return { ...detail, fight: { ...fight, endedAtUs: null } };
  }
  if (gaps === "noNames") {
    return {
      ...detail,
      entries: detail.entries.map((entry) => {
        if (entry.kind === "skill") return { ...entry, section: null, ability: null };
        if (entry.kind === "hit") return { ...entry, effect: null, dealtBy: null, after: null };
        return entry;
      }),
    };
  }
  // The first builds: no critical hits, Break bars, elements or effects, and
  // no word about when the rate starts or ends.
  return {
    ...detail,
    fight: {
      ...fight,
      firstHitUs: null,
      pausedBeforeHitUs: 0,
      lastHitUs: null,
      pausedAfterHitUs: 0,
      dropped: 12,
    },
    entries: detail.entries.map((entry) => {
      if (entry.kind !== "hit") return entry;
      const { critical: _c, breakBar: _b, element: _e, ability: _a, ...hit } = entry;
      return { ...hit, effect: null, dealtBy: hit.after };
    }),
  };
}

function make(id: number, plan: Plan, nowUs: number, random: () => number): FightDetail {
  const startedAtUs = Math.round(nowUs - plan.hoursAgo * HOUR);
  const endedAtUs = startedAtUs + Math.round(plan.seconds * SECOND);
  const entries: FightEntry[] = [];
  const at = (seconds: number) => startedAtUs + Math.round(seconds * SECOND);
  const taken = new Map<string, EnemyTaken>();
  const dealt = new Map<string, { damage: number; hits: number }>();
  const bars = new Map<string, number>();
  const until = (plan.until ?? plan.seconds) - 2;
  /** A hit nobody's attack dealt: a reaction's, or the damage of a Break. */
  const extra = (seconds: number, who: string, effect: string, damage: number, element: number) => {
    const target = plan.enemies.find((name) => !taken.get(name)?.defeated);
    if (!target || seconds > until + 1) return;
    const enemy = taken.get(target) ?? { name: target, damage: 0, hits: 0, defeated: false };
    enemy.damage += damage;
    enemy.hits += 1;
    taken.set(target, enemy);
    const its = dealt.get(who) ?? { damage: 0, hits: 0 };
    its.damage += damage;
    its.hits += 1;
    dealt.set(who, its);
    entries.push({
      atUs: at(seconds),
      kind: "hit",
      attacker: who,
      target,
      damage,
      effect,
      element,
      dealtBy: effect,
      after: null,
      defeated: false,
      byPlayer: true,
    });
  };
  let pausedUs = 0;
  let t = plan.quiet ?? 0;
  let turn = 0;
  let buffId = 50;
  const stacks = new Map<string, number>();
  /** The buff of `who`, put on at `seconds` into the fight. */
  const buff = (who: string, seconds: number) => {
    const its = BUFFS[who];
    if (!its) return;
    const count = Math.min(5, (stacks.get(who) ?? 0) + 1);
    stacks.set(who, count);
    const runsOut = its.seconds !== null && seconds + its.seconds < until;
    // Put on again, it replaces the one still on.
    const last = entries.findLast((entry) => entry.kind === "buff" && entry.character === who);
    if (last?.kind === "buff" && (last.endedUs === null || last.endedUs > at(seconds))) {
      last.endedUs = at(seconds);
    }
    buffId += 1;
    entries.push({
      atUs: at(seconds),
      kind: "buff",
      part: 9_000,
      character: who,
      id: buffId,
      class: its.class,
      name: its.name,
      desc: its.desc,
      durationUs: its.seconds === null ? null : its.seconds * SECOND,
      stacks: its.stacks ? count : 1,
      endedUs: its.removed && runsOut && its.seconds !== null ? at(seconds + its.seconds) : null,
    });
  };
  // The first character came in with a buff from before the fight.
  if (plan.team[0] && BUFFS[plan.team[0]]) buff(plan.team[0], -12);
  if (plan.team.length === 0) {
    entries.push({ atUs: at(1.2), kind: "input", key: "W", action: null, heldUs: 2_400_000 });
    entries.push({ atUs: at(4.1), kind: "input", key: "Space", action: "Jump", heldUs: 90_000 });
  }
  while (plan.team.length > 0 && t < until) {
    const who = plan.team[Math.floor(turn / 5) % plan.team.length] ?? "";
    if (turn > 0 && turn % 5 === 0 && plan.team.length > 1) {
      const key = String(plan.team.indexOf(who) + 1);
      entries.push({ atUs: at(t), kind: "input", key, action: "Switch", heldUs: 110_000 });
      t += 0.3;
      const from = plan.team[(Math.floor(turn / 5) - 1) % plan.team.length] ?? "";
      // The one who left took a buff that lasts until removed out of view.
      const open = entries.findLast(
        (entry) =>
          entry.kind === "buff" &&
          entry.character === from &&
          entry.durationUs === null &&
          entry.endedUs === null,
      );
      if (open?.kind === "buff") open.goneUs = at(t);
      const reaction = reactionBetween(elementOf(from), elementOf(who));
      // The Cycle gauge is not always full.
      if (reaction && turn % 4 !== 0) {
        entries.push({
          atUs: at(t),
          kind: "skill",
          part: 9_000,
          abilityId: 100,
          character: who,
          section: "QTE",
          ability: `GA_Sample_${who}_QTE`,
        });
        // The assist puts one buff on both.
        for (const [index, name] of [from, who].entries()) {
          buffId += 1;
          entries.push({
            atUs: at(t),
            kind: "buff",
            part: 9_000 + index,
            character: name,
            id: buffId,
            class: "Buff_Sample_Team_Rally",
            name: "Rally Cry",
            desc: "The team's ATK up by 10% for 8 s after an assist.",
            durationUs: 8 * SECOND,
            stacks: 1,
            endedUs: at(t + 8),
          });
        }
        if (reaction === "Scorch") {
          const owner = from === "Zankou" ? from : who;
          for (let tick = 1; tick <= 15; tick++) {
            extra(t + tick, owner, "Buff_Reaction_5_new_1036", tick % 3 === 0 ? 18_867 : 5_159, 3);
          }
        } else if (reaction === "Nova") {
          extra(
            t + (REACTIONS.Nova.lastsUs ?? 0) / SECOND,
            "Blackbird",
            "Buff_Reaction_4_new",
            47_654,
            7,
          );
        }
        t += 0.9;
      } else {
        entries.push({
          atUs: at(t),
          kind: "skill",
          part: 9_000,
          abilityId: 100,
          character: who,
          section: "Appear",
          ability: null,
        });
        t += 0.4;
      }
    }
    const moves = MOVES[who] ?? [];
    const pick = moves[Math.floor(random() ** 1.4 * moves.length)];
    turn += 1;
    if (!pick) break;
    entries.push({
      atUs: at(t - 0.06),
      kind: "input",
      key: pick.key,
      action: pick.action,
      heldUs: Math.round((pick.held + random() * 0.05) * SECOND),
    });
    entries.push({
      atUs: at(t),
      kind: "skill",
      part: 9_000,
      abilityId: 100,
      character: who,
      section: pick.section,
      ability: null,
    });
    if (pick.key !== "LMB" && turn % 2 === 1) buff(who, t + 0.2);
    if (pick.hides && t + pick.hides < until) {
      entries.push({ atUs: at(t + 0.1), kind: "interface", shown: false });
      t += pick.hides;
      entries.push({ atUs: at(t), kind: "interface", shown: true });
      pausedUs += Math.round((pick.hides - 0.1) * SECOND);
    }
    for (let index = 0; index < pick.hits; index++) {
      const alive = plan.enemies.filter((name) => !taken.get(name)?.defeated);
      // An area attack finds two of them.
      for (const target of alive.slice(0, pick.hits > 2 ? 2 : 1)) {
        const damage = Math.round(pick.damage * (0.85 + random() * 0.4));
        // Each attack takes its own amount from the bar; an emptied bar is
        // full again by the next hit.
        const before = bars.get(target) ?? BREAK_BAR;
        const left = Math.max(0, before - (pick.hits > 2 ? 2.6 : 1.8));
        bars.set(target, left === 0 ? BREAK_BAR : left);
        const enemy = taken.get(target) ?? { name: target, damage: 0, hits: 0, defeated: false };
        enemy.damage += damage;
        enemy.hits += 1;
        const its = dealt.get(who) ?? { damage: 0, hits: 0 };
        its.damage += damage;
        its.hits += 1;
        dealt.set(who, its);
        // Enough for one of many; the last is left to the fight's end.
        const done = [...taken.values()].filter((one) => one.defeated).length;
        enemy.defeated =
          plan.enemies.length > 1 &&
          done < plan.defeated &&
          enemy.damage > (plan.tough ?? 160_000 / plan.team.length);
        taken.set(target, enemy);
        entries.push({
          atUs: at(t + 0.25 + (index * pick.takes) / (pick.hits + 1)),
          kind: "hit",
          attacker: who,
          ...(pick.attack === "Coordinated Attack" ? { reportedBy: "Zankou" } : {}),
          target,
          damage,
          effect: `GE_Sample_${who}_${pick.section}_Damage`,
          ability: `GA_Sample_${who}_${pick.section.replace(/\d+$/, "")}`,
          element: ELEMENT[elementOf(who) ?? ""] ?? 0,
          dealtBy: pick.attack,
          after: pick.section,
          defeated: enemy.defeated,
          byPlayer: true,
          critical: damage % 5 < 3,
          breakBar: {
            taken: before - left,
            hits: 1,
            left,
            max: BREAK_BAR,
            emptied: left === 0,
          },
        });
        if (left === 0) {
          const when = t + 0.4 + (index * pick.takes) / (pick.hits + 1);
          extra(when, who, "Buff_Tenacity_damage", 96_000, 0);
        }
      }
    }
    if (turn % 7 === 3) {
      entries.push({
        atUs: at(t + 0.4),
        kind: "hit",
        attacker: plan.enemies[0] ?? "",
        target: who,
        damage: Math.round(900 + random() * 1_500),
        effect: null,
        dealtBy: null,
        after: null,
        defeated: false,
        byPlayer: false,
      });
    }
    t += pick.takes;
  }
  entries.sort((a, b) => a.atUs - b.atUs);
  // One enemy alone is defeated by the last hit.
  const hits = entries.filter((entry) => entry.kind === "hit").filter((hit) => hit.byPlayer);
  const last = hits.at(-1);
  const only = plan.enemies.length === 1 && last && taken.get(last.target);
  if (only && plan.defeated > 0) {
    last.defeated = true;
    only.defeated = true;
  }
  const firstHitUs = hits[0]?.atUs ?? null;
  const lastHitUs = hits.at(-1)?.atUs ?? null;
  const detail: FightDetail = {
    id,
    sessionId: plan.capture ? 40 - Math.floor(plan.hoursAgo) : null,
    rereadAtUs: null,
    fight: {
      index: id,
      startedAtUs,
      endedAtUs,
      hits: hits.length,
      damage: hits.reduce((sum, hit) => sum + hit.damage, 0),
      dealt: [...dealt].map(([name, its]) => ({ name, ...its })),
      pausedUs,
      pausedSinceUs: null,
      // On the summary the app sends; the overlay's own type may lack them.
      // The made-up hides all come before a move's hits: none after the last.
      ...{ firstHitUs, pausedBeforeHitUs: 0, lastHitUs, pausedAfterHitUs: 0 },
      place: plan.place,
      ...(plan.video ? { video: `fight-sample-${id}.mp4` } : {}),
      dropped: 0,
      enemies: [...taken.values()].sort((a, b) => b.damage - a.damage),
    },
    entries,
    locked: false,
    videoExists: plan.video === "there",
    videoKeptUntilUs: plan.video === "there" ? endedAtUs + KEPT_FOR : null,
    capture: plan.capture ? "C:\\Users\\you\\captures\\sample.pcap" : null,
  };
  return plan.gaps ? withGaps(detail, plan.gaps) : detail;
}

/** The fights of a set, newest first, `again` more times on earlier days. */
export function seedFights(seedName: SeedName, nowUs: number, again = 0): FightDetail[] {
  let seed = 0x4649_4748;
  const random = () => {
    seed = (Math.imul(seed, 1_664_525) + 1_013_904_223) >>> 0;
    return seed / 0x1_0000_0000;
  };
  const set: Plan[] = SEEDS[seedName];
  const plans = Array.from({ length: again + 1 }, (_, round) =>
    set.map((plan) => ({ ...plan, hoursAgo: plan.hoursAgo + round * 75 })),
  )
    .flat()
    .sort((a, b) => a.hoursAgo - b.hoursAgo);
  return plans.map((plan, index) => make(plans.length - index, plan, nowUs, random));
}

/** The part of the simulated backend that holds fights. */
export function createMockFights(
  nowUs: number,
  /** How many times to play all of the plans again, on earlier days. */
  again = 0,
  seedName: SeedName = "mixed",
): Pick<
  Backend,
  "fights" | "fight" | "rereadFights" | "openFightVideo" | "showFightVideo" | "setFightLocked"
> {
  const fights = seedFights(seedName, nowUs, again);
  let revision = 1;
  const shown = new Set<number>();
  const find = (id: number) => {
    const fight = fights.find((one) => one.id === id);
    if (!fight) throw new Error(`no fight ${id} is stored`);
    return fight;
  };
  return {
    fights: async (limit, known) => {
      if (known === String(revision)) return null;
      const listed: StoredFight[] = fights.map(({ id, sessionId, rereadAtUs, locked, fight }) => ({
        id,
        sessionId,
        rereadAtUs,
        locked,
        fight,
      }));
      return {
        revision: String(revision),
        total: fights.length,
        unreadable: 0,
        unreadableLocked: 0,
        fights: listed.slice(0, limit),
      };
    },
    fight: async (id) => ({ ...find(id) }),
    rereadFights: async (id) => {
      await new Promise((resolve) => setTimeout(resolve, 600));
      const asked = id === null ? fights : [find(id)];
      const readable = asked.filter((one) => one.capture !== null);
      for (const one of readable) one.rereadAtUs = Date.now() * 1_000;
      revision += 1;
      return {
        read: readable.map(({ id: which, fight }) => ({
          id: which,
          startedAtUs: fight.startedAtUs,
          // One of them finds hits the first reading had missed.
          hitsBefore: which === 4 ? fight.hits - 11 : fight.hits,
          hitsAfter: fight.hits,
          damageBefore: which === 4 ? fight.damage - 86_420 : fight.damage,
          damageAfter: fight.damage,
          // Another one's capture no longer gives what two of its hits know.
          kept: which === 2 ? 2 : 0,
        })),
        failed: asked
          .filter((one) => one.capture === null)
          .map(({ id: which, fight }) => ({
            id: which,
            startedAtUs: fight.startedAtUs,
            reason: "the capture it was seen in is not known",
          })),
      };
    },
    openFightVideo: async () => {
      throw new Error("the browser preview has no videos to open");
    },
    setFightLocked: async (id, locked) => {
      const fight = find(id);
      fight.locked = locked;
      const until = (fight.fight.endedAtUs ?? fight.fight.startedAtUs) + KEPT_FOR;
      fight.videoKeptUntilUs = fight.videoExists && !locked ? until : null;
      revision += 1;
      return { ...fight };
    },
    showFightVideo: async (id) => {
      // As long as making a small copy takes for a short fight.
      await new Promise((resolve) => setTimeout(resolve, 1_500));
      const name = find(id).fight.video ?? "fight-sample.mp4";
      const made = !shown.has(id);
      shown.add(id);
      return {
        small: name.replace(".mp4", "-small.mp4"),
        smallBytes: 9_240_000,
        made,
        problem: null,
      };
    },
  };
}

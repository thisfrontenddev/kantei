// Made from the Rust types by `bun run types`: do not edit.
// See apps/desktop/src-tauri/src/wire_types.rs.
// Timestamps ending in `Us` are microseconds since the Unix epoch.

/**
 * One thing a character did in a fight and what it dealt: the hits of one
 * kind of damage that landed close together.
 */
export type ActionView = {
  atUs: number,
  character: string | null,
  /** What dealt the damage: see `Hit::dealt_by`. */
  label: string,
  hits: number,
  damage: number,
  /**
   * Each target it damaged with what that one took, in the order they
   * were first hit.
   */
  targets: Array<TargetDamage>,
};

export type AppInfo = {
  version: string,
  dataDir: string,
  diagnostics: Diagnostics,
  /** "Capture while the game runs": the setting and where it stands. */
  autoCapture: AutoCaptureStatus,
  /** "Start with Windows": whether the startup task exists. */
  autostart: AutostartStatus,
  /** "Record fights": the setting and what it needs. */
  recorder: RecorderStatus,
  /** The overlay's settings. */
  overlay: OverlaySettings,
  /**
   * Where the game's traffic did not match what Kantei knows, the
   * report seen last first. null when the database could not be read;
   * the log says why.
   */
  drift: Array<DriftReport> | null,
};

export type AutoCaptureStatus = {
  enabled: boolean,
  state: AutoState,
  /** Why the last automatic start failed, while it is being retried. */
  error: string | null,
};

/** Where automatic capture stands, for display. */
export type AutoState = "off" | "needsAdmin" | "waitingForGame" | "capturing" | "manualCapture" | "paused" | "starting";

export type AutostartStatus = {
  /** Starting with the system is implemented for this operating system. */
  supported: boolean,
  /** The task exists. */
  enabled: boolean,
  /** The task starts this very executable. */
  pointsHere: boolean,
  /** What the task starts, when that is another program. */
  command: string | null,
};

/** What a hit did to its target's Break bar. */
export type BreakTaken = {
  /**
   * What the bar lost since its last value. null when that value came
   * before the capture began.
   */
  taken: number | null,
  /**
   * How many hits on the target `taken` is for: this one and those
   * before it since the last value. Some of them may have taken nothing.
   */
  hits: number,
  /** What is left of the bar. */
  left: number,
  /** The full bar, with what lowers it for the moment. */
  max: number | null,
  /** The bar was emptied: the target is Broken from here on. */
  emptied: boolean,
};

/** The Break bar of the enemy the player's characters hit last. */
export type BreakView = {
  target: string,
  left: number,
  max: number | null,
  /**
   * The bar was emptied and no hit has taken from it since: the enemy is
   * Broken, or its bar has filled up again unseen.
   */
  broken: boolean,
};

/** What the overlay shows of the record. */
export type CombatLogView = {
  /**
   * Every watched key, in the order of `WATCHED_KEYS`, and whether
   * each is down.
   */
  keys: Array<KeyView>,
  /** The latest fights, oldest first. */
  fights: Array<FightView>,
};

/** The live view of combat for front ends. */
export type CombatStatus = {
  /** The fight in progress, if any. */
  current: Fight | null,
  /** The fight that ended most recently. */
  last: Fight | null,
  /** Fights ended since the capture started. */
  fights: number,
  /** How many of those were started by hits, not by the fight state call. */
  startedByHits: number,
};

/** Damage one character dealt in a fight. */
export type Dealt = {
  name: string,
  damage: number,
  hits: number,
};

/** Damage one character dealt in a fight, with how often it was critical. */
export type DealtView = {
  name: string,
  damage: number,
  hits: number,
  /**
   * Hits that rolled for a critical one, and how many were: Break
   * damage and the few hits without a calculation do not roll.
   */
  rolled: number,
  critical: number,
};

export type Diagnostics = {
  /** Live capture is implemented for this operating system. */
  supported: boolean,
  /** The process has administrator rights (needed to capture). */
  elevated: boolean,
  /** Address of the interface a capture would listen on. */
  localIp: string | null,
  localIpError: string | null,
  /** Executable names being watched. */
  processNames: Array<string>,
  /** Running game client processes. */
  gamePids: Array<number>,
  /** Local ports the game currently has open. */
  gameUdpPorts: Array<number>,
  gameTcpPorts: Array<number>,
};

/** Direction relative to this machine. */
export type Direction = "outbound" | "inbound";

/** One report entry, as `nte drift` prints it and the app shows it. */
export type DriftReport = {
  /** Its row in the database; 0 for one read from a capture file. */
  id: number,
  /** The kind of mismatch, by its stored name (`fight_state_call`). */
  kind: string,
  /** The kind, as shown to the user. */
  title: string,
  /** What of that kind: a call number, an id, a failure's name. */
  key: string,
  kanteiVersion: string,
  /** The version of the game the built-in tables were made from. */
  gameDataVersion: string,
  /** The game client's version, when the traffic showed it. */
  gameVersion: string | null,
  expected: string,
  came: string,
  /** How often it was seen. */
  count: number,
  firstSeenUs: number,
  lastSeenUs: number,
  /** The capture it was last seen in, when it was stored from one. */
  sessionId: number | null,
  /** The smallest sample needed to adapt, as text. */
  sample: string,
  /**
   * `true` when this build of Kantei, with its game data, wrote the
   * report; `false` for one an earlier build left in the database.
   */
  current: boolean,
};

/** What one enemy took from the player's characters in a fight. */
export type EnemyTaken = {
  name: string,
  damage: number,
  hits: number,
  /** One of those hits defeated it. */
  defeated: boolean,
};

export type Fight = {
  startedAtUs: number,
  startedBy: FightStart,
  endedAtUs: number | null,
  endedBy: FightEnd | null,
  /** Hit reports sent during the fight. One report holds one or more hits. */
  hitReports: number,
  firstHitUs: number | null,
  lastHitUs: number | null,
};

/** Everything stored about one fight. */
export type FightDetail = {
  /** The fight's timeline, oldest first. */
  entries: Array<FightEntry>,
  /** Its video is there to be opened. */
  videoExists: boolean,
  /**
   * When the clean-up will delete that video; null when it will not:
   * the fight is locked, or videos are kept for good.
   */
  videoKeptUntilUs: number | null,
  /** Path of the capture it was seen in, when the file is still there. */
  capture: string | null,
  id: number,
  /** The capture it was seen in, when that is known. */
  sessionId: number | null,
  /** When it was last read again from that capture. */
  rereadAtUs: number | null,
  /** Its video is kept when old videos are cleaned up. */
  locked: boolean,
  fight: FightSummary,
};

/** How a fight ended. */
export type FightEnd = "stateCall" | "idle" | "captureEnded";

/** One line of a fight's record. */
export type FightEntry = {
  atUs: number,
} & ({
  "kind": "input",
  key: string,
  action: string | null,
  /** How long it was held; null while it still is. */
  heldUs: number | null,
} | {
  "kind": "skill",
  /** The part of a character the call was for. */
  part: number,
  /** The character's name, once it is known whose part that is. */
  character: string | null,
  section: string | null,
  /**
   * Logs written before the number was understood call it the
   * animation.
   */
  abilityId: number,
  /** The ability, as the game's files name it, when the capture says. */
  ability: string | null,
} | {
  "kind": "hit",
  /** Who the damage counts for. */
  attacker: string,
  /**
   * The attacker the game reported, when the hit counts for another
   * character: the one whose kit the effect belongs to.
   */
  reportedBy?: string,
  target: string,
  damage: number,
  /**
   * The gameplay effect that dealt it, as the game's files name it,
   * when the report says.
   */
  effect: string | null,
  /** The ability that effect belongs to, as the game's files name it. */
  ability?: string,
  /**
   * The element of the damage, by the game's number, when the client's
   * report says.
   */
  element?: number,
  /** What the game calls that damage, else the section in `after`. */
  dealtBy: string | null,
  /** The section the attacker started last, when one is linked. */
  after: string | null,
  defeated: boolean,
  /** Dealt by one of the player's characters to something else. */
  byPlayer: boolean,
  /**
   * Whether it was critical, when the client's report says. Absent
   * when the hit did not roll, and in records from before this was
   * read.
   */
  critical?: boolean,
  /** What it took from the target's Break bar, if anything. */
  breakBar?: BreakTaken,
} | {
  "kind": "buff",
  /** The part of a character it is on. */
  part: number,
  /** The character's name, once it is known whose part that is. */
  character: string | null,
  /**
   * The item's number on the part's list: the same effect put on
   * again gets a new one.
   */
  id: number,
  /**
   * The effect's class, as the game's files name it, when the
   * capture says.
   */
  class: string | null,
  /** What the game calls it, when it shows it to the player. */
  name: string | null,
  /** The game's description of it, when it shows it to the player. */
  desc?: string,
  /** How long it lasts by itself; null when it lasts until removed. */
  durationUs: number | null,
  stacks: number | null,
  /**
   * When the server put it on again, the last time: its duration
   * counts from then.
   */
  refreshedUs?: number,
  /** When the server removed it; null while that was not seen. */
  endedUs: number | null,
  /**
   * When the character left the player's view with the buff still
   * on: what came of it after was not seen.
   */
  goneUs?: number,
} | {
  "kind": "interface",
  shown: boolean,
});

/** The stored fights, newest first. */
export type FightList = {
  /** Changes whenever a stored fight does. */
  revision: string,
  /** How many are stored; the list may hold fewer. */
  total: number,
  /**
   * How many were left out of this list because their record cannot be
   * read. They are counted in `total`, and stay stored as they are.
   */
  unreadable: number,
  /**
   * How many of those are locked: the clean-up keeps the videos that could
   * be theirs.
   */
  unreadableLocked: number,
  fights: Array<StoredFight>,
};

/** What told the tracker a fight had started. */
export type FightStart = "stateCall" | "hits";

/**
 * A fight's record without its timeline: `FightLog` less its entries,
 * plus `enemies`. The database keeps it as JSON (`fight.summary`): older
 * records lack what was added after them, and still have to be read.
 */
export type FightSummary = {
  /** Counts fights since the capture started, from 1. */
  index: number,
  startedAtUs: number,
  endedAtUs: number | null,
  /** Where it started, when the capture says. */
  place: Place | null,
  /** Hits by the player's characters, and their damage. */
  hits: number,
  damage: number,
  dealt: Array<Dealt>,
  /**
   * How long the game hid its interface during the fight, hides that
   * have ended only; and since when it is hidden, while it is.
   */
  pausedUs: number,
  pausedSinceUs: number | null,
  /** File name of the video it is on, when one was made. */
  video?: string,
  /**
   * The first hit by one of the player's characters: damage per second
   * counts from here. null with damage dealt is a record from before
   * this was kept.
   */
  firstHitUs: number | null,
  /** The part of `paused_us` from before that hit. */
  pausedBeforeHitUs: number,
  /**
   * Their last hit: the rate of a fight that is over counts to here, not
   * to the game's "leave" call. null with damage dealt is a record from
   * before this was kept; the rate then runs to the end.
   */
  lastHitUs: number | null,
  /** The part of `paused_us` from after that hit. */
  pausedAfterHitUs: number,
  /** Lines lost from the front of a very long fight. */
  dropped: number,
  /** Most damage first. */
  enemies: Array<EnemyTaken>,
};

/** What the overlay shows of one fight. */
export type FightView = {
  index: number,
  startedAtUs: number,
  endedAtUs: number | null,
  hits: number,
  damage: number,
  dealt: Array<DealtView>,
  /** See `BreakView`; null until a hit takes from a Break bar. */
  breakBar: BreakView | null,
  /** How many times an enemy's Break bar was emptied. */
  breaks: number,
  /**
   * How long the game hid its interface during the fight, hides that
   * have ended only; and since when it is hidden, while it is.
   */
  pausedUs: number,
  pausedSinceUs: number | null,
  /**
   * The first hit by one of the player's characters, where damage per
   * second counts from; and the part of `paused_us` before it.
   */
  firstHitUs: number | null,
  pausedBeforeHitUs: number,
  /**
   * Their last hit, where the rate of a fight that is over counts to;
   * and the part of `paused_us` after it.
   */
  lastHitUs: number | null,
  pausedAfterHitUs: number,
  /** The latest actions, oldest first; only for the newest fight. */
  actions: Array<ActionView>,
};

export type FlowStat = {
  transport: Transport,
  remote: string,
  localPort: number,
  packetsIn: number,
  packetsOut: number,
  bytesIn: number,
  bytesOut: number,
  lastTsUs: number,
};

export type FoundString = {
  /**
   * Absolute bit offset of the first byte of the match (the length prefix
   * for length-prefixed strings).
   */
  bitOffset: number,
  text: string,
  /** `true` when the string was UTF-16 on the wire. */
  wide: boolean,
};

/**
 * The game's own counters for one kind of board, as the server sent them
 * at the latest login a capture saw. They are as old as that login: rolls
 * made since are not in them.
 *
 * Which number is which was worked out from one login (see
 * `nte_protocol::boards`): for the limited boards all three agreed with
 * the stored history.
 */
export type GameBoard = {
  /** The kind of board as the game names it, e.g. `CardPool_Character`. */
  pool: string,
  /** What that stands for, e.g. "Limited boards". */
  label: string,
  /** The stored history these counters belong to, when there is one. */
  selector: number | null,
  rollsSinceS: number,
  rollsSincePointsGift: number,
  /**
   * Rolls ever made on this kind of board, including those older than
   * the history the game still lists.
   */
  totalRolls: number,
  /** When a capture saw the login, microseconds since the Unix epoch. */
  seenAtUs: number,
  /** The same instant as `YYYY-MM-DD HH:MM:SS` in UTC. */
  seenAt: string,
};

/** A watched key and whether it is down, for the overlay. */
export type KeyView = {
  name: string,
  down: boolean,
};

/** Where the player is, and since when. */
export type Location = {
  place: Place,
  /** When the server said so. */
  sinceUs: number,
};

export type Mode = "idle" | "live";

/** A fight that could not be read again; its record is as it was. */
export type NotReread = {
  id: number,
  startedAtUs: number,
  reason: string,
};

/**
 * A widget being dragged: which one, by its place in the page's list, and
 * how far the cursor has moved since it was grabbed, in physical pixels.
 */
export type OverlayDrag = {
  widget: number,
  dx: number,
  dy: number,
};

export type OverlaySettings = {
  /** Show the overlay over the game's window. */
  enabled: boolean,
};

/** Everything the overlay page draws. */
export type OverlayState = {
  status: Status,
  log: CombatLogView,
  /** The overlay is over the game right now. */
  shown: boolean,
  /** Alt is held over the game: widgets can be dragged. */
  movable: boolean,
  /** The widget being dragged, and how far. */
  drag: OverlayDrag | null,
  /** Now, on the clock the log's times are on. */
  nowUs: number,
};

export type PacketDetail = {
  summary: PacketSummary,
  /** Payload as lowercase hex. */
  payloadHex: string,
  /** Length-prefixed strings with their bit positions. */
  fstrings: Array<FoundString>,
  /** Unprefixed printable runs (noisier). */
  asciiRuns: Array<FoundString>,
};

export type PacketSummary = {
  /** Monotonic within one epoch, starting at 1. */
  id: number,
  tsUs: number,
  direction: Direction,
  transport: Transport,
  localPort: number,
  /** Remote endpoint as `ip:port`. */
  remote: string,
  /** Payload length in bytes (transport headers excluded). */
  len: number,
  label: string | null,
  strings: Array<string>,
};

/** A place the player can be in. */
export type Place = {
  "kind": "openWorld"
} | {
  "kind": "instance",
  /** The game's internal id, such as `DLC_equipment_001`. */
  id: string,
  /** The name the game shows, when known. */
  name: string | null,
  /** The game's name for the group the instance is listed under. */
  category: string | null,
  /** Believed to be the difficulty chosen. */
  level: number,
} | {
  "kind": "activity",
  /**
   * Its row in the game's `DT_GameplayEntrance` table, such as
   * `WorldBoss_Boss33`.
   */
  id: string,
  /** For a world boss, the boss's name, when known. */
  name: string | null,
  /** What the game calls the fight ("Anomaly Hunt"), when known. */
  category: string | null,
};

export type PollResult = {
  /** Bumps whenever the loaded packets are replaced; ids restart at 1. */
  epoch: number,
  status: Status,
  stats: Stats,
  packets: Array<PacketSummary>,
  /** Oldest id still held in memory, if any. */
  firstId: number | null,
  /** Newest id, if any. */
  lastId: number | null,
  /** More packets are available after the returned ones. */
  hasMore: boolean,
};

/** One line of the in-game history. */
export type PullEntry = {
  /**
   * Which kind of board the history belongs to (8 = limited character
   * boards), when the reply carried it. Pity is counted per selector.
   */
  selector: number | null,
  /**
   * Page the entry is on in game, when known: read from the reply for one
   * capture, counted from the newest entry for the stored history (so it
   * is as of the last time page 1 was seen, and unknown below a gap).
   */
  page: number | null,
  /** Position on that page, starting at 1; 0 when the page is unknown. */
  slot: number,
  /**
   * Entries may be missing between this entry and the next older one (or,
   * for the oldest entry, the game may list older ones).
   */
  gapBefore: boolean,
  /**
   * First field of the record: the dice roll for 1 to 6, see `PullOrigin`
   * for the other values.
   */
  roll: number,
  origin: PullOrigin,
  /** Reward id as the game names it. */
  reward: string,
  /** Display name, when the names table has one for the id. */
  name: string | null,
  /** Rank letter (`S`, `A`, `B`), when the names table has one. */
  rank: string | null,
  kind: RewardKind,
  quantity: number,
  /** Ids of the items granted on top of the reward. */
  bonus: Array<string>,
  /** The same items by display name, falling back to the id. */
  bonusNames: Array<string>,
  pool: string,
  /** Board id as the game names it, e.g. `Lottery_YeErMu`. */
  banner: string,
  /** The board's display name, when the names table has one. */
  bannerName: string | null,
  /** Microseconds since the Unix epoch, as the server wrote the time. */
  timeUs: number,
  /** The same instant as `YYYY-MM-DD HH:MM:SS`, without time-zone conversion. */
  time: string,
};

export type PullHistory = {
  /** Distinct pages decoded. */
  pages: number,
  /** Replies for a page that had already been seen (the later one wins). */
  repeatedPages: number,
  /** Replies that carry pull records but not in the layout we know. */
  unreadablePages: number,
  /** Page numbers missing between the first and last page seen, per board. */
  missingPages: Array<number>,
  entries: Array<PullEntry>,
  /** One summary per kind of board found in `entries`. */
  summaries: Array<PullSummary>,
};

/**
 * How an entry was earned, read from the record's first field.
 *
 * The dice range is our own observation. 0 as a Points Gift fits the first
 * capture (such rows come every 10 dice rolls and are all A-rank). -1 as a
 * "Chase Reward" is taken from the `nte-exporter` project's notes and has not
 * been checked against the game.
 */
export type PullOrigin = "dice" | "pointsGift" | "chaseReward" | "unknown";

/** Pull history together with where it was read from. */
export type PullReport = {
  /**
   * The one capture the history was read from; null for the history
   * stored across captures.
   */
  sessionId: number | null,
  /** Path of that capture's pcap file. */
  source: string | null,
  /** When that capture started, microseconds since the Unix epoch. */
  capturedAtUs: number | null,
  history: PullHistory,
  /**
   * The game's own counters per kind of board, from the latest login a
   * capture saw. Empty for the pages of one capture.
   */
  gameBoards: Array<GameBoard>,
  rules: PullRules,
};

/**
 * The board rules the summary relies on.
 *
 * From the game's own rule text (English, version 1.6.6), which words them
 * the same way for limited boards and for the permanent board: the S-rank
 * character is guaranteed within 90 rolls, the rate goes up after 70 rolls
 * without one, and every 10 rolls grant a Points Gift. All limited boards
 * share one counter.
 */
export type PullRules = {
  guarantee: number,
  rateUpAfter: number,
  pointsGiftEvery: number,
};

/**
 * Counts for one kind of board, derived from the history alone.
 *
 * These are counts of the entries known, not the game's own counters. One
 * case is untested: a character granted by the 90-roll guarantee, where the
 * rule text says the piece "will not move". If the game records that with a
 * roll of 0 it would be counted here as a Points Gift.
 */
export type PullSummary = {
  selector: number | null,
  /** What the selector stands for, e.g. "Limited boards". */
  label: string,
  entries: number,
  diceRolls: number,
  pointsGifts: number,
  chaseRewards: number,
  /** Oldest first. */
  sCharacters: Array<SRankPull>,
  /** Dice rolls made since the latest S-rank character. */
  rollsSinceS: number,
  /**
   * True when the figure above is only a minimum: entries may be missing
   * since the latest S-rank character, or none is known at all.
   */
  rollsSinceSOpen: boolean,
  /** Dice rolls made since the latest Points Gift. */
  rollsSincePointsGift: number,
  /** True when that figure is only a minimum, as above. */
  rollsSincePointsGiftOpen: boolean,
  /** Places inside the history where entries may be missing. */
  gaps: number,
  /** The game may list entries older than the oldest one known. */
  olderMayExist: boolean,
  /**
   * How many pages the game said this history has, and when it said so
   * (stored history only; the game sends it when the history opens).
   */
  inGamePages: number | null,
  inGamePagesAtUs: number | null,
  /**
   * The in-game page to open next to fill in what is missing, and the last
   * page worth opening when the game's page count is known. Both are
   * null when nothing is known to be missing.
   */
  nextPage: number | null,
  lastPage: number | null,
  /** When page 1 was last seen (stored history only). */
  syncedAtUs: number | null,
};

/** Traffic within one wall-clock second. */
export type RateBucket = {
  /** Second since the Unix epoch. */
  t: number,
  packetsIn: number,
  packetsOut: number,
  bytesIn: number,
  bytesOut: number,
};

/** The "record fights" setting and what it needs, for front ends. */
export type RecorderStatus = {
  enabled: boolean,
  /** The ffmpeg that would be used, or null when there is none on `PATH`. */
  ffmpeg: string | null,
  /** Where videos and the fight log go. */
  directory: string,
  /**
   * How many days a fight's video is kept before the clean-up deletes
   * it; null keeps every video.
   */
  keepDays: number | null,
  /** How many fight videos are in that folder now, and their size. */
  videos: number,
  videoBytes: number,
};

/** A fight that was read again: what was stored, and what is now. */
export type Reread = {
  id: number,
  startedAtUs: number,
  hitsBefore: number,
  hitsAfter: number,
  damageBefore: number,
  damageAfter: number,
  /**
   * Hits whose Critical, Break bar, element or effect data the new
   * reading did not give: they kept the stored data.
   */
  kept: number,
};

export type RereadReport = {
  read: Array<Reread>,
  failed: Array<NotReread>,
};

/** What kind of thing an id refers to, told from the shape of the id. */
export type RewardKind = "character" | "arc" | "cosmetic" | "item";

/** An S-rank character in the history, with what it took to get there. */
export type SRankPull = {
  time: string,
  timeUs: number,
  banner: string,
  bannerName: string | null,
  reward: string,
  name: string | null,
  origin: PullOrigin,
  /** Dice rolls since the previous S-rank character, this one included. */
  rolls: number,
  /**
   * True when `rolls` is only a minimum: entries may be missing somewhere
   * in that stretch, or it began before the oldest entry known.
   */
  open: boolean,
};

/** One recorded capture. Timestamps are microseconds since the Unix epoch. */
export type SessionRow = {
  id: number,
  startedAtUs: number,
  /** null while the capture runs, or if the app exited without stopping it. */
  endedAtUs: number | null,
  pcapPath: string,
  packets: number,
  bytes: number,
  note: string | null,
};

/** What "Show in Explorer" did with a fight's video. */
export type ShownVideo = {
  /** File name of the small copy to send, when there is one. */
  small: string | null,
  smallBytes: number,
  /** The small copy was made now, not found. */
  made: boolean,
  /** Why there is no small copy; the video itself is shown then. */
  problem: string | null,
};

export type Stats = {
  packetsIn: number,
  packetsOut: number,
  bytesIn: number,
  bytesOut: number,
  /** One bucket per second for the most recent window, oldest first, gaps filled with zeros. */
  series: Array<RateBucket>,
  /** Busiest remote endpoints by payload bytes. */
  flows: Array<FlowStat>,
  flowCount: number,
};

export type Status = {
  mode: Mode,
  /** Database id of the running (or just finished) live session. */
  sessionId: number | null,
  /** Where the loaded packets came from: a pcap path, or "sample". */
  source: string | null,
  localIp: string | null,
  /** `true` when only the game's traffic is kept (the default). */
  filtering: boolean,
  /** Process ids of the running game client, when filtering. */
  gamePids: Array<number>,
  startedAtUs: number | null,
  /** When the newest packet kept was sent or received. */
  lastPacketUs: number | null,
  /** Packets seen on the wire that did not belong to the game. */
  ignoredPackets: number,
  /** Why the last capture stopped, if it stopped on its own. */
  lastError: string | null,
  /** Fights seen by the running capture. */
  combat: CombatStatus,
  /** File name of the fight recording in progress, if any. */
  recording: string | null,
  /** Where the player is, once the game server has said. */
  location: Location | null,
};

/** One stored fight, as a list shows it. */
export type StoredFight = {
  id: number,
  /** The capture it was seen in, when that is known. */
  sessionId: number | null,
  /** When it was last read again from that capture. */
  rereadAtUs: number | null,
  /** Its video is kept when old videos are cleaned up. */
  locked: boolean,
  fight: FightSummary,
};

/** What one target took from an action. */
export type TargetDamage = {
  name: string,
  damage: number,
};

export type Transport = "udp" | "tcp";

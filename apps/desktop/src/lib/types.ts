// Mirrors the Rust types in crates/nte-engine/src/model.rs (camelCase JSON).
// Timestamps ending in `Us` are microseconds since the Unix epoch.

export type Mode = "idle" | "live";
export type Direction = "inbound" | "outbound";
export type Transport = "udp" | "tcp";

export interface Status {
  mode: Mode;
  sessionId: number | null;
  /** A pcap path, or "sample". */
  source: string | null;
  localIp: string | null;
  /** Only the game's traffic is kept. */
  filtering: boolean;
  gamePids: number[];
  startedAtUs: number | null;
  /** When the newest packet kept was sent or received. */
  lastPacketUs?: number | null;
  ignoredPackets: number;
  lastError: string | null;
  /** Fights seen by the running capture. */
  combat: CombatStatus;
  /** File name of the fight recording in progress, if any. */
  recording: string | null;
  /** Where the player is, once the game server has said. */
  location: Location | null;
}

/** A place the player can be in. */
export type Place =
  | { kind: "openWorld" }
  | {
      kind: "instance";
      /** The game's internal id, such as `DLC_equipment_001`. */
      id: string;
      /** The name the game shows, when known. */
      name: string | null;
      /** What the instance is for, when its id says. */
      category: string | null;
      /** Believed to be the difficulty chosen. */
      level: number;
    }
  | {
      /** A marked part of the open world: a world boss's arena. */
      kind: "activity";
      /** Its row in the game's `DT_GameplayEntrance` table, such as `WorldBoss_Boss33`. */
      id: string;
      /** The name the game shows, when known: the boss's. */
      name: string | null;
      /** What the game calls that kind of fight, when known. */
      category: string | null;
    };

export interface Location {
  place: Place;
  sinceUs: number;
}

/** What told the app a fight had started: the game's own call, or hits alone. */
export type FightStart = "stateCall" | "hits";
export type FightEnd = "stateCall" | "idle" | "captureEnded";

export interface Fight {
  startedAtUs: number;
  startedBy: FightStart;
  endedAtUs: number | null;
  endedBy: FightEnd | null;
  /** One report holds one or more hits. */
  hitReports: number;
  firstHitUs: number | null;
  lastHitUs: number | null;
}

export interface CombatStatus {
  /** The fight in progress, if any. */
  current: Fight | null;
  /** The fight that ended most recently. */
  last: Fight | null;
  /** Fights ended since the capture started. */
  fights: number;
  /** How many of those were noticed by their hits only. */
  startedByHits: number;
}

export interface PacketSummary {
  id: number;
  tsUs: number;
  direction: Direction;
  transport: Transport;
  localPort: number;
  remote: string;
  /** Payload bytes. */
  len: number;
  label: string | null;
  strings: string[];
}

export interface FoundString {
  /** Absolute bit offset of the match (its length prefix, when it has one). */
  bitOffset: number;
  text: string;
  wide: boolean;
}

export interface PacketDetail {
  summary: PacketSummary;
  payloadHex: string;
  fstrings: FoundString[];
  asciiRuns: FoundString[];
}

export interface RateBucket {
  /** Second since the Unix epoch. */
  t: number;
  packetsIn: number;
  packetsOut: number;
  bytesIn: number;
  bytesOut: number;
}

export interface FlowStat {
  transport: Transport;
  remote: string;
  localPort: number;
  packetsIn: number;
  packetsOut: number;
  bytesIn: number;
  bytesOut: number;
  lastTsUs: number;
}

export interface Stats {
  packetsIn: number;
  packetsOut: number;
  bytesIn: number;
  bytesOut: number;
  series: RateBucket[];
  flows: FlowStat[];
  flowCount: number;
}

export interface PollResult {
  /** Changes whenever the loaded packets are replaced; ids restart at 1. */
  epoch: number;
  status: Status;
  stats: Stats;
  packets: PacketSummary[];
  firstId: number | null;
  lastId: number | null;
  hasMore: boolean;
}

export interface SessionRow {
  id: number;
  startedAtUs: number;
  endedAtUs: number | null;
  pcapPath: string;
  packets: number;
  bytes: number;
  note: string | null;
}

// Pull history: mirrors crates/nte-engine/src/pulls.rs and `PullReport` in engine.rs.

export type PullOrigin = "dice" | "pointsGift" | "chaseReward" | "unknown";
export type RewardKind = "character" | "arc" | "cosmetic" | "item";

/** One line of the in-game history. */
export interface PullEntry {
  /** Kind of board the history belongs to (8 = limited character boards). */
  selector: number | null;
  /** In-game page; null where entries above it may be missing, so it is unknown. */
  page: number | null;
  /** Position on the page, starting at 1 (0 when the page is unknown). */
  slot: number;
  /** Entries may be missing between this one and the next older one known. */
  gapBefore: boolean;
  /** The dice roll for 1 to 6; see `origin` for other values. */
  roll: number;
  origin: PullOrigin;
  /** Reward id as the game names it. */
  reward: string;
  name: string | null;
  /** Rank letter (S, A, B), when known. */
  rank: string | null;
  kind: RewardKind;
  quantity: number;
  bonus: string[];
  bonusNames: string[];
  pool: string;
  /** Board id, e.g. "Lottery_YeErMu". */
  banner: string;
  bannerName: string | null;
  timeUs: number;
  /** "YYYY-MM-DD HH:MM:SS" exactly as the server sent it (time zone unconfirmed). */
  time: string;
}

export interface SRankPull {
  time: string;
  timeUs: number;
  banner: string;
  bannerName: string | null;
  reward: string;
  name: string | null;
  origin: PullOrigin;
  /** Dice rolls since the previous S-rank character, this one included. */
  rolls: number;
  /** `rolls` is only a minimum: entries may be missing somewhere in the stretch. */
  open: boolean;
}

/** Counters for one kind of board, counted from the history alone. */
export interface PullSummary {
  selector: number | null;
  label: string;
  entries: number;
  diceRolls: number;
  pointsGifts: number;
  chaseRewards: number;
  /** Oldest first. */
  sCharacters: SRankPull[];
  rollsSinceS: number;
  /** `rollsSinceS` is a minimum: entries may be missing since the latest S-rank character. */
  rollsSinceSOpen: boolean;
  rollsSincePointsGift: number;
  rollsSincePointsGiftOpen: boolean;
  /** Places inside the history where entries may be missing. */
  gaps: number;
  /** The game may list entries older than the oldest one known. */
  olderMayExist: boolean;
  /** How many pages (five entries each) the game said the history has, and when (stored history only). */
  inGamePages: number | null;
  inGamePagesAtUs: number | null;
  /** The in-game page to open next, and the last one worth opening; null when nothing is known to be missing. */
  nextPage: number | null;
  lastPage: number | null;
  /** When page 1 was last seen (stored history only). */
  syncedAtUs: number | null;
}

export interface PullHistory {
  pages: number;
  repeatedPages: number;
  unreadablePages: number;
  missingPages: number[];
  /** Newest first. */
  entries: PullEntry[];
  summaries: PullSummary[];
}

/** Board rules from the game's rule text. */
export interface PullRules {
  guarantee: number;
  rateUpAfter: number;
  pointsGiftEvery: number;
}

/**
 * The game's own counters for one kind of board, as the server sent them at
 * the latest login a capture saw. Rolls made since that login are not in them.
 */
export interface GameBoard {
  /** The kind of board as the game names it, e.g. `CardPool_Character`. */
  pool: string;
  label: string;
  /** The stored history these counters belong to, when there is one. */
  selector: number | null;
  rollsSinceS: number;
  rollsSincePointsGift: number;
  /** Rolls ever made on this kind of board, including ones older than the history the game lists. */
  totalRolls: number;
  seenAtUs: number;
  /** The same instant as `YYYY-MM-DD HH:MM:SS` in UTC. */
  seenAt: string;
}

export interface PullReport {
  /** The one capture the history was read from; null for the history stored across captures. */
  sessionId: number | null;
  source: string | null;
  capturedAtUs: number | null;
  history: PullHistory;
  /** Empty for the pages of one capture, and until a capture has seen the game log in. */
  gameBoards: GameBoard[];
  rules: PullRules;
}

export interface Diagnostics {
  supported: boolean;
  elevated: boolean;
  localIp: string | null;
  localIpError: string | null;
  processNames: string[];
  gamePids: number[];
  gameUdpPorts: number[];
  gameTcpPorts: number[];
}

/** Where "capture while the game runs" stands (crates/nte-engine/src/auto.rs). */
export type AutoState =
  "off" | "needsAdmin" | "waitingForGame" | "capturing" | "manualCapture" | "paused" | "starting";

export interface AutoCaptureStatus {
  enabled: boolean;
  state: AutoState;
  /** Why the last automatic start failed, while it is being retried. */
  error: string | null;
}

/** The Windows task that starts the app at sign-in (src-tauri/src/autostart.rs). */
export interface AutostartStatus {
  supported: boolean;
  /** The task exists. */
  enabled: boolean;
  /** The task starts this very copy of the app. */
  pointsHere: boolean;
  /** What the task starts, when that is another program. */
  command: string | null;
}

export interface AppInfo {
  version: string;
  dataDir: string;
  diagnostics: Diagnostics;
  autoCapture: AutoCaptureStatus;
  autostart: AutostartStatus;
  recorder: RecorderStatus;
  overlay: OverlaySettings;
}

/** The overlay: on until changed. */
export interface OverlaySettings {
  /** Show the overlay over the game's window while nothing covers it. */
  enabled: boolean;
}

// What the overlay draws about fights and keys: mirrors the views in
// crates/nte-engine/src/combat_log.rs.

export interface Dealt {
  name: string;
  damage: number;
  hits: number;
  /**
   * Of those hits, how many rolled for a critical one and how many were.
   * Break damage does not roll. Only the live meter's fights carry these.
   */
  rolled?: number;
  critical?: number;
}

/** The Break bar of the enemy the player's characters hit last. */
export interface BreakView {
  target: string;
  left: number;
  max: number | null;
  /** The bar was emptied and nothing has taken from it since. */
  broken: boolean;
}

/** What one hit did to its target's Break bar. */
export interface BreakTaken {
  /** What the bar lost; null when its value before was never seen. */
  taken: number | null;
  /** How many hits that loss is for: usually this one alone. */
  hits: number;
  left: number;
  max: number | null;
  /** The bar was emptied: the target is Broken from here on. */
  emptied: boolean;
}

/** What one target took from an action. */
export interface TargetDamage {
  name: string;
  damage: number;
}

/** Something a character did, with the damage it dealt. */
export interface ActionView {
  atUs: number;
  /** The character, once it is known whose it was. */
  character: string | null;
  /**
   * What the game calls the damage (`Flickering Shadow`, `UltraSkill`), or
   * the animation section the character started.
   */
  label: string;
  damage: number;
  hits: number;
  /** Each target it damaged with the total that target took, in order of first hit. */
  targets: TargetDamage[];
}

/** One fight, summed up. */
export interface FightView {
  /** Counts fights since the capture started, from 1. */
  index: number;
  startedAtUs: number;
  endedAtUs: number | null;
  /** Hits by the player's characters, and their damage. */
  hits: number;
  damage: number;
  dealt: Dealt[];
  /**
   * How long the game hid its own interface during the fight (an ultimate's
   * cinematic, mostly): hides that have ended.
   */
  pausedUs?: number;
  /** Since when it is hidden, while it is. */
  pausedSinceUs?: number | null;
  /**
   * The first hit one of the player's characters dealt, or null before it:
   * damage per second counts from here. Logs saved before this was kept lack
   * it.
   */
  firstHitUs?: number | null;
  /** The part of `pausedUs` from before that hit. */
  pausedBeforeHitUs?: number;
  /** See BreakView; absent until a hit takes from a Break bar. */
  breakBar?: BreakView | null;
  /** How many times an enemy's Break bar was emptied. */
  breaks?: number;
  /** Only the newest fight carries actions, and only its latest, oldest first. */
  actions: ActionView[];
}

/** A key the overlay shows, and whether it is down. */
export interface KeyView {
  name: string;
  down: boolean;
}

export interface CombatLogView {
  keys: KeyView[];
  /** The latest fights, oldest first. */
  fights: FightView[];
}

/** A widget being dragged: the app follows the mouse, the page only draws. */
export interface OverlayDrag {
  /** Index into the overlay's list of widgets. */
  widget: number;
  /** How far the cursor has moved since the grab, in physical pixels. */
  dx: number;
  dy: number;
}

/** Everything the overlay page draws. */
export interface OverlayState {
  status: Status;
  log: CombatLogView;
  /** The overlay is over the game right now. */
  shown: boolean;
  /** Alt is held over the game: widgets can be dragged. */
  movable: boolean;
  /** The widget being dragged, if any. */
  drag: OverlayDrag | null;
  /** Now, on the clock the log's times are on. */
  nowUs: number;
}

/** "Record fights": the setting and what it needs. */
export interface RecorderStatus {
  enabled: boolean;
  /** The ffmpeg that would be used, or null when there is none on PATH. */
  ffmpeg: string | null;
  /** Where videos and the fight log go. */
  directory: string;
  /** Days a fight's video is kept before the clean-up deletes it; null keeps all. */
  keepDays: number | null;
  /** How many fight videos are in that folder now, and their size. */
  videos: number;
  videoBytes: number;
}

// Stored fights: mirrors crates/nte-engine/src/fights.rs and the records
// (`FightLog`, `Entry`) in combat_log.rs.

/** One line of a fight's record. */
export type FightEntry = { atUs: number } & (
  | {
      /** A watched key went down. */
      kind: "input";
      key: string;
      action: string | null;
      /** How long it was held; null when its release was not seen. */
      heldUs: number | null;
    }
  | {
      /** The game client started an animation section for a character. */
      kind: "skill";
      character: string | null;
      section: string | null;
      ability: string | null;
    }
  | FightHit
  | {
      /** The game hid its own interface, or showed it again. */
      kind: "interface";
      shown: boolean;
    }
);

/** A hit the server confirmed. */
export interface FightHit {
  kind: "hit";
  /** Who the damage counts for. */
  attacker: string;
  /** The attacker the game reported, when the hit counts for another character. */
  reportedBy?: string;
  target: string;
  damage: number;
  /** The gameplay effect that dealt it, as the game's files name it. */
  effect: string | null;
  /** The ability that effect belongs to; absent when not known or not read yet. */
  ability?: string;
  /** The element of the damage, by the game's number; absent likewise. */
  element?: number;
  /** What the game calls that damage. */
  dealtBy: string | null;
  /** The section the attacker started last. */
  after: string | null;
  defeated: boolean;
  /** Dealt by one of the player's characters to something else. */
  byPlayer: boolean;
  /** Whether it was critical; absent when the hit did not roll or predates the reading. */
  critical?: boolean;
  /** What it took from the target's Break bar, if anything. */
  breakBar?: BreakTaken;
}

/** What one enemy took from the player's characters in a fight. */
export interface EnemyTaken {
  name: string;
  damage: number;
  hits: number;
  /** One of those hits defeated it. */
  defeated: boolean;
}

/** A fight's record without its timeline. */
export interface FightSummary extends Omit<FightView, "actions"> {
  /** Where it started, when the capture says. */
  place: Place | null;
  /** File name of the video it is on, when one was made. */
  video?: string;
  /** Lines lost from the front of a very long fight. */
  dropped: number;
  /** Most damage first. */
  enemies: EnemyTaken[];
}

export interface StoredFight {
  id: number;
  /** The capture it was seen in, when that is known. */
  sessionId: number | null;
  /** When it was last read again from that capture. */
  rereadAtUs: number | null;
  /** Its video is kept when old videos are cleaned up. */
  locked: boolean;
  fight: FightSummary;
}

export interface FightList {
  /** Changes whenever a stored fight does. */
  revision: string;
  /** How many are stored; the list may hold fewer. */
  total: number;
  /** Newest first. */
  fights: StoredFight[];
}

export interface FightDetail extends StoredFight {
  entries: FightEntry[];
  /** Its video is there to be opened. */
  videoExists: boolean;
  /** When the clean-up will delete that video; null when it will not. */
  videoKeptUntilUs: number | null;
  /** Path of the capture it was seen in, when the file is still there. */
  capture: string | null;
}

/** What "Show in Explorer" did with a fight's video. */
export interface ShownVideo {
  /** File name of the small copy to send, when there is one. */
  small: string | null;
  smallBytes: number;
  /** The small copy was made now, not found. */
  made: boolean;
  /** Why there is no small copy; the video itself is shown then. */
  problem: string | null;
}

/** What came of reading fights again from their captures. */
export interface RereadReport {
  read: {
    id: number;
    startedAtUs: number;
    hitsBefore: number;
    hitsAfter: number;
    damageBefore: number;
    damageAfter: number;
  }[];
  /** Fights left as they were, and why. */
  failed: { id: number; startedAtUs: number; reason: string }[];
}

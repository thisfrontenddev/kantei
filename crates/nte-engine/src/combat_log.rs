//! The live record of fights, for the overlay: what the player pressed,
//! which skills the game client announced and which hits the server
//! confirmed, fight by fight.
//!
//! Three sources feed a [`CombatLog`], each with its own clock reading:
//!
//! - **Keys.** The app reads which of [`WATCHED_KEYS`] are down while the
//!   game's window is in front and offers that here. A press is listed at
//!   the moment the key went down, with how long it was held once it is
//!   released. Only those keys are read, never text. The overlay shows which
//!   keys are down; presses and hold times go to the record only. The four
//!   movement keys are shown and not recorded.
//! - **Skill calls** of the game client ([`nte_protocol::skills`]), at the
//!   time the packet left.
//! - **Hits**, at the time the client reported them when that is known,
//!   else when the server's answer came.
//!
//! A fourth source says when the game hides its own interface during a
//! fight ([`CombatLog::interface`]): an ultimate's cinematic, mostly. That
//! time is kept apart, so damage per second can leave it out. The clock of
//! that rate starts at the first hit the player's characters deal
//! ([`FightLog::first_hit_us`]), which can be long after the game declares
//! the fight, and once the fight is over it ends at their last hit
//! ([`FightLog::last_hit_us`]), which the game's "leave" call follows some
//! time later.
//!
//! A fight is opened and closed by the fight tracker
//! ([`crate::combat::CombatTracker`]), so the sections here are exactly the
//! fights the rest of the app counts. A key press or skill call up to
//! [`LEAD_US`] before a fight belongs to it: the attack that starts a fight
//! is pressed before its first hit.
//!
//! A fight that is over is handed out once by [`CombatLog::take_finished`],
//! for the capture thread to store ([`crate::fights`]). The records are read
//! back from there, and from logs older builds wrote, so a field added to
//! them has to be an `Option` or have a `#[serde(default)]`, and one that is
//! renamed has to keep its old name as a `#[serde(alias)]`. The tests in
//! `tests/stored_fights.rs` hold a record of each older shape.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::break_bar::{stored_bar, BreakBar};
use crate::buffs::BuffEvent;
use crate::combat::Fight;
use crate::hits::{Hit, Owner, SkillRef, Unit};
use crate::location::Place;
use crate::monsters::EnemyLabels;
use crate::names::Names;

/// A key the app watches while the game is in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedKey {
    /// What the overlay calls it.
    pub name: &'static str,
    /// Windows virtual-key code.
    #[serde(skip)]
    pub vk: u16,
    /// What the key does with the game's default bindings, when known.
    pub action: Option<&'static str>,
    /// Its presses go to the record of a fight.
    #[serde(skip)]
    pub recorded: bool,
}

const fn key(name: &'static str, vk: u16, action: &'static str) -> WatchedKey {
    WatchedKey {
        name,
        vk,
        action: Some(action),
        recorded: true,
    }
}

const fn logged(name: &'static str, vk: u16) -> WatchedKey {
    WatchedKey {
        name,
        vk,
        action: None,
        recorded: true,
    }
}

const fn moves(name: &'static str, vk: u16) -> WatchedKey {
    WatchedKey {
        name,
        vk,
        action: Some("Move"),
        recorded: false,
    }
}

/// The keys read, in the order of the bits of a key mask. The two mouse
/// buttons come first.
///
/// The actions are the game's default bindings as its player described
/// them; the game's own interface shows the same letters on its buttons.
/// Space, T and G are on that interface too, without a known action here.
/// W, A, S and D move the character: the overlay can draw them, the record
/// of a fight leaves them out.
///
/// The overlay is given all of them, in this order, and picks by name.
pub const WATCHED_KEYS: &[WatchedKey] = &[
    key("LMB", 0x01, "Basic attack"),
    key("RMB", 0x02, "Dodge"),
    key("Shift", 0xA0, "Dodge"),
    key("E", 0x45, "Skill"),
    key("Q", 0x51, "Ultimate"),
    key("1", 0x31, "Switch"),
    key("2", 0x32, "Switch"),
    key("3", 0x33, "Switch"),
    key("4", 0x34, "Switch"),
    logged("Space", 0x20),
    logged("T", 0x54),
    logged("G", 0x47),
    moves("W", 0x57),
    moves("A", 0x41),
    moves("S", 0x53),
    moves("D", 0x44),
];

/// A basic attack held this long is the held ("branch") attack, not a tap.
pub const HOLD_US: i64 = 300_000;
/// Key presses and skill calls this long before a fight belong to it.
pub const LEAD_US: i64 = 2_000_000;
/// A hit answered this long after its fight ended still belongs to it.
pub(crate) const TAIL_US: i64 = 2_000_000;
/// Fights kept in memory.
const MAX_FIGHTS: usize = 12;
/// Entries kept per fight; a longer fight loses its oldest.
const MAX_ENTRIES: usize = 20_000;
/// Key presses and skill calls kept from outside fights.
const MAX_RECENT: usize = 64;
/// Actions of the newest fight the overlay is given.
pub const VIEW_ACTIONS: usize = 4;
/// Hits of one character under one name this close together are one action.
const ACTION_GAP_US: i64 = 3_000_000;
/// Fights the overlay is given.
pub const VIEW_FIGHTS: usize = 3;

/// One line of a fight's record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "FightEntry")]
pub struct Entry {
    pub at_us: i64,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum What {
    /// A watched key went down.
    #[serde(rename_all = "camelCase")]
    Input {
        key: Cow<'static, str>,
        action: Option<Cow<'static, str>>,
        /// How long it was held; `None` while it still is.
        held_us: Option<i64>,
    },
    /// The game client started an animation section for a character.
    #[serde(rename_all = "camelCase")]
    Skill {
        /// The part of a character the call was for.
        part: u32,
        /// The character's name, once it is known whose part that is.
        character: Option<String>,
        section: Option<String>,
        /// Logs written before the number was understood call it the
        /// animation.
        #[serde(alias = "animation", default)]
        ability_id: u32,
        /// The ability, as the game's files name it, when the capture says.
        ability: Option<String>,
    },
    /// The server confirmed a hit.
    #[serde(rename_all = "camelCase")]
    Hit {
        /// Who the damage counts for.
        attacker: String,
        /// The attacker the game reported, when the hit counts for another
        /// character: the one whose kit the effect belongs to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reported_by: Option<String>,
        target: String,
        damage: i64,
        /// The gameplay effect that dealt it, as the game's files name it,
        /// when the report says.
        effect: Option<String>,
        /// The ability that effect belongs to, as the game's files name it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        ability: Option<String>,
        /// The element of the damage, by the game's number, when the client's
        /// report says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        element: Option<u32>,
        /// What the game calls that damage, else the section in `after`.
        dealt_by: Option<String>,
        /// The section the attacker started last, when one is linked.
        after: Option<String>,
        defeated: bool,
        /// Dealt by one of the player's characters to something else.
        by_player: bool,
        /// Whether it was critical, when the client's report says. Absent
        /// when the hit did not roll, and in records from before this was
        /// read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        critical: Option<bool>,
        /// What it took from the target's Break bar, if anything.
        #[serde(
            default,
            deserialize_with = "stored_bar",
            skip_serializing_if = "Option::is_none"
        )]
        #[ts(optional)]
        break_bar: Option<BreakBar>,
    },
    /// The server put a gameplay effect (a buff) on a character's part.
    #[serde(rename_all = "camelCase")]
    Buff {
        /// The part of a character it is on.
        part: u32,
        /// The character's name, once it is known whose part that is.
        character: Option<String>,
        /// The item's number on the part's list: the same effect put on
        /// again gets a new one.
        id: i32,
        /// The effect's class, as the game's files name it, when the
        /// capture says.
        class: Option<String>,
        /// What the game calls it, when it shows it to the player.
        name: Option<String>,
        /// The game's description of it, when it shows it to the player.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        desc: Option<String>,
        /// How long it lasts by itself; `None` when it lasts until removed.
        duration_us: Option<i64>,
        stacks: Option<i32>,
        /// When the server put it on again, the last time: its duration
        /// counts from then.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        refreshed_us: Option<i64>,
        /// When the server removed it; `None` while that was not seen.
        ended_us: Option<i64>,
        /// When the character left the player's view with the buff still
        /// on: what came of it after was not seen.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        gone_us: Option<i64>,
    },
    /// The game hid its own interface, or showed it again.
    Interface { shown: bool },
}

/// Damage one character dealt in a fight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Dealt {
    pub name: String,
    pub damage: i64,
    pub hits: u32,
}

/// One fight's record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FightLog {
    /// Counts fights since the capture started, from 1.
    pub index: u32,
    pub started_at_us: i64,
    pub ended_at_us: Option<i64>,
    /// Where the fight started, when the capture says.
    pub place: Option<Place>,
    /// Hits by the player's characters, and their damage.
    pub hits: u32,
    pub damage: i64,
    pub dealt: Vec<Dealt>,
    /// How long the game hid its interface during the fight, hides that
    /// have ended only.
    #[serde(default)]
    pub paused_us: i64,
    /// Since when it is hidden, while it is.
    pub paused_since_us: Option<i64>,
    /// File name of the video the fight is on, when one was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    /// The first hit one of the player's characters dealt to something else:
    /// damage per second counts from here. `None` before it.
    pub first_hit_us: Option<i64>,
    /// The part of `paused_us` from before `first_hit_us`, which the rate
    /// must not leave out a second time; all of it while there is no hit.
    #[serde(default)]
    pub paused_before_hit_us: i64,
    /// The last hit one of the player's characters dealt: once the fight is
    /// over, the rate counts up to here and not to the game's "leave" call,
    /// which comes some time later. `None` before any hit, and in a record
    /// from before this was kept.
    #[serde(default)]
    pub last_hit_us: Option<i64>,
    /// The part of `paused_us` from after `last_hit_us`, which the rate must
    /// not leave out a second time either.
    #[serde(default)]
    pub paused_after_hit_us: i64,
    pub entries: Vec<Entry>,
    /// Entries dropped from the front of a very long fight.
    #[serde(default)]
    pub dropped: u32,
    /// The hides behind `paused_us`, from and to: a hit is told after hides
    /// that came later than it, so they are counted again when it is.
    #[serde(skip)]
    pub(crate) hides: Vec<(i64, i64)>,
}

impl FightLog {
    fn new(index: u32, fight: &Fight, place: Option<Place>) -> Self {
        Self {
            index,
            started_at_us: fight.started_at_us,
            ended_at_us: None,
            place,
            hits: 0,
            damage: 0,
            dealt: Vec::new(),
            paused_us: 0,
            paused_since_us: None,
            video: None,
            first_hit_us: None,
            paused_before_hit_us: 0,
            last_hit_us: None,
            paused_after_hit_us: 0,
            entries: Vec::new(),
            dropped: 0,
            hides: Vec::new(),
        }
    }

    /// The game's interface went away.
    fn pause(&mut self, at_us: i64) {
        self.paused_since_us
            .get_or_insert(at_us.max(self.started_at_us));
    }

    /// It is back, or the fight is over.
    fn resume(&mut self, at_us: i64) {
        if let Some(since) = self.paused_since_us.take() {
            self.paused_us += (at_us - since).max(0);
            self.hides.push((since, at_us));
            self.count_hidden_around_hits();
        }
    }

    /// One of the player's characters dealt a hit. Hits can be told out of
    /// order, and one from just before the fight counts from its start.
    fn player_hit(&mut self, at_us: i64) {
        let at_us = at_us.max(self.started_at_us);
        let mut moved = false;
        if self.first_hit_us.is_none_or(|first| at_us < first) {
            self.first_hit_us = Some(at_us);
            moved = true;
        }
        if self.last_hit_us.is_none_or(|last| at_us > last) {
            self.last_hit_us = Some(at_us);
            moved = true;
        }
        if moved {
            self.count_hidden_around_hits();
        }
    }

    /// Work `first_hit_us`, `last_hit_us` and the hidden time around them
    /// out from the entries: for a record saved before they were kept, or
    /// one whose entries were put back together. Does nothing when the first
    /// entries were dropped, since the first hit may be among them.
    pub fn count_rate_from_entries(&mut self) {
        if self.dropped > 0 {
            return;
        }
        let mut first_hit = None;
        let mut last_hit = None;
        let mut changes = Vec::new();
        for entry in &self.entries {
            match entry.what {
                What::Hit {
                    by_player: true, ..
                } => {
                    let at_us = entry.at_us.max(self.started_at_us);
                    first_hit.get_or_insert(at_us);
                    last_hit = Some(last_hit.map_or(at_us, |last: i64| last.max(at_us)));
                }
                What::Interface { shown } => changes.push((entry.at_us, shown)),
                _ => {}
            }
        }
        // A fight that began with the interface hidden has no entry for that
        // hide: its first change is the return, or there is none at all.
        let hidden_at_start = changes
            .first()
            .map_or(self.paused_us > 0, |&(_, shown)| shown);
        let mut since = hidden_at_start.then_some(self.started_at_us);
        self.hides.clear();
        for (at_us, shown) in changes {
            if !shown {
                since.get_or_insert(at_us);
            } else if let Some(from) = since.take() {
                self.hides.push((from, at_us));
            }
        }
        if let (Some(from), Some(ended)) = (since, self.ended_at_us) {
            self.hides.push((from, ended));
        }
        self.first_hit_us = first_hit;
        self.last_hit_us = last_hit;
        self.count_hidden_around_hits();
    }

    /// The hidden time before the first hit and after the last, from the
    /// hides. All of it is "before" while there is no hit.
    fn count_hidden_around_hits(&mut self) {
        let first = self.first_hit_us.unwrap_or(i64::MAX);
        let last = self.last_hit_us.unwrap_or(i64::MAX);
        self.paused_before_hit_us = self
            .hides
            .iter()
            .map(|&(from, to)| (to.min(first) - from).max(0))
            .sum();
        self.paused_after_hit_us = self
            .hides
            .iter()
            .map(|&(from, to)| (to - from.max(last)).max(0))
            .sum();
    }

    /// Put an entry at its place in time.
    pub(crate) fn insert(&mut self, entry: Entry) {
        let after = self
            .entries
            .iter()
            .rposition(|known| known.at_us <= entry.at_us)
            .map_or(0, |index| index + 1);
        self.entries.insert(after, entry);
        if self.entries.len() > MAX_ENTRIES {
            let extra = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..extra);
            self.dropped += extra as u32;
        }
    }
}

/// A watched key and whether it is down, for the overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyView {
    pub name: &'static str,
    pub down: bool,
}

/// What one target took from an action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "TargetDamage")]
pub struct TargetView {
    pub name: String,
    pub damage: i64,
}

/// One thing a character did in a fight and what it dealt: the hits of one
/// kind of damage that landed close together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ActionView {
    pub at_us: i64,
    pub character: Option<String>,
    /// What dealt the damage: see [`Hit::dealt_by`].
    pub label: String,
    pub hits: u32,
    pub damage: i64,
    /// Each target it damaged with what that one took, in the order they
    /// were first hit.
    pub targets: Vec<TargetView>,
}

/// Damage one character dealt in a fight, with how often it was critical.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DealtView {
    pub name: String,
    pub damage: i64,
    pub hits: u32,
    /// Hits that rolled for a critical one, and how many were: Break
    /// damage and the few hits without a calculation do not roll.
    pub rolled: u32,
    pub critical: u32,
}

/// The Break bar of the enemy the player's characters hit last.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BreakView {
    pub target: String,
    pub left: f32,
    pub max: Option<f32>,
    /// The bar was emptied and no hit has taken from it since: the enemy is
    /// Broken, or its bar has filled up again unseen.
    pub broken: bool,
}

/// What the overlay shows of one fight.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FightView {
    pub index: u32,
    pub started_at_us: i64,
    pub ended_at_us: Option<i64>,
    pub hits: u32,
    pub damage: i64,
    pub dealt: Vec<DealtView>,
    /// See [`BreakView`]; `None` until a hit takes from a Break bar.
    pub break_bar: Option<BreakView>,
    /// How many times an enemy's Break bar was emptied.
    pub breaks: u32,
    /// How long the game hid its interface during the fight, hides that
    /// have ended only; and since when it is hidden, while it is.
    pub paused_us: i64,
    pub paused_since_us: Option<i64>,
    /// The first hit by one of the player's characters, where damage per
    /// second counts from; and the part of `paused_us` before it.
    pub first_hit_us: Option<i64>,
    pub paused_before_hit_us: i64,
    /// Their last hit, where the rate of a fight that is over counts to;
    /// and the part of `paused_us` after it.
    pub last_hit_us: Option<i64>,
    pub paused_after_hit_us: i64,
    /// The latest actions, oldest first; only for the newest fight.
    pub actions: Vec<ActionView>,
}

/// A fight's damage per character with the critical hits counted, the Break
/// bar hit last and how often a bar was emptied, from the fight's entries.
/// In a fight so long that its first entries were dropped, the critical
/// counts are of the entries kept.
fn rolls_and_breaks(fight: &FightLog) -> (Vec<DealtView>, Option<BreakView>, u32) {
    let mut dealt: Vec<DealtView> = fight
        .dealt
        .iter()
        .map(|dealt| DealtView {
            name: dealt.name.clone(),
            damage: dealt.damage,
            hits: dealt.hits,
            rolled: 0,
            critical: 0,
        })
        .collect();
    let mut bar = None;
    let mut breaks = 0;
    for entry in &fight.entries {
        let What::Hit {
            attacker,
            target,
            by_player: true,
            critical,
            break_bar,
            ..
        } = &entry.what
        else {
            continue;
        };
        if let (Some(critical), Some(dealt)) = (
            critical,
            dealt.iter_mut().find(|dealt| dealt.name == *attacker),
        ) {
            dealt.rolled += 1;
            dealt.critical += u32::from(*critical);
        }
        if let Some(taken) = break_bar {
            breaks += u32::from(taken.emptied);
            bar = Some(BreakView {
                target: target.clone(),
                left: taken.left,
                max: taken.max,
                broken: taken.emptied,
            });
        }
    }
    (dealt, bar, breaks)
}

/// What the overlay shows of the record.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CombatLogView {
    /// Every watched key, in the order of [`WATCHED_KEYS`], and whether
    /// each is down.
    pub keys: Vec<KeyView>,
    /// The latest fights, oldest first.
    pub fights: Vec<FightView>,
}

/// See the module documentation.
pub struct CombatLog {
    names: Names,
    /// When each watched key went down, while it is down.
    down: Vec<Option<i64>>,
    /// Key presses and skill calls outside fights, oldest first.
    recent: VecDeque<Entry>,
    fights: VecDeque<FightLog>,
    /// A fight is on: the last of `fights`.
    fighting: bool,
    fights_seen: u32,
    /// The last fight handed out by [`CombatLog::take_finished`].
    fights_taken: u32,
    /// The game draws its own interface, as far as the app has seen.
    interface_shown: bool,
    /// Whose part of a character is whose, as last told.
    owners: HashMap<u32, String>,
    /// Everything that is not a character, in the order it first showed.
    others: EnemyLabels,
    /// Labels of monsters that were named after entries were written
    /// under their id, not yet rewritten: the old label and the new.
    renamed: Vec<(String, String)>,
    /// The buffs on now, by part and item, as they were recorded: the ones
    /// still on when a fight starts go into its record.
    active: HashMap<(u32, i32), Entry>,
    /// When each part last sent a change of its buffs: a part can stop
    /// without a word when its character leaves the player's view.
    part_seen: HashMap<u32, i64>,
}

/// Buffs followed at once, over all parts.
const MAX_ACTIVE: usize = 1024;
/// A buff with no duration on a part that sent nothing for this long is
/// taken as gone: a part can stop without a word when its character
/// leaves the player's view.
const MAX_CARRY_US: i64 = 10 * 60 * 1_000_000;

impl CombatLog {
    pub fn new(names: Names) -> Self {
        Self {
            names,
            down: vec![None; WATCHED_KEYS.len()],
            recent: VecDeque::new(),
            fights: VecDeque::new(),
            fighting: false,
            fights_seen: 0,
            fights_taken: 0,
            interface_shown: true,
            owners: HashMap::new(),
            others: EnemyLabels::default(),
            renamed: Vec::new(),
            active: HashMap::new(),
            part_seen: HashMap::new(),
        }
    }

    /// A new capture starts: forget the fights of the last one.
    pub fn reset(&mut self) {
        self.recent.clear();
        self.fights.clear();
        self.fighting = false;
        self.fights_seen = 0;
        self.fights_taken = 0;
        self.owners.clear();
        self.others.clear();
        self.renamed.clear();
        self.active.clear();
        self.part_seen.clear();
    }

    fn character_name(&self, id: &str) -> String {
        self.names
            .get(id)
            .map_or_else(|| id.to_owned(), |info| info.name.clone())
    }

    fn label(&mut self, unit: &Unit, name: Option<&str>) -> String {
        match unit {
            Unit::Character { id } => self.character_name(id),
            other => {
                let earlier = self.others.earlier_id(other, name);
                let label = self.others.label(other, name);
                if let Some(earlier) = earlier {
                    self.renamed.push((earlier, label.clone()));
                }
                label
            }
        }
    }

    /// A monster was named after the current fight wrote entries under
    /// its id: write the name in them, so that it stays one enemy.
    fn rename_in_fight(&mut self) {
        if self.renamed.is_empty() {
            return;
        }
        let renamed = std::mem::take(&mut self.renamed);
        if let Some(fight) = self.fights.back_mut() {
            for entry in &mut fight.entries {
                let What::Hit {
                    attacker,
                    reported_by,
                    target,
                    ..
                } = &mut entry.what
                else {
                    continue;
                };
                for label in [attacker, target].into_iter().chain(reported_by.as_mut()) {
                    if let Some((_, new)) = renamed.iter().find(|(old, _)| old == label) {
                        label.clone_from(new);
                    }
                }
            }
        }
    }

    fn current(&mut self) -> Option<&mut FightLog> {
        if self.fighting {
            self.fights.back_mut()
        } else {
            None
        }
    }

    /// An entry that is not a hit: into the fight that is on, else kept for
    /// the next one.
    fn note(&mut self, entry: Entry) {
        match self.current() {
            Some(fight) => fight.insert(entry),
            None => {
                self.recent.push_back(entry);
                while self.recent.len() > MAX_RECENT {
                    self.recent.pop_front();
                }
            }
        }
    }

    /// Which watched keys are down now: bit `n` of `mask` is
    /// `WATCHED_KEYS[n]`. Offer an empty mask when the game is not in
    /// front, so no key stays down.
    pub fn keys(&mut self, now_us: i64, mask: u32) {
        for (index, key) in WATCHED_KEYS.iter().enumerate() {
            let is_down = mask & (1 << index) != 0;
            match (self.down[index], is_down) {
                (None, true) => {
                    self.down[index] = Some(now_us);
                    if !key.recorded {
                        continue;
                    }
                    let entry = Entry {
                        at_us: now_us,
                        what: What::Input {
                            key: key.name.into(),
                            action: key.action.map(Cow::Borrowed),
                            held_us: None,
                        },
                    };
                    self.note(entry);
                }
                (Some(since), false) => {
                    self.down[index] = None;
                    let held = now_us - since;
                    let release = |entry: &mut Entry| match &mut entry.what {
                        What::Input {
                            key: name, held_us, ..
                        } if *name == key.name && entry.at_us == since && held_us.is_none() => {
                            *held_us = Some(held);
                            true
                        }
                        _ => false,
                    };
                    let _ = self.recent.iter_mut().rev().any(release);
                    if let Some(fight) = self.fights.back_mut() {
                        let _ = fight.entries.iter_mut().rev().any(release);
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether the game draws its own interface, as the app sees it on
    /// screen. During a fight it goes away for an ultimate's cinematic (and
    /// behind a full-screen menu); the fight's record keeps that time apart.
    pub fn interface(&mut self, at_us: i64, shown: bool) {
        if shown == self.interface_shown {
            return;
        }
        self.interface_shown = shown;
        let Some(fight) = self.current() else {
            return;
        };
        if shown {
            fight.resume(at_us);
        } else {
            fight.pause(at_us);
        }
        fight.insert(Entry {
            at_us: at_us.max(fight.started_at_us),
            what: What::Interface { shown },
        });
    }

    /// Whose each part of a character is, as far as the hit tracker knows.
    pub fn set_owners(&mut self, owners: &HashMap<u32, Owner>) {
        self.owners = owners
            .iter()
            .map(|(&part, owner)| (part, self.character_name(&owner.character)))
            .collect();
    }

    /// The game client started an animation section for the character that
    /// owns `part`.
    pub fn skill(&mut self, part: u32, skill: &SkillRef) {
        self.note(Entry {
            at_us: skill.at_us,
            what: What::Skill {
                part,
                character: None,
                section: skill.section.clone(),
                ability_id: skill.ability_id,
                ability: skill.ability.clone(),
            },
        });
    }

    /// The server confirmed a hit.
    pub fn hit(&mut self, hit: &Hit) {
        let at_us = hit.reported_at_us.unwrap_or(hit.at_us);
        let by_player = matches!(hit.attacker, Unit::Character { .. }) && !hit.by_itself();
        let attacker = self.label(&hit.attacker, hit.attacker_name.as_deref());
        let target = self.label(&hit.target, hit.target_name.as_deref());
        let reported_by = hit.reported_by.as_ref().map(|unit| self.label(unit, None));
        self.rename_in_fight();
        let entry = Entry {
            at_us,
            what: What::Hit {
                attacker: attacker.clone(),
                reported_by,
                target,
                damage: hit.damage,
                effect: hit.effect.map(|number| {
                    crate::effects::effect(number)
                        .map_or_else(|| format!("effect {number}"), |effect| effect.name.clone())
                }),
                ability: hit
                    .effect
                    .and_then(crate::effects::effect)
                    .and_then(|effect| effect.ability.clone()),
                element: hit.element,
                dealt_by: hit.dealt_by(),
                after: hit.skill.as_ref().map(SkillRef::label),
                defeated: hit.defeated,
                by_player,
                critical: hit.critical,
                break_bar: hit.break_bar,
            },
        };
        // The answer to a hit can come after the fight was declared over.
        let fighting = self.fighting;
        let Some(fight) = self.fights.back_mut().filter(|fight| {
            fighting
                || fight
                    .ended_at_us
                    .is_some_and(|ended| hit.at_us <= ended + TAIL_US)
        }) else {
            return;
        };
        if by_player {
            fight.player_hit(at_us);
            fight.hits += 1;
            fight.damage += hit.damage;
            match fight.dealt.iter_mut().find(|dealt| dealt.name == attacker) {
                Some(dealt) => {
                    dealt.damage += hit.damage;
                    dealt.hits += 1;
                }
                None => fight.dealt.push(Dealt {
                    name: attacker,
                    damage: hit.damage,
                    hits: 1,
                }),
            }
        }
        fight.insert(entry);
    }

    /// Something happened to a buff on a character's part. A buff that
    /// starts is recorded when the part is a character's, or when the game
    /// names the effect to the player: the rest are the cooldowns and
    /// counters of the enemies, which nothing shows. Between fights the
    /// buffs on are kept apart from the key presses and skill calls, so
    /// that they do not push those out.
    pub fn buff(&mut self, event: &BuffEvent) {
        match event {
            BuffEvent::Started {
                part,
                id,
                class,
                at_us,
                duration_us,
                stacks,
            } => {
                self.part_seen.insert(*part, *at_us);
                let info = class.as_deref().and_then(crate::buffs::info);
                if !self.owners.contains_key(part) && info.is_none() {
                    return;
                }
                let entry = Entry {
                    at_us: *at_us,
                    what: What::Buff {
                        part: *part,
                        character: None,
                        id: *id,
                        class: class.clone(),
                        name: info.map(|info| info.name.clone()),
                        desc: info.and_then(|info| info.desc.clone()),
                        duration_us: *duration_us,
                        stacks: *stacks,
                        refreshed_us: None,
                        ended_us: None,
                        gone_us: None,
                    },
                };
                if self.active.len() >= MAX_ACTIVE {
                    self.active.clear();
                }
                self.active.insert((*part, *id), entry.clone());
                if let Some(fight) = self.current() {
                    fight.insert(entry);
                }
            }
            BuffEvent::Changed {
                part,
                id,
                at_us,
                duration_us,
                stacks,
                refreshed,
            } => {
                self.part_seen.insert(*part, *at_us);
                self.update_buff(*part, *id, |what| {
                    if let What::Buff {
                        duration_us: duration,
                        stacks: count,
                        refreshed_us,
                        ..
                    } = what
                    {
                        if duration_us.is_some() {
                            *duration = *duration_us;
                        }
                        if stacks.is_some() {
                            *count = *stacks;
                        }
                        if *refreshed {
                            *refreshed_us = Some(*at_us);
                        }
                    }
                });
            }
            BuffEvent::Ended { part, id, at_us } => {
                self.part_seen.insert(*part, *at_us);
                self.update_buff(*part, *id, |what| {
                    if let What::Buff { ended_us, .. } = what {
                        *ended_us = Some(*at_us);
                    }
                });
                self.active.remove(&(*part, *id));
            }
            // The record keeps the buffs with the time the character left
            // the view: their end was not seen. They are not on when the
            // next fight starts.
            BuffEvent::Gone { part, at_us } => {
                let ids: Vec<i32> = self
                    .active
                    .keys()
                    .filter(|(on, _)| on == part)
                    .map(|(_, id)| *id)
                    .collect();
                for id in ids {
                    self.update_buff(*part, id, |what| {
                        if let What::Buff { gone_us, .. } = what {
                            *gone_us = Some(*at_us);
                        }
                    });
                }
                self.active.retain(|(on, _), _| on != part);
                self.part_seen.remove(part);
            }
        }
    }

    /// Change the record of a buff wherever it is kept: among the buffs on
    /// now, and in the last fight's record.
    fn update_buff(&mut self, part: u32, id: i32, change: impl Fn(&mut What)) {
        let is_it = |entry: &Entry| {
            matches!(
                &entry.what,
                What::Buff { part: p, id: i, ended_us: None, .. } if *p == part && *i == id
            )
        };
        if let Some(entry) = self.active.get_mut(&(part, id)) {
            change(&mut entry.what);
        }
        if let Some(entry) = self
            .fights
            .back_mut()
            .and_then(|fight| fight.entries.iter_mut().rev().find(|entry| is_it(entry)))
        {
            change(&mut entry.what);
        }
    }

    /// What an earlier hit took from its target's Break bar became known
    /// (see [`crate::HitTracker::take_break_hits`]): add it to the hit.
    pub fn hit_broke(&mut self, hit: &Hit) {
        let at_us = hit.reported_at_us.unwrap_or(hit.at_us);
        let hurt = self.label(&hit.target, hit.target_name.as_deref());
        self.rename_in_fight();
        let Some(fight) = self.fights.back_mut() else {
            return;
        };
        let bar = fight
            .entries
            .iter_mut()
            .rev()
            .find_map(|entry| match &mut entry.what {
                What::Hit {
                    target,
                    damage,
                    break_bar,
                    ..
                } if entry.at_us == at_us && *target == hurt && *damage == hit.damage => {
                    Some(break_bar)
                }
                _ => None,
            });
        if let Some(bar) = bar {
            *bar = hit.break_bar;
        }
    }

    /// A fight started, at `place`.
    pub fn fight_started(&mut self, fight: &Fight, place: Option<Place>) {
        self.fights_seen += 1;
        let mut log = FightLog::new(self.fights_seen, fight, place);
        if !self.interface_shown {
            log.pause(fight.started_at_us);
        }
        let from = fight.started_at_us - LEAD_US;
        for entry in self.recent.drain(..) {
            if entry.at_us >= from {
                log.insert(entry);
            }
        }
        // The buffs on: the record says since when. One whose duration ran
        // out before the fight, or whose part sent nothing for long, is
        // gone: its removal was missed.
        let silent_since = fight.started_at_us - MAX_CARRY_US;
        self.part_seen.retain(|_, at_us| *at_us >= silent_since);
        let part_seen = &self.part_seen;
        self.active.retain(|_, entry| match &entry.what {
            What::Buff {
                part,
                duration_us,
                refreshed_us,
                ..
            } => match duration_us {
                Some(duration) => {
                    refreshed_us
                        .unwrap_or(entry.at_us)
                        .saturating_add(*duration)
                        >= from
                }
                None => part_seen.contains_key(part),
            },
            _ => false,
        });
        let mut on: Vec<&Entry> = self.active.values().collect();
        on.sort_by_key(|entry| entry.at_us);
        for entry in on {
            log.insert(entry.clone());
        }
        self.fights.push_back(log);
        while self.fights.len() > MAX_FIGHTS {
            self.fights.pop_front();
        }
        self.fighting = true;
    }

    /// The fight that was on ended.
    pub fn fight_ended(&mut self, fight: &Fight) {
        if !self.fighting {
            return;
        }
        self.fighting = false;
        if let Some(log) = self.fights.back_mut() {
            log.ended_at_us = fight.ended_at_us;
            if let Some(ended) = fight.ended_at_us {
                log.resume(ended);
            }
        }
    }

    /// The fight that is on, or was last, is on this video.
    pub fn set_video(&mut self, file: String) {
        if let Some(log) = self.fights.back_mut() {
            log.video = Some(file);
        }
    }

    /// The whole records of the fights that are over, each handed out once,
    /// oldest first. A fight is over [`TAIL_US`] after its end, when no more
    /// answers to its hits are counted.
    pub fn take_finished(&mut self, now_us: i64) -> Vec<FightLog> {
        let finished: Vec<FightLog> = self
            .fights
            .iter()
            .filter(|fight| {
                let last = fight.index == self.fights_seen;
                fight.index > self.fights_taken
                    && fight
                        .ended_at_us
                        .is_some_and(|ended| !last || now_us.saturating_sub(ended) >= TAIL_US)
            })
            .map(|fight| self.resolved(fight))
            .collect();
        if let Some(fight) = finished.last() {
            self.fights_taken = fight.index;
        }
        finished
    }

    /// A copy of a fight with each skill call's character filled in.
    fn resolved(&self, fight: &FightLog) -> FightLog {
        FightLog {
            entries: fight
                .entries
                .iter()
                .map(|entry| self.with_owner(entry))
                .collect(),
            place: fight.place.clone(),
            dealt: fight.dealt.clone(),
            index: fight.index,
            started_at_us: fight.started_at_us,
            ended_at_us: fight.ended_at_us,
            hits: fight.hits,
            damage: fight.damage,
            paused_us: fight.paused_us,
            paused_since_us: fight.paused_since_us,
            video: fight.video.clone(),
            first_hit_us: fight.first_hit_us,
            paused_before_hit_us: fight.paused_before_hit_us,
            last_hit_us: fight.last_hit_us,
            paused_after_hit_us: fight.paused_after_hit_us,
            dropped: fight.dropped,
            hides: fight.hides.clone(),
        }
    }

    /// The newest fight's whole record.
    pub fn newest(&self) -> Option<FightLog> {
        self.fights.back().map(|fight| self.resolved(fight))
    }

    /// What the characters dealt in a fight, action by action: the hits of
    /// one character that the game files under one name and that landed
    /// within [`ACTION_GAP_US`] of each other, with what each target took.
    fn actions(&self, fight: &FightLog) -> Vec<ActionView> {
        let mut actions: Vec<ActionView> = Vec::new();
        // When each action last hit.
        let mut latest: Vec<i64> = Vec::new();
        for entry in &fight.entries {
            let What::Hit {
                attacker,
                target,
                damage,
                dealt_by,
                by_player: true,
                ..
            } = &entry.what
            else {
                continue;
            };
            let label = dealt_by.as_deref().unwrap_or("other");
            let known = (0..actions.len()).rev().find(|&index| {
                actions[index].label == label
                    && actions[index].character.as_deref() == Some(attacker.as_str())
                    && entry.at_us - latest[index] <= ACTION_GAP_US
            });
            let index = known.unwrap_or_else(|| {
                actions.push(ActionView {
                    at_us: entry.at_us,
                    character: Some(attacker.clone()),
                    label: label.to_owned(),
                    hits: 0,
                    damage: 0,
                    targets: Vec::new(),
                });
                latest.push(entry.at_us);
                actions.len() - 1
            });
            let action = &mut actions[index];
            latest[index] = latest[index].max(entry.at_us);
            action.hits += 1;
            action.damage += damage;
            match action
                .targets
                .iter_mut()
                .find(|known| known.name == *target)
            {
                Some(known) => known.damage += damage,
                None => action.targets.push(TargetView {
                    name: target.clone(),
                    damage: *damage,
                }),
            }
        }
        actions
    }

    fn with_owner(&self, entry: &Entry) -> Entry {
        let mut entry = entry.clone();
        if let What::Skill {
            part, character, ..
        }
        | What::Buff {
            part, character, ..
        } = &mut entry.what
        {
            *character = self.owners.get(part).cloned();
        }
        entry
    }

    /// What the overlay shows.
    pub fn view(&self) -> CombatLogView {
        let keys = WATCHED_KEYS
            .iter()
            .zip(&self.down)
            .map(|(key, down)| KeyView {
                name: key.name,
                down: down.is_some(),
            })
            .collect();
        let newest = self.fights.len().saturating_sub(1);
        let fights = self
            .fights
            .iter()
            .enumerate()
            .skip(self.fights.len().saturating_sub(VIEW_FIGHTS))
            .map(|(index, fight)| {
                let mut actions = if index == newest {
                    self.actions(fight)
                } else {
                    Vec::new()
                };
                let skip = actions.len().saturating_sub(VIEW_ACTIONS);
                actions.drain(..skip);
                let (dealt, break_bar, breaks) = rolls_and_breaks(fight);
                FightView {
                    index: fight.index,
                    started_at_us: fight.started_at_us,
                    ended_at_us: fight.ended_at_us,
                    hits: fight.hits,
                    damage: fight.damage,
                    dealt,
                    break_bar,
                    breaks,
                    paused_us: fight.paused_us,
                    paused_since_us: fight.paused_since_us,
                    first_hit_us: fight.first_hit_us,
                    paused_before_hit_us: fight.paused_before_hit_us,
                    last_hit_us: fight.last_hit_us,
                    paused_after_hit_us: fight.paused_after_hit_us,
                    actions,
                }
            })
            .collect();
        CombatLogView { keys, fights }
    }

    /// Damage per character of the newest fight, by name. For tests and logs.
    pub fn dealt(&self) -> BTreeMap<String, i64> {
        self.fights
            .back()
            .map(|fight| {
                fight
                    .dealt
                    .iter()
                    .map(|dealt| (dealt.name.clone(), dealt.damage))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::FightStart;

    const SECOND: i64 = 1_000_000;
    const LMB: u32 = 1 << 0;
    const E: u32 = 1 << 3;

    fn fight(start: i64, end: Option<i64>) -> Fight {
        Fight {
            started_at_us: start,
            started_by: FightStart::StateCall,
            ended_at_us: end,
            ended_by: None,
            hit_reports: 0,
            first_hit_us: None,
            last_hit_us: None,
        }
    }

    fn monster(member: i32) -> Unit {
        Unit::Entity {
            id: [1, 2, 3, 4],
            group: 0,
            member,
            extra: 0,
        }
    }

    fn hit(at: i64, attacker: Unit, target: Unit, damage: i64, after: Option<&str>) -> Hit {
        Hit {
            at_us: at + 50_000,
            request: 1,
            attacker,
            reported_by: None,
            target,
            damage,
            health_left: 100.0,
            defeated: false,
            critical: None,
            element: None,
            break_bar: None,
            claimed: None,
            max_health: None,
            other_changes: Vec::new(),
            server_seconds: 0.0,
            reported_at_us: Some(at),
            attacker_name: None,
            target_name: None,
            effect: None,
            skill: after.map(|section| SkillRef {
                section: Some(section.to_owned()),
                ability_id: 7,
                ability: None,
                at_us: at - 100_000,
            }),
        }
    }

    fn zankou() -> Unit {
        Unit::Character {
            id: "1036".to_owned(),
        }
    }

    fn skill(at: i64, section: &str) -> SkillRef {
        SkillRef {
            section: Some(section.to_owned()),
            ability_id: 7,
            ability: None,
            at_us: at,
        }
    }

    fn kinds(fight: &FightLog) -> Vec<String> {
        fight
            .entries
            .iter()
            .map(|entry| match &entry.what {
                What::Input { key, held_us, .. } => format!("{key} {held_us:?}"),
                What::Skill {
                    character, section, ..
                } => format!("{character:?} {section:?}"),
                What::Hit {
                    attacker,
                    target,
                    damage,
                    ..
                } => format!("{attacker} -> {target} {damage}"),
                What::Buff {
                    character,
                    class,
                    stacks,
                    ended_us,
                    gone_us,
                    ..
                } => format!("buff {character:?} {class:?} {stacks:?} {ended_us:?} {gone_us:?}"),
                What::Interface { shown } => format!("interface {shown}"),
            })
            .collect()
    }

    #[test]
    fn a_hit_is_listed_with_its_ability_and_element() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        let mut known = hit(11 * SECOND, zankou(), zankou(), 500, None);
        // GE_Player_Zankou_Branch1_Damage
        known.effect = Some(5253);
        known.element = Some(3);
        log.hit(&known);
        log.hit(&hit(12 * SECOND, zankou(), zankou(), 500, None));
        let fight = serde_json::to_value(log.newest().unwrap()).unwrap();
        assert_eq!(fight["entries"][0]["ability"], "GA_Zankou_Melee");
        assert_eq!(fight["entries"][0]["element"], 3);
        // What is not known is left out.
        assert!(fight["entries"][1].get("ability").is_none());
        assert!(fight["entries"][1].get("element").is_none());
    }

    #[test]
    fn what_a_hit_took_from_the_break_bar_can_follow_it() {
        let boss = Unit::Entity {
            id: [1, 2, 3, 4],
            group: 0,
            member: 0,
            extra: 0,
        };
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        let mut first = hit(11 * SECOND, zankou(), boss.clone(), 500, None);
        first.critical = Some(true);
        let second = hit(12 * SECOND, zankou(), boss, 500, None);
        log.hit(&first);
        log.hit(&second);
        first.break_bar = Some(BreakBar {
            taken: Some(0.9),
            hits: 1,
            left: 0.0,
            max: Some(70.0),
            emptied: true,
        });
        log.hit_broke(&first);
        let fight = serde_json::to_value(log.newest().unwrap()).unwrap();
        let entries = fight["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["critical"], true);
        assert_eq!(entries[0]["breakBar"]["emptied"], true);
        assert_eq!(entries[0]["breakBar"]["max"], 70.0);
        // What is not known is left out.
        assert!(entries[1].get("critical").is_none());
        assert!(entries[1].get("breakBar").is_none());
    }

    #[test]
    fn a_key_is_listed_when_it_goes_down_with_how_long_it_was_held() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        log.keys(10 * SECOND + 100_000, LMB);
        // Still down: listed, with no hold time yet.
        assert!(log.view().keys[0].down);
        assert_eq!(kinds(&log.newest().unwrap()), ["LMB None"]);
        // The same mask again changes nothing.
        log.keys(10 * SECOND + 300_000, LMB);
        // E goes down while the button is held, then both go up.
        log.keys(10 * SECOND + 500_000, LMB | E);
        log.keys(10 * SECOND + 920_000, E);
        log.keys(10 * SECOND + 950_000, 0);
        let view = log.view();
        assert!(view.keys.iter().all(|key| !key.down));
        // Hold times are in the record, not in what the overlay is given.
        assert_eq!(
            kinds(&log.newest().unwrap()),
            ["LMB Some(820000)", "E Some(450000)"]
        );
    }

    #[test]
    fn the_overlay_gets_every_key_and_the_record_leaves_movement_out() {
        let bound: Vec<_> = WATCHED_KEYS
            .iter()
            .map(|key| (key.name, key.action))
            .collect();
        assert_eq!(
            bound[..5],
            [
                ("LMB", Some("Basic attack")),
                ("RMB", Some("Dodge")),
                ("Shift", Some("Dodge")),
                ("E", Some("Skill")),
                ("Q", Some("Ultimate")),
            ]
        );
        let space = WATCHED_KEYS
            .iter()
            .position(|key| key.name == "Space")
            .unwrap();
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(0, None), None);
        let w = WATCHED_KEYS.iter().position(|key| key.name == "W").unwrap();
        log.keys(100_000, 1 << space | 1 << w);
        let view = log.view();
        let names: Vec<_> = view.keys.iter().map(|key| key.name).collect();
        assert_eq!(
            names,
            [
                "LMB", "RMB", "Shift", "E", "Q", "1", "2", "3", "4", "Space", "T", "G", "W", "A",
                "S", "D"
            ]
        );
        let down: Vec<_> = view
            .keys
            .iter()
            .filter(|key| key.down)
            .map(|key| key.name)
            .collect();
        assert_eq!(down, ["Space", "W"]);
        // Moving is drawn, not recorded.
        assert_eq!(kinds(&log.newest().unwrap()), ["Space None"]);
        log.keys(200_000, 0);
        assert!(log.view().keys.iter().all(|key| !key.down));
        assert_eq!(kinds(&log.newest().unwrap()), ["Space Some(100000)"]);
    }

    #[test]
    fn time_with_the_interface_hidden_is_kept_apart() {
        let mut log = CombatLog::new(Names::builtin());
        // Hidden before any fight: nothing to note.
        log.interface(SECOND, false);
        log.interface(2 * SECOND, true);
        log.fight_started(&fight(10 * SECOND, None), None);
        log.interface(14 * SECOND, false);
        // Told twice changes nothing.
        log.interface(15 * SECOND, false);
        let view = log.view();
        assert_eq!(view.fights[0].paused_us, 0);
        assert_eq!(view.fights[0].paused_since_us, Some(14 * SECOND));
        log.interface(16 * SECOND, true);
        log.interface(20 * SECOND, false);
        // The fight ends during a second hide: counted up to the end.
        log.fight_ended(&fight(10 * SECOND, Some(21 * SECOND)));
        let view = log.view();
        assert_eq!(view.fights[0].paused_us, 3 * SECOND);
        assert_eq!(view.fights[0].paused_since_us, None);
        let record = log.newest().unwrap();
        let hides: Vec<_> = record
            .entries
            .iter()
            .filter_map(|entry| match entry.what {
                What::Interface { shown } => Some((entry.at_us / SECOND, shown)),
                _ => None,
            })
            .collect();
        assert_eq!(hides, [(14, false), (16, true), (20, false)]);
        // A fight that starts with the interface hidden is paused from its
        // start.
        log.fight_started(&fight(30 * SECOND, None), None);
        assert_eq!(log.view().fights[1].paused_since_us, Some(30 * SECOND));
        log.interface(31 * SECOND, true);
        assert_eq!(log.view().fights[1].paused_us, SECOND);
    }

    #[test]
    fn the_rate_counts_from_the_first_hit_a_character_deals() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        assert_eq!(log.view().fights[0].first_hit_us, None);
        // An enemy strikes first, and the game removes a unit: neither is
        // the player's hit.
        log.hit(&hit(11 * SECOND, monster(1), zankou(), 300, None));
        log.hit(&hit(12 * SECOND, zankou(), zankou(), 300, None));
        assert_eq!(log.view().fights[0].first_hit_us, None);
        // Hidden before the first hit.
        log.interface(13 * SECOND, false);
        log.interface(16 * SECOND, true);
        assert_eq!(log.view().fights[0].paused_before_hit_us, 3 * SECOND);
        log.hit(&hit(20 * SECOND, zankou(), monster(1), 1_000, None));
        // Hidden after it: that time is the rate's to leave out.
        log.interface(22 * SECOND, false);
        log.interface(23 * SECOND, true);
        log.hit(&hit(24 * SECOND, zankou(), monster(1), 1_000, None));
        let view = log.view().fights.remove(0);
        assert_eq!(view.first_hit_us, Some(20 * SECOND));
        assert_eq!(view.paused_us, 4 * SECOND);
        assert_eq!(view.paused_before_hit_us, 3 * SECOND);
        // The fight itself still starts when the game says so.
        assert_eq!(view.started_at_us, 10 * SECOND);
        // The saved record has both, under the names the app reads.
        let saved = serde_json::to_value(log.newest().unwrap()).unwrap();
        assert_eq!(saved["firstHitUs"], 20 * SECOND);
        assert_eq!(saved["pausedBeforeHitUs"], 3 * SECOND);
        assert!(saved.get("hides").is_none());
    }

    #[test]
    fn a_hit_told_late_moves_the_start_of_the_rate_back() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        log.interface(12 * SECOND, false);
        log.interface(15 * SECOND, true);
        log.hit(&hit(16 * SECOND, zankou(), monster(1), 1_000, None));
        assert_eq!(log.view().fights[0].paused_before_hit_us, 3 * SECOND);
        // Its answer came after the other's, and it landed as the interface
        // had been gone for a second.
        log.hit(&hit(13 * SECOND, zankou(), monster(1), 1_000, None));
        let view = log.view().fights.remove(0);
        assert_eq!(view.first_hit_us, Some(13 * SECOND));
        assert_eq!(view.paused_before_hit_us, SECOND);
        // One reported before the fight was declared counts from its start.
        log.hit(&hit(9 * SECOND, zankou(), monster(1), 1_000, None));
        let view = log.view().fights.remove(0);
        assert_eq!(view.first_hit_us, Some(10 * SECOND));
        assert_eq!(view.paused_before_hit_us, 0);
    }

    #[test]
    fn the_rate_counts_to_the_last_hit_a_character_deals() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        assert_eq!(log.view().fights[0].last_hit_us, None);
        log.hit(&hit(12 * SECOND, zankou(), monster(1), 1_000, None));
        log.hit(&hit(14 * SECOND, zankou(), monster(1), 1_000, None));
        // An enemy strikes after that: not the player's hit.
        log.hit(&hit(15 * SECOND, monster(1), zankou(), 300, None));
        assert_eq!(log.view().fights[0].last_hit_us, Some(14 * SECOND));
        // One told late, from between the two, moves neither end.
        log.hit(&hit(13 * SECOND, zankou(), monster(1), 1_000, None));
        let view = log.view().fights.remove(0);
        assert_eq!(view.first_hit_us, Some(12 * SECOND));
        assert_eq!(view.last_hit_us, Some(14 * SECOND));
        // Hidden across the last hit, and again during the long wait for
        // the game's "leave" call: the part after the hit is the rate's to
        // keep.
        log.interface(13_500_000, false);
        log.interface(16 * SECOND, true);
        log.interface(20 * SECOND, false);
        log.interface(24 * SECOND, true);
        log.fight_ended(&fight(10 * SECOND, Some(60 * SECOND)));
        let view = log.view().fights.remove(0);
        assert_eq!(view.paused_us, 6_500_000);
        assert_eq!(view.paused_before_hit_us, 0);
        assert_eq!(view.paused_after_hit_us, 6 * SECOND);
        // The fight itself still ends when the game says so.
        assert_eq!(view.ended_at_us, Some(60 * SECOND));
        // The saved record has both, under the names the app reads.
        let saved = serde_json::to_value(log.newest().unwrap()).unwrap();
        assert_eq!(saved["lastHitUs"], 14 * SECOND);
        assert_eq!(saved["pausedAfterHitUs"], 6 * SECOND);
    }

    #[test]
    fn a_record_without_its_first_hit_gets_it_from_its_entries() {
        // The record as an older build saved it: no first hit, nothing
        // counted before it.
        let older = |log: &CombatLog| FightLog {
            first_hit_us: None,
            paused_before_hit_us: 0,
            last_hit_us: None,
            paused_after_hit_us: 0,
            hides: Vec::new(),
            ..log.newest().unwrap()
        };
        let mut log = CombatLog::new(Names::builtin());
        // Hidden from the fight's start, which has no entry of its own;
        // around the first hit; and as the fight ends.
        log.interface(9 * SECOND, false);
        log.fight_started(&fight(10 * SECOND, None), None);
        log.interface(12 * SECOND, true);
        log.hit(&hit(13 * SECOND, monster(1), zankou(), 300, None));
        log.interface(19 * SECOND, false);
        log.hit(&hit(20 * SECOND, zankou(), monster(1), 1_000, None));
        log.interface(22 * SECOND, true);
        log.interface(29 * SECOND, false);
        log.fight_ended(&fight(10 * SECOND, Some(30 * SECOND)));
        let kept = log.newest().unwrap();
        assert_eq!(kept.paused_us, 6 * SECOND);
        assert_eq!(kept.paused_before_hit_us, 3 * SECOND);
        // The one hit is the last as well: hidden 20 to 22 s and 29 to 30 s
        // after it.
        assert_eq!(kept.last_hit_us, Some(20 * SECOND));
        assert_eq!(kept.paused_after_hit_us, 3 * SECOND);
        let mut record = older(&log);
        record.count_rate_from_entries();
        // The same as what was counted live, hides included.
        assert_eq!(record, kept);
        // Counting again changes nothing.
        record.count_rate_from_entries();
        assert_eq!(record, kept);

        // With its front lost, the first hit may be too: left alone.
        let mut cut = older(&log);
        cut.dropped = 1;
        cut.count_rate_from_entries();
        assert_eq!(cut.first_hit_us, None);

        // Hidden from start to end: no entry, only the total.
        log.fight_started(&fight(40 * SECOND, None), None);
        log.hit(&hit(43 * SECOND, zankou(), monster(1), 1_000, None));
        log.fight_ended(&fight(40 * SECOND, Some(50 * SECOND)));
        let kept = log.newest().unwrap();
        assert_eq!(kept.paused_before_hit_us, 3 * SECOND);
        let mut record = older(&log);
        record.count_rate_from_entries();
        assert_eq!(record, kept);
    }

    #[test]
    fn a_monster_named_after_its_first_entries_stays_one_enemy() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(9 * SECOND, None), None);
        // The monster strikes first: nothing names it yet.
        log.hit(&hit(9 * SECOND + 100_000, monster(1), zankou(), 50, None));
        let mut second = hit(9 * SECOND + 200_000, monster(2), zankou(), 60, None);
        second.reported_by = Some(monster(1));
        log.hit(&second);
        assert_eq!(
            kinds(&log.newest().unwrap()),
            ["00000001 -> Zankou 50", "00000001 2 -> Zankou 60"]
        );
        // The player's hit carries its max health, and now it is named.
        let mut named = hit(9 * SECOND + 300_000, zankou(), monster(1), 2_000, None);
        named.target_name = Some("Decomposer".to_owned());
        log.hit(&named);
        let newest = log.newest().unwrap();
        assert_eq!(
            kinds(&newest),
            [
                "Decomposer -> Zankou 50",
                "00000001 2 -> Zankou 60",
                "Zankou -> Decomposer 2000"
            ]
        );
        let reported: Vec<Option<String>> = newest
            .entries
            .iter()
            .filter_map(|entry| match &entry.what {
                What::Hit { reported_by, .. } => Some(reported_by.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(reported, [None, Some("Decomposer".to_owned()), None]);
        // The other one keeps its number when it is named in turn.
        let mut other = hit(9 * SECOND + 400_000, zankou(), monster(2), 10, None);
        other.target_name = Some("Decomposer".to_owned());
        log.hit(&other);
        assert_eq!(
            kinds(&log.newest().unwrap()),
            [
                "Decomposer -> Zankou 50",
                "Decomposer 2 -> Zankou 60",
                "Zankou -> Decomposer 2000",
                "Zankou -> Decomposer 2 10"
            ]
        );
    }

    #[test]
    fn what_led_to_a_fight_belongs_to_it() {
        let mut log = CombatLog::new(Names::builtin());
        // Long before the fight: not part of it.
        log.keys(SECOND, E);
        log.keys(SECOND + 100_000, 0);
        // The attack that starts it: pressed, announced, then the first hit.
        log.keys(9 * SECOND, LMB);
        log.skill(360_492, &skill(9 * SECOND + 50_000, "Melee1"));
        log.fight_started(&fight(9 * SECOND + 400_000, None), None);
        log.keys(9 * SECOND + 600_000, 0);
        log.hit(&hit(
            9 * SECOND + 400_000,
            zankou(),
            monster(1),
            2_179,
            Some("Melee1"),
        ));
        assert_eq!(log.view().fights.len(), 1);
        assert_eq!(
            kinds(&log.newest().unwrap()),
            [
                "LMB Some(600000)",
                "None Some(\"Melee1\")",
                "Zankou -> 00000001 2179"
            ]
        );
        // The part's owner is filled in once it is known.
        let owners = HashMap::from([(
            360_492,
            Owner {
                character: "1036".to_owned(),
                hits: None,
            },
        )]);
        log.set_owners(&owners);
        assert_eq!(
            kinds(&log.newest().unwrap())[1],
            "Some(\"Zankou\") Some(\"Melee1\")"
        );
    }

    #[test]
    fn each_fight_is_its_own_section_with_its_totals() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        log.hit(&hit(10 * SECOND, zankou(), monster(1), 1_000, None));
        log.hit(&hit(11 * SECOND, zankou(), monster(2), 500, None));
        // A monster hits back, and the game removes one: neither is the
        // player's damage.
        log.hit(&hit(11 * SECOND, monster(1), zankou(), 70, None));
        log.hit(&hit(12 * SECOND, monster(2), monster(2), 9_999, None));
        let ended = fight(10 * SECOND, Some(13 * SECOND));
        log.fight_ended(&ended);
        // An answer that comes just after the end still counts.
        log.hit(&hit(13 * SECOND, zankou(), monster(1), 25, None));
        // One that comes much later does not.
        log.hit(&hit(30 * SECOND, zankou(), monster(1), 1, None));

        log.fight_started(&fight(40 * SECOND, None), None);
        log.hit(&hit(40 * SECOND, zankou(), monster(3), 300, None));

        let view = log.view();
        assert_eq!(view.fights.len(), 2);
        let (first, second) = (&view.fights[0], &view.fights[1]);
        assert_eq!((first.index, first.hits, first.damage), (1, 3, 1_525));
        assert_eq!(first.ended_at_us, Some(13 * SECOND));
        // Only the newest fight carries its actions.
        assert!(first.actions.is_empty());
        assert_eq!((second.index, second.hits, second.damage), (2, 1, 300));
        assert_eq!(second.ended_at_us, None);
        assert_eq!(kinds(&log.newest().unwrap()), ["Zankou -> 00000001 3 300"]);
        assert_eq!(log.dealt(), BTreeMap::from([("Zankou".to_owned(), 300)]));
    }

    #[test]
    fn the_overlay_gets_the_latest_actions_with_what_each_dealt() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(0, None), None);
        let sections = [
            "Melee1",
            "Branch1",
            "PowerSkill1",
            "MagicMeleePre",
            "branch2",
        ];
        for (step, section) in sections.iter().enumerate() {
            let at = step as i64 * SECOND;
            log.skill(360_492, &skill(at, section));
            for extra in 0..3 {
                let at = at + 100_000 * (extra + 1);
                log.hit(&hit(at, zankou(), monster(1), 1_000, Some(section)));
            }
        }
        // A monster's hit and a key press are not actions; a tick that
        // comes a little late goes to the action it is filed under.
        log.hit(&hit(5 * SECOND, monster(1), zankou(), 70, None));
        log.keys(5 * SECOND, LMB);
        log.hit(&hit(
            5 * SECOND,
            zankou(),
            monster(1),
            505,
            Some("PowerSkill1"),
        ));
        // A hit under another name gets a line of its own.
        log.hit(&hit(6 * SECOND, zankou(), monster(1), 9, Some("Skill9")));

        let actions = &log.view().fights[0].actions;
        assert_eq!(actions.len(), VIEW_ACTIONS);
        let lines: Vec<_> = actions
            .iter()
            .map(|action| {
                (
                    action.character.as_deref(),
                    action.label.as_str(),
                    action.hits,
                    action.damage,
                )
            })
            .collect();
        assert_eq!(
            lines,
            [
                (Some("Zankou"), "PowerSkill1", 4, 3_505),
                (Some("Zankou"), "MagicMeleePre", 3, 3_000),
                (Some("Zankou"), "branch2", 3, 3_000),
                (Some("Zankou"), "Skill9", 1, 9),
            ]
        );
    }

    #[test]
    fn an_action_says_what_each_target_took() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(0, None), None);
        // 5253 is Zankou's held attack, "Flickering Shadow" in his kit: the
        // effect names the damage, whatever section came last.
        let mut swing = |at: i64, target: i32, damage: i64| {
            let mut hit = hit(at, zankou(), monster(target), damage, Some("Melee1"));
            hit.effect = Some(5253);
            log.hit(&hit);
        };
        swing(0, 1, 1_000);
        swing(100_000, 2, 1_100);
        swing(200_000, 1, 1_200);
        swing(300_000, 3, 900);
        // Long after: the same attack again, a new action.
        swing(300_000 + ACTION_GAP_US + 1, 2, 50);

        let actions = &log.view().fights[0].actions;
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].label, "Flickering Shadow");
        assert_eq!((actions[0].hits, actions[0].damage), (4, 4_200));
        let took: Vec<_> = actions[0]
            .targets
            .iter()
            .map(|target| (target.name.as_str(), target.damage))
            .collect();
        assert_eq!(
            took,
            [
                ("00000001", 2_200),
                ("00000001 2", 1_100),
                ("00000001 3", 900)
            ]
        );
        assert_eq!(actions[1].targets.len(), 1);
        assert_eq!(actions[1].damage, 50);
    }

    #[test]
    fn a_finished_fight_is_handed_out_once_with_its_late_hits() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        log.keys(10 * SECOND + 100_000, LMB);
        log.keys(10 * SECOND + 500_000, 0);
        log.hit(&hit(10 * SECOND, zankou(), monster(1), 2_179, None));
        // Still on: nothing to take.
        assert!(log.take_finished(i64::MAX).is_empty());
        log.set_video("fight-sample.mkv".to_owned());
        log.fight_ended(&fight(10 * SECOND, Some(12 * SECOND)));
        // An answer can still come.
        assert!(log.take_finished(13 * SECOND).is_empty());
        log.hit(&hit(13 * SECOND, zankou(), monster(1), 21, None));
        let taken = log.take_finished(14 * SECOND);
        assert_eq!(taken.len(), 1);
        assert_eq!((taken[0].index, taken[0].damage), (1, 2_200));
        assert_eq!(taken[0].video.as_deref(), Some("fight-sample.mkv"));
        assert!(log.take_finished(i64::MAX).is_empty());

        // A fight that follows at once does not hold the one before back.
        log.fight_started(&fight(20 * SECOND, None), None);
        log.fight_ended(&fight(20 * SECOND, Some(21 * SECOND)));
        log.fight_started(&fight(21 * SECOND, None), None);
        let taken = log.take_finished(21 * SECOND);
        assert_eq!(taken.len(), 1);
        assert_eq!((taken[0].index, taken[0].video.as_deref()), (2, None));

        // A new capture counts from one again.
        log.reset();
        log.fight_started(&fight(30 * SECOND, None), None);
        log.fight_ended(&fight(30 * SECOND, Some(31 * SECOND)));
        assert_eq!(log.take_finished(i64::MAX).len(), 1);
    }

    fn started(part: u32, id: i32, class: &str, at_us: i64, duration_us: Option<i64>) -> BuffEvent {
        BuffEvent::Started {
            part,
            id,
            class: Some(class.to_owned()),
            at_us,
            duration_us,
            stacks: Some(1),
        }
    }

    #[test]
    fn a_buff_is_recorded_from_its_start_to_its_end() {
        const NAMED: &str = "Buff_Fork_DemonBlade_CritDmgUp";
        let mut log = CombatLog::new(Names::builtin());
        let owners = HashMap::from([(
            360_492,
            Owner {
                character: "1036".to_owned(),
                hits: None,
            },
        )]);
        log.set_owners(&owners);
        // On Zankou since long before the fight.
        log.buff(&started(360_492, 51, NAMED, SECOND, Some(15 * SECOND)));
        // One that ran out before the fight: its removal was missed. Left
        // out. One put on long before with no duration stays, as long as
        // its part sends changes; one on a part that went silent is gone.
        log.buff(&started(360_492, 40, NAMED, SECOND, Some(3 * SECOND)));
        log.buff(&started(360_492, 41, NAMED, -11 * 60 * SECOND, None));
        log.buff(&started(88, 1, NAMED, -11 * 60 * SECOND, None));
        // One that ran out, but was put on again since.
        log.buff(&started(360_492, 42, NAMED, 2 * SECOND, Some(3 * SECOND)));
        log.buff(&BuffEvent::Changed {
            part: 360_492,
            id: 42,
            at_us: 8 * SECOND,
            duration_us: None,
            stacks: None,
            refreshed: true,
        });
        // On an enemy's part, of an effect the game shows nobody: left out.
        log.buff(&started(77, 3, "GE_CoolDownBase", 2 * SECOND, None));
        // Buffs between fights do not push out the key presses that lead
        // to one.
        log.keys(9 * SECOND, LMB);
        for id in 100..100 + 2 * MAX_RECENT as i32 {
            log.buff(&started(
                360_492,
                id,
                "GE_CoolDownBase",
                9 * SECOND + 100_000,
                Some(100_000),
            ));
        }
        // On an enemy's part, but one the game names: recorded.
        log.buff(&started(
            77,
            4,
            NAMED,
            9 * SECOND + 500_000,
            Some(15 * SECOND),
        ));
        log.fight_started(&fight(10 * SECOND, None), None);
        log.buff(&BuffEvent::Changed {
            part: 360_492,
            id: 51,
            at_us: 11 * SECOND,
            duration_us: None,
            stacks: Some(2),
            refreshed: false,
        });
        log.buff(&BuffEvent::Ended {
            part: 360_492,
            id: 51,
            at_us: 12 * SECOND,
        });
        log.buff(&BuffEvent::Ended {
            part: 77,
            id: 3,
            at_us: 12 * SECOND,
        });
        log.fight_ended(&fight(10 * SECOND, Some(13 * SECOND)));
        let record = log.newest().unwrap();
        let named = |stacks: &str, ended: &str, gone: &str| {
            format!("buff Some(\"Zankou\") Some(\"{NAMED}\") {stacks} {ended} {gone}")
        };
        let mut expected = vec![
            named("Some(1)", "None", "None"),
            named("Some(2)", "Some(12000000)", "None"),
            named("Some(1)", "None", "None"),
            "LMB None".to_owned(),
        ];
        expected.extend(std::iter::repeat_n(
            "buff Some(\"Zankou\") Some(\"GE_CoolDownBase\") Some(1) None None".to_owned(),
            2 * MAX_RECENT,
        ));
        expected.push(format!("buff None Some(\"{NAMED}\") Some(1) None None"));
        assert_eq!(kinds(&record), expected);
        // The record says since when it was on, and what the game calls it.
        assert_eq!(record.entries[0].at_us, -11 * 60 * SECOND);
        assert_eq!(record.entries[1].at_us, SECOND);
        let What::Buff {
            name, duration_us, ..
        } = &record.entries[1].what
        else {
            panic!("a buff");
        };
        assert_eq!(name.as_deref(), Some("Ravenous Blade"));
        assert_eq!(*duration_us, Some(15 * SECOND));
        assert!(matches!(
            &record.entries[2].what,
            What::Buff {
                id: 42,
                refreshed_us: Some(8_000_000),
                ..
            }
        ));
        let json = serde_json::to_value(&record).unwrap();
        assert_eq!(json["entries"][1]["kind"], "buff");
        assert_eq!(json["entries"][1]["endedUs"], 12_000_000);
        assert!(json["entries"][1].get("goneUs").is_none());
        assert_eq!(json["entries"][2]["refreshedUs"], 8_000_000);
        let read: FightLog = serde_json::from_value(json).unwrap();
        assert_eq!(read.entries, record.entries);
        // The one that ended is not carried into the next fight; the ones
        // still on are, the short cooldowns ran out.
        log.fight_started(&fight(20 * SECOND, None), None);
        assert_eq!(
            kinds(&log.newest().unwrap()),
            [
                named("Some(1)", "None", "None"),
                format!("buff None Some(\"{NAMED}\") Some(1) None None"),
            ]
        );
        // A part left the view during the fight: the record says when.
        log.buff(&BuffEvent::Gone {
            part: 77,
            at_us: 20 * SECOND + 500_000,
        });
        assert_eq!(
            kinds(&log.newest().unwrap())[1],
            format!("buff None Some(\"{NAMED}\") Some(1) None Some(20500000)")
        );
        log.fight_ended(&fight(20 * SECOND, Some(21 * SECOND)));
        // Its buff is not on in the fight after; Zankou's part went silent.
        log.fight_started(&fight(31 * 60 * SECOND, None), None);
        assert!(kinds(&log.newest().unwrap()).is_empty());
    }

    #[test]
    fn a_record_reads_back_as_it_was_written() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), Some(Place::OpenWorld));
        log.keys(10 * SECOND, LMB);
        log.skill(360_492, &skill(10 * SECOND + 50_000, "Melee1"));
        log.hit(&hit(11 * SECOND, zankou(), monster(1), 2_179, None));
        log.interface(12 * SECOND, false);
        log.fight_ended(&fight(10 * SECOND, Some(13 * SECOND)));
        let record = log.newest().unwrap();
        let text = serde_json::to_string(&record).unwrap();
        let mut read: FightLog = serde_json::from_str(&text).unwrap();
        // The hides are not written: they are in the entries.
        assert_ne!(read, record);
        read.count_rate_from_entries();
        assert_eq!(read, record);
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["entries"][0]["kind"], "input");
        assert_eq!(json["entries"][0]["key"], "LMB");
        assert_eq!(json["entries"][2]["attacker"], "Zankou");
    }

    #[test]
    fn the_view_counts_critical_hits_and_follows_the_break_bar() {
        let mut log = CombatLog::new(Names::builtin());
        log.fight_started(&fight(10 * SECOND, None), None);
        let bar = |left: f32, emptied: bool| BreakBar {
            taken: Some(0.9),
            hits: 1,
            left,
            max: Some(70.0),
            emptied,
        };
        let mut first = hit(11 * SECOND, zankou(), monster(1), 100, None);
        first.critical = Some(true);
        first.break_bar = Some(bar(69.1, false));
        log.hit(&first);
        let mut second = hit(12 * SECOND, zankou(), monster(1), 100, None);
        second.critical = Some(false);
        log.hit(&second);
        // One that did not roll, such as Break damage.
        log.hit(&hit(13 * SECOND, zankou(), monster(1), 100, None));
        let view = log.view();
        let shown = &view.fights[0];
        assert_eq!((shown.dealt[0].hits, shown.dealt[0].rolled), (3, 2));
        assert_eq!(shown.dealt[0].critical, 1);
        let seen = shown.break_bar.as_ref().unwrap();
        assert_eq!(
            (seen.left, seen.max, seen.broken),
            (69.1, Some(70.0), false)
        );
        assert_eq!(shown.breaks, 0);

        let mut last = hit(14 * SECOND, zankou(), monster(1), 1, None);
        last.break_bar = Some(bar(0.0, true));
        log.hit(&last);
        let view = log.view();
        assert!(view.fights[0].break_bar.as_ref().unwrap().broken);
        assert_eq!(view.fights[0].breaks, 1);
    }
}

//! The history of fights: every fight's record, kept in the database.
//!
//! The capture thread stores a fight when it is over ([`keep`]). What is
//! stored is the record the overlay's log made of it
//! ([`crate::combat_log::FightLog`]), as JSON in two parts: the timeline,
//! and a summary with everything else, which is all a list needs. Logs that
//! older builds wrote to `recordings/fight-*.log.json` are taken in once
//! ([`import`]).
//!
//! # Reading a fight again
//!
//! A record holds attack and enemy names, and who a hit counts for, as they
//! were read at the time. [`reread`] works them out anew from the capture
//! the fight was seen in: the file goes through the same trackers as live
//! traffic, and its hits and skill calls go into a new [`CombatLog`] between
//! the fight's stored start and end. Two things only the live run knows are
//! taken from the stored record: the key presses, and when the game hid its
//! interface. A hit's Critical, Break bar, element and effect data stay
//! when the new reading lacks them. A reading that finds fewer hits than
//! are stored, or none for a stored hit with that data, is turned down
//! (see [`merge`]).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nte_capture::Direction;
use nte_protocol::unreal::Sender;
use nte_store::{FightRow, NewFight, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::break_bar::BreakBar;
use crate::buffs::BuffEvent;
use crate::calls::read_udp;
use crate::clock;
use crate::combat::{Fight, FightStart};
use crate::combat_log::{CombatLog, Dealt, Entry, FightLog, What, LEAD_US, TAIL_US};
use crate::engine::{infer_local_ip, EngineError};
use crate::hits::{Hit, HitTracker, Owner, SkillRef};
use crate::location::{LocationTracker, Place};
use crate::names::Names;
use crate::recorder::MAX_SECONDS;
use crate::share;

/// What one enemy took from the player's characters in a fight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EnemyTaken {
    pub name: String,
    pub damage: i64,
    pub hits: u32,
    /// One of those hits defeated it.
    pub defeated: bool,
}

/// The enemies the player's characters damaged, most damage first.
pub fn enemies(entries: &[Entry]) -> Vec<EnemyTaken> {
    let mut enemies: Vec<EnemyTaken> = Vec::new();
    for entry in entries {
        let What::Hit {
            target,
            damage,
            defeated,
            by_player: true,
            ..
        } = &entry.what
        else {
            continue;
        };
        let index = enemies
            .iter()
            .position(|enemy| enemy.name == *target)
            .unwrap_or_else(|| {
                enemies.push(EnemyTaken {
                    name: target.clone(),
                    damage: 0,
                    hits: 0,
                    defeated: false,
                });
                enemies.len() - 1
            });
        let enemy = &mut enemies[index];
        enemy.damage += damage;
        enemy.hits += 1;
        enemy.defeated |= defeated;
    }
    enemies.sort_by_key(|enemy| std::cmp::Reverse(enemy.damage));
    enemies
}

/// A fight's record without its timeline: [`FightLog`] less its entries,
/// plus `enemies`. The database keeps it as JSON (`fight.summary`): older
/// records lack what was added after them, and still have to be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FightSummary {
    /// Counts fights since the capture started, from 1.
    pub index: u32,
    pub started_at_us: i64,
    pub ended_at_us: Option<i64>,
    /// Where it started, when the capture says.
    pub place: Option<Place>,
    /// Hits by the player's characters, and their damage.
    pub hits: u32,
    pub damage: i64,
    pub dealt: Vec<Dealt>,
    /// How long the game hid its interface during the fight, hides that
    /// have ended only; and since when it is hidden, while it is.
    #[serde(default)]
    pub paused_us: i64,
    pub paused_since_us: Option<i64>,
    /// File name of the video it is on, when one was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub video: Option<String>,
    /// The first hit by one of the player's characters: damage per second
    /// counts from here. `None` with damage dealt is a record from before
    /// this was kept.
    pub first_hit_us: Option<i64>,
    /// The part of `paused_us` from before that hit.
    #[serde(default)]
    pub paused_before_hit_us: i64,
    /// Their last hit: the rate of a fight that is over counts to here, not
    /// to the game's "leave" call. `None` with damage dealt is a record from
    /// before this was kept; the rate then runs to the end.
    #[serde(default)]
    pub last_hit_us: Option<i64>,
    /// The part of `paused_us` from after that hit.
    #[serde(default)]
    pub paused_after_hit_us: i64,
    /// Lines lost from the front of a very long fight.
    #[serde(default)]
    pub dropped: u32,
    /// Most damage first.
    #[serde(default)]
    pub enemies: Vec<EnemyTaken>,
}

impl FightSummary {
    fn of(fight: &FightLog) -> Self {
        // Every field is named, so that one added to the record is not
        // forgotten here.
        let FightLog {
            index,
            started_at_us,
            ended_at_us,
            place,
            hits,
            damage,
            dealt,
            paused_us,
            paused_since_us,
            video,
            first_hit_us,
            paused_before_hit_us,
            last_hit_us,
            paused_after_hit_us,
            entries,
            dropped,
            hides: _,
        } = fight.clone();
        Self {
            index,
            started_at_us,
            ended_at_us,
            place,
            hits,
            damage,
            dealt,
            paused_us,
            paused_since_us,
            video,
            first_hit_us,
            paused_before_hit_us,
            last_hit_us,
            paused_after_hit_us,
            dropped,
            enemies: enemies(&entries),
        }
    }
}

/// One stored fight, as a list shows it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StoredFight {
    pub id: i64,
    /// The capture it was seen in, when that is known.
    pub session_id: Option<i64>,
    /// When it was last read again from that capture.
    pub reread_at_us: Option<i64>,
    /// Its video is kept when old videos are cleaned up.
    pub locked: bool,
    pub fight: FightSummary,
}

/// The stored fights, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FightList {
    /// Changes whenever a stored fight does.
    pub revision: String,
    /// How many are stored; the list may hold fewer.
    pub total: i64,
    /// How many were left out of this list because their record cannot be
    /// read. They are counted in `total`, and stay stored as they are.
    pub unreadable: u32,
    /// How many of those are locked: the clean-up keeps the videos that could
    /// be theirs.
    pub unreadable_locked: u32,
    pub fights: Vec<StoredFight>,
}

/// Everything stored about one fight.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FightDetail {
    #[serde(flatten)]
    pub stored: StoredFight,
    /// The fight's timeline, oldest first.
    pub entries: Vec<Entry>,
    /// Its video is there to be opened.
    pub video_exists: bool,
    /// When the clean-up will delete that video; `None` when it will not:
    /// the fight is locked, or videos are kept for good.
    pub video_kept_until_us: Option<i64>,
    /// Path of the capture it was seen in, when the file is still there.
    pub capture: Option<String>,
}

/// A fight that was read again: what was stored, and what is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Reread {
    pub id: i64,
    pub started_at_us: i64,
    pub hits_before: u32,
    pub hits_after: u32,
    pub damage_before: i64,
    pub damage_after: i64,
    /// Hits whose Critical, Break bar, element or effect data the new
    /// reading did not give: they kept the stored data.
    pub kept: u32,
}

/// A fight that could not be read again; its record is as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotReread {
    pub id: i64,
    pub started_at_us: i64,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RereadReport {
    pub read: Vec<Reread>,
    pub failed: Vec<NotReread>,
}

/// Where the clock of damage per second starts and ends, read from a
/// record's timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RateBounds {
    /// The first hit by one of the player's characters, and how long the
    /// game had hidden its interface by then.
    first_hit_us: i64,
    paused_before_hit_us: i64,
    /// Their last hit, and the hidden time after it. `None` when the
    /// timeline holds no such hit: the rate then runs to the fight's end.
    last_hit_us: Option<i64>,
    paused_after_hit_us: i64,
}

/// The bounds of the rate's clock in a record's timeline. `None` without a
/// hit by one of the player's characters.
fn rate_bounds(fight: &FightLog) -> Option<RateBounds> {
    // The live count's own reading of a timeline, so the two cannot differ.
    // It declines a timeline with its front dropped, as the first hit may
    // be among the lost entries; the end of the timeline is whole, so the
    // last hit and the hides after it are read all the same.
    let mut counted = FightLog {
        dropped: 0,
        ..fight.clone()
    };
    counted.count_rate_from_entries();
    if fight.dropped > 0 && fight.hits > 0 {
        // The first hits are lost: count from the fight's start.
        return Some(RateBounds {
            first_hit_us: fight.started_at_us,
            paused_before_hit_us: 0,
            last_hit_us: counted.last_hit_us,
            paused_after_hit_us: counted.paused_after_hit_us,
        });
    }
    Some(RateBounds {
        first_hit_us: counted.first_hit_us?,
        paused_before_hit_us: counted.paused_before_hit_us,
        last_hit_us: counted.last_hit_us,
        paused_after_hit_us: counted.paused_after_hit_us,
    })
}

/// The game hid its interface when the fight started. That has no entry of
/// its own: the first one is the interface's return, or there is none.
fn hidden_at_start(fight: &FightLog) -> bool {
    fight
        .entries
        .iter()
        .find_map(|entry| match entry.what {
            What::Interface { shown } => Some(shown),
            _ => None,
        })
        .unwrap_or(fight.paused_us > 0)
}

/// A record as its two stored texts: the summary and the timeline.
fn texts(fight: &FightLog) -> Result<(String, String), serde_json::Error> {
    let mut summary = FightSummary::of(fight);
    // With the whole timeline at hand it is worked out anew: a record that
    // was read again has its hides back only now.
    if fight.dropped == 0 || summary.first_hit_us.is_none() {
        if let Some(bounds) = rate_bounds(fight) {
            summary.first_hit_us = Some(bounds.first_hit_us);
            summary.paused_before_hit_us = bounds.paused_before_hit_us;
            summary.last_hit_us = bounds.last_hit_us;
            summary.paused_after_hit_us = bounds.paused_after_hit_us;
        }
    }
    Ok((
        serde_json::to_string(&summary)?,
        serde_json::to_string(&fight.entries)?,
    ))
}

/// Give the stored fights from before the end of the rate's clock was kept
/// (`lastHitUs`) the bounds of that clock, from their timeline. Only what
/// the summary lacks is filled in: the rest of it stays as it was stored.
/// Done once: a summary that has the field, `null` included, is not read
/// again. A summary that cannot be read is left alone, and the list counts
/// it. A timeline that cannot be read is left alone too, with a line in the
/// log: the list shows such a fight with its old rate.
pub(crate) fn complete_rates(store: &Store) -> Result<u32, EngineError> {
    let mut completed = 0;
    for row in store.fights(usize::MAX)? {
        let Ok(mut summary) = serde_json::from_str::<Value>(&row.summary) else {
            continue;
        };
        if !summary.is_object() || summary.get("lastHitUs").is_some() {
            continue;
        }
        let Some((_, entries)) = store.fight(row.id)? else {
            continue;
        };
        let fight = match record(&row.summary, &entries) {
            Ok(fight) => fight,
            Err(error) => {
                tracing::warn!(
                    id = row.id,
                    "the rate of a stored fight keeps running to its end: {}",
                    unreadable(&error)
                );
                continue;
            }
        };
        let bounds = rate_bounds(&fight);
        if summary.get("firstHitUs").is_none_or(Value::is_null) {
            if let Some(bounds) = bounds {
                summary["firstHitUs"] = bounds.first_hit_us.into();
                summary["pausedBeforeHitUs"] = bounds.paused_before_hit_us.into();
            }
        }
        summary["lastHitUs"] = bounds.and_then(|bounds| bounds.last_hit_us).into();
        summary["pausedAfterHitUs"] = bounds.map_or(0, |bounds| bounds.paused_after_hit_us).into();
        store.update_fight_summary(row.id, &summary.to_string(), clock::now_us())?;
        completed += 1;
    }
    Ok(completed)
}

/// The record two stored texts hold.
fn record(summary: &str, entries: &str) -> Result<FightLog, serde_json::Error> {
    let mut whole: Value = serde_json::from_str(summary)?;
    whole["entries"] = serde_json::from_str(entries)?;
    serde_json::from_value(whole)
}

/// Why a stored record cannot be read, for the log and the page. serde quotes
/// the value it stumbled on; that is the record's own text and is left out.
fn unreadable(error: &serde_json::Error) -> String {
    let whole = error.to_string();
    let place = format!(" at line {} column {}", error.line(), error.column());
    let text = whole.strip_suffix(&place).unwrap_or(&whole);
    let said = if text.starts_with("missing field") || text.starts_with("duplicate field") {
        // The name is the program's.
        text.to_owned()
    } else {
        let kind = text.split([':', '`', '"']).next().unwrap_or_default();
        let expected = text.rfind(", expected").map_or("", |at| &text[at..]);
        // Without a quoted value the kind is the whole message already.
        let expected = if kind == text { "" } else { expected };
        format!("{}{expected}", kind.trim_end())
    };
    if error.line() == 0 {
        said
    } else {
        said + &place
    }
}

fn json_error(error: serde_json::Error) -> EngineError {
    EngineError::Io(error.into())
}

/// Store a fight that is over. False when it is stored already.
pub(crate) fn keep(
    store: &Store,
    session_id: Option<i64>,
    fight: &FightLog,
) -> Result<bool, EngineError> {
    let (summary, entries) = texts(fight).map_err(json_error)?;
    Ok(store.add_fight(
        &NewFight {
            started_at_us: fight.started_at_us,
            ended_at_us: fight.ended_at_us,
            session_id,
            summary,
            entries,
        },
        clock::now_us(),
    )?)
}

/// The video of each fight listed in `fights.jsonl`, by the fight's start.
fn listed_videos(recordings: &Path) -> HashMap<i64, String> {
    let text = fs::read_to_string(recordings.join(crate::recorder::LOG_NAME)).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let line: Value = serde_json::from_str(line).ok()?;
            Some((
                line["startedAtUs"].as_i64()?,
                line["video"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// Take in the fight logs older builds wrote next to the videos. Fights
/// stored already are left alone, so this can run any number of times.
pub(crate) fn import(store: &Store, recordings: &Path) -> Result<u32, EngineError> {
    let Ok(directory) = fs::read_dir(recordings) else {
        // Nothing was ever recorded.
        return Ok(0);
    };
    let videos = listed_videos(recordings);
    let mut added = 0;
    for file in directory.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let Some(stem) = name
            .strip_suffix(".log.json")
            .filter(|stem| stem.starts_with("fight-"))
        else {
            continue;
        };
        let read = fs::read_to_string(file.path())
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str::<FightLog>(&text).map_err(|e| e.to_string()));
        let mut fight = match read {
            Ok(fight) => fight,
            Err(error) => {
                // One damaged file does not hide the others.
                tracing::warn!("could not read the fight log {name}: {error}");
                continue;
            }
        };
        if fight.video.is_none() {
            let own = format!("{stem}.mkv");
            fight.video = videos
                .get(&fight.started_at_us)
                .cloned()
                .or_else(|| recordings.join(&own).is_file().then_some(own));
        }
        for entry in &mut fight.entries {
            // The oldest logs have the section only.
            if let What::Hit {
                dealt_by, after, ..
            } = &mut entry.what
            {
                if dealt_by.is_none() {
                    dealt_by.clone_from(after);
                }
            }
        }
        let session = store.session_at(fight.started_at_us)?;
        added += u32::from(keep(store, session, &fight)?);
    }
    Ok(added)
}

fn stored(row: FightRow) -> Result<StoredFight, EngineError> {
    let fight =
        serde_json::from_str(&row.summary).map_err(|error| EngineError::UnreadableFight {
            id: row.id,
            reason: unreadable(&error),
        })?;
    Ok(StoredFight {
        id: row.id,
        session_id: row.session_id,
        reread_at_us: row.reread_at_us,
        locked: row.locked,
        fight,
    })
}

/// The latest `limit` fights, or `None` when nothing changed since the list
/// with the revision `known`. A record that cannot be read is left out and
/// counted: one damaged fight does not hide the others.
pub(crate) fn list(
    store: &Store,
    limit: usize,
    known: Option<&str>,
) -> Result<Option<FightList>, EngineError> {
    let (total, saved_at_us) = store.fights_state()?;
    let revision = format!("{total}-{saved_at_us}");
    if known == Some(revision.as_str()) {
        return Ok(None);
    }
    let mut fights = Vec::new();
    let (mut unreadable, mut unreadable_locked) = (0, 0);
    for row in store.fights(limit)? {
        let locked = row.locked;
        match stored(row) {
            Ok(fight) => fights.push(fight),
            Err(error) => {
                tracing::warn!("left out of the list of fights: {error}");
                unreadable += 1;
                unreadable_locked += u32::from(locked);
            }
        }
    }
    Ok(Some(FightList {
        revision,
        total,
        unreadable,
        unreadable_locked,
        fights,
    }))
}

/// Whether a stored name is a plain file name of a video, as the app writes it.
fn is_video_name(name: &str) -> bool {
    let name = Path::new(name);
    let mut parts = name.components();
    let plain = matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none();
    plain
        && name
            .extension()
            .is_some_and(|extension| extension == "mp4" || extension == "mkv")
}

/// A fight's video, when it has one and the file is there. The name comes
/// from the database: only a plain file name in the recordings folder is
/// taken.
fn video_path(recordings: &Path, video: Option<&str>) -> Option<PathBuf> {
    let name = video.filter(|name| is_video_name(name))?;
    // A recording is a Matroska file until it is finished, and those of
    // older builds stay so until they are asked for; see [`crate::share`].
    ["mp4", "mkv"]
        .into_iter()
        .map(|extension| recordings.join(name).with_extension(extension))
        .find(|path| path.is_file())
}

pub(crate) fn video(
    store: &Store,
    recordings: &Path,
    id: i64,
) -> Result<Option<PathBuf>, EngineError> {
    let Some((row, _)) = store.fight(id)? else {
        return Err(EngineError::UnknownFight(id));
    };
    Ok(video_path(recordings, stored(row)?.fight.video.as_deref()))
}

/// What a clean-up of old videos removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cleaned {
    pub videos: u32,
    pub bytes: u64,
}

fn days(count: u32) -> Duration {
    Duration::from_secs(u64::from(count) * 86_400)
}

/// The fight videos in the recordings folder: `fight-20261227-212615.mp4`,
/// its small copy to send, and recordings still in Matroska. Anything else
/// in there is not the app's to count or delete.
fn fight_videos(recordings: &Path) -> Vec<(String, PathBuf, fs::Metadata)> {
    let Ok(directory) = fs::read_dir(recordings) else {
        // Nothing was ever recorded.
        return Vec::new();
    };
    directory
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            let metadata = file.metadata().ok()?;
            let video = name.ends_with(".mp4") || name.ends_with(".mkv");
            (name.starts_with("fight-") && video && metadata.is_file())
                .then(|| (name, file.path(), metadata))
        })
        .collect()
}

/// How many fight videos there are, and their size.
pub(crate) fn video_usage(recordings: &Path) -> (u32, u64) {
    fight_videos(recordings)
        .iter()
        .fold((0, 0), |(count, bytes), (_, _, metadata)| {
            (count + 1, bytes + metadata.len())
        })
}

/// Fights with a video they may share start at most this far apart: the
/// longest video, and a minute for ffmpeg to start and stop.
const SHARED_WITHIN_US: u64 = (MAX_SECONDS as u64 + 60) * 1_000_000;

/// The videos of the locked fights, by [`share::stem`]: a lock holds the video
/// in either format and its small copy.
///
/// When a locked fight's record is so damaged that its video is not known, every
/// video that could be it is held: those no other fight names, and those of
/// the fights near it in time, as fights that follow at once share a video.
struct Held {
    named: HashSet<String>,
    /// The videos known to be another fight's, when a lock's is not known.
    only_others: Option<HashSet<String>>,
}

impl Held {
    fn read(store: &Store) -> Result<Self, EngineError> {
        let mut named = HashSet::new();
        let mut unknown = Vec::new();
        let mut others = Vec::new();
        for row in store.fights(usize::MAX)? {
            // Only the name counts here: a record that does not fit otherwise
            // may still have it.
            let video = serde_json::from_str::<Value>(&row.summary)
                .ok()
                .and_then(|fight| Some(fight["video"].as_str()?.to_owned()))
                .filter(|name| is_video_name(name))
                .map(|name| share::stem(&name).to_owned());
            let (id, locked, started_at_us) = (row.id, row.locked, row.started_at_us);
            match video {
                Some(video) if locked => drop(named.insert(video)),
                Some(video) => others.push((started_at_us, video)),
                // A record in order that names no video has none.
                None if locked => {
                    let has_none = stored(row).is_ok_and(|fight| fight.fight.video.is_none());
                    if !has_none {
                        tracing::warn!(
                            "fight {id} is locked and its video is not known: videos that \
                             could be it are kept"
                        );
                        unknown.push(started_at_us);
                    }
                }
                None => {}
            }
        }
        let near = |at_us: i64| {
            unknown
                .iter()
                .any(|lost| at_us.abs_diff(*lost) <= SHARED_WITHIN_US)
        };
        let only_others = (!unknown.is_empty()).then(|| {
            let near_ones: HashSet<&String> = others
                .iter()
                .filter(|(at_us, _)| near(*at_us))
                .map(|(_, video)| video)
                .collect();
            others
                .iter()
                .filter(|(_, video)| !near_ones.contains(video))
                .map(|(_, video)| video.clone())
                .collect()
        });
        Ok(Self { named, only_others })
    }

    fn holds(&self, video: &str) -> bool {
        let stem = share::stem(video);
        self.named.contains(stem)
            || self
                .only_others
                .as_ref()
                .is_some_and(|others| !others.contains(stem))
    }
}

/// Delete the fight videos written more than `keep_days` days before `now`,
/// except those of locked fights ([`Held`]). A video no stored fight names goes by its
/// age too. The fights themselves stay: only the files go, for good.
pub(crate) fn clean_videos(
    store: &Store,
    recordings: &Path,
    keep_days: u32,
    now: SystemTime,
) -> Result<Cleaned, EngineError> {
    let held = Held::read(store)?;
    let mut cleaned = Cleaned::default();
    for (name, path, metadata) in fight_videos(recordings) {
        // A file from the future (the clock was set back) has no age: it stays.
        let old = metadata
            .modified()
            .ok()
            .and_then(|written| now.duration_since(written).ok())
            .is_some_and(|age| age >= days(keep_days));
        if !old || held.holds(&name) {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => {
                cleaned.videos += 1;
                cleaned.bytes += metadata.len();
            }
            Err(error) => tracing::warn!("could not delete the old video {name}: {error}"),
        }
    }
    Ok(cleaned)
}

/// When the clean-up will delete a video: `keep_days` after it was written.
fn kept_until_us(video: &Path, keep_days: u32) -> Option<i64> {
    let until = fs::metadata(video).ok()?.modified().ok()? + days(keep_days);
    i64::try_from(until.duration_since(UNIX_EPOCH).ok()?.as_micros()).ok()
}

/// Lock a fight or unlock it; see [`clean_videos`].
pub(crate) fn set_locked(store: &Store, id: i64, locked: bool) -> Result<(), EngineError> {
    if store.set_fight_locked(id, locked, clock::now_us())? {
        Ok(())
    } else {
        Err(EngineError::UnknownFight(id))
    }
}

pub(crate) fn detail(
    store: &Store,
    recordings: &Path,
    keep_days: Option<u32>,
    id: i64,
) -> Result<FightDetail, EngineError> {
    let (row, entries) = store.fight(id)?.ok_or(EngineError::UnknownFight(id))?;
    let fight = stored(row)?;
    let capture = match fight.session_id {
        Some(session) => store.session(session)?.map(|session| session.pcap_path),
        None => None,
    };
    let video = video_path(recordings, fight.fight.video.as_deref());
    Ok(FightDetail {
        video_kept_until_us: match (&video, keep_days) {
            (Some(video), Some(keep_days)) if !fight.locked => kept_until_us(video, keep_days),
            _ => None,
        },
        video_exists: video.is_some(),
        capture: capture.filter(|path| Path::new(path).is_file()),
        entries: serde_json::from_str(&entries).map_err(|error| EngineError::UnreadableFight {
            id,
            reason: unreadable(&error),
        })?,
        stored: fight,
    })
}

/// What a capture file says about hits, skill calls and places.
struct Reading {
    /// The times of the first and last packet.
    first_us: i64,
    last_us: i64,
    hits: Vec<Hit>,
    skills: Vec<(u32, SkillRef)>,
    /// What happened to buffs, in the order of time.
    buffs: Vec<BuffEvent>,
    owners: HashMap<u32, Owner>,
    /// Each place the player was in, and since when.
    places: Vec<(i64, Place)>,
}

/// Read a capture file the way the capture thread reads live traffic: every
/// packet of the game, whichever server it goes to.
fn read_capture(path: &Path) -> Result<Reading, EngineError> {
    let packets = read_udp(path)?;
    let local = infer_local_ip(packets.iter().map(|p| (*p.src.ip(), *p.dst.ip())));
    let mut tracker = HitTracker::new();
    let mut location = LocationTracker::new();
    let mut reading = Reading {
        first_us: packets.first().map_or(i64::MAX, |packet| packet.ts_us),
        last_us: packets.last().map_or(i64::MIN, |packet| packet.ts_us),
        hits: Vec::new(),
        skills: Vec::new(),
        buffs: Vec::new(),
        owners: HashMap::new(),
        places: Vec::new(),
    };
    for packet in &packets {
        let direction = if Some(*packet.src.ip()) == local {
            Direction::Outbound
        } else {
            Direction::Inbound
        };
        let sender = if direction == Direction::Outbound {
            Sender::Client
        } else {
            Sender::Server
        };
        reading
            .hits
            .extend(tracker.offer(packet.ts_us, sender, &packet.payload));
        // What a hit took from the Break bar can follow its answer.
        tracker.complete_breaks(&mut reading.hits);
        reading.skills.extend(tracker.take_skill_uses());
        reading.buffs.extend(tracker.take_buff_events());
        if direction != Direction::Outbound {
            if let Some(at) = location.offer(packet.ts_us, packet.src, &packet.payload) {
                reading.places.push((packet.ts_us, at.place.clone()));
            }
        }
    }
    // With the whole file read, every character's part is as well known as
    // it will be: link again the hits that came before it was.
    reading.owners = tracker.owners();
    for hit in &mut reading.hits {
        if let Some(skill) = tracker.skill_with(&reading.owners, hit) {
            hit.skill = Some(skill);
        }
    }
    Ok(reading)
}

/// Something that goes into the new record, in the order of time.
enum Event<'a> {
    Skill(u32, &'a SkillRef),
    Hit(&'a Hit),
    Buff(&'a BuffEvent),
    Interface(bool),
}

fn buff_time(event: &BuffEvent) -> i64 {
    match event {
        BuffEvent::Started { at_us, .. }
        | BuffEvent::Changed { at_us, .. }
        | BuffEvent::Ended { at_us, .. }
        | BuffEvent::Gone { at_us, .. } => *at_us,
    }
}

/// When a stored fight ended, for the few that never saw their end.
fn end_of(fight: &FightLog) -> i64 {
    fight.ended_at_us.unwrap_or_else(|| {
        fight
            .entries
            .last()
            .map_or(fight.started_at_us, |entry| entry.at_us)
    })
}

/// Make the records of `fights` anew from one capture's reading. `fights`
/// are that capture's, oldest first; the result is in the same order.
///
/// Every hit of the capture is offered, those outside the fights too: they
/// count where enemies are numbered, as they did live. So is everything
/// that happened to buffs: a buff on since before a fight is in its record.
fn replay(names: &Names, reading: &Reading, fights: &[&FightLog]) -> Vec<FightLog> {
    let mut log = CombatLog::new(names.clone());
    log.set_owners(&reading.owners);
    let mut hits = reading.hits.iter().peekable();
    let mut buffs = reading.buffs.iter().peekable();
    let mut ended_before = i64::MIN;
    let mut records = Vec::with_capacity(fights.len());
    for (index, old) in fights.iter().enumerate() {
        let (start, end) = (old.started_at_us, end_of(old));
        while let Some(hit) = hits.next_if(|hit| hit.at_us < start) {
            log.hit(hit);
        }
        let from = ended_before.max(start - LEAD_US);
        while let Some(event) = buffs.next_if(|event| buff_time(event) < from) {
            log.buff(event);
        }

        let mut events: Vec<(i64, Event)> = Vec::new();
        for entry in &old.entries {
            if let What::Interface { shown } = entry.what {
                events.push((entry.at_us, Event::Interface(shown)));
            }
        }
        events.extend(
            reading
                .skills
                .iter()
                .filter(|(_, skill)| skill.at_us >= from && skill.at_us < end)
                .map(|(part, skill)| (skill.at_us, Event::Skill(*part, skill))),
        );
        while let Some(hit) = hits.next_if(|hit| hit.at_us < end) {
            events.push((hit.at_us, Event::Hit(hit)));
        }
        while let Some(event) = buffs.next_if(|event| buff_time(event) < end) {
            events.push((buff_time(event), Event::Buff(event)));
        }
        events.sort_by_key(|&(at_us, _)| at_us);

        let place = reading
            .places
            .iter()
            .rev()
            .find(|(since, _)| *since <= start)
            .map(|(_, place)| place.clone());
        let mut fight = Fight {
            started_at_us: start,
            started_by: FightStart::StateCall,
            ended_at_us: None,
            ended_by: None,
            hit_reports: 0,
            first_hit_us: None,
            last_hit_us: None,
        };
        log.interface(start, !hidden_at_start(old));
        log.fight_started(&fight, place);
        for (at_us, event) in events {
            match event {
                Event::Skill(part, skill) => log.skill(part, skill),
                Event::Hit(hit) => log.hit(hit),
                Event::Buff(event) => log.buff(event),
                Event::Interface(shown) => log.interface(at_us, shown),
            }
        }
        fight.ended_at_us = Some(end);
        log.fight_ended(&fight);
        // Answers that came after the end, unless the next fight was on.
        let next = fights
            .get(index + 1)
            .map_or(i64::MAX, |next| next.started_at_us);
        while let Some(hit) = hits.next_if(|hit| hit.at_us <= end + TAIL_US && hit.at_us < next) {
            log.hit(hit);
        }
        // A buff that ended just after the fight: its record says so.
        while let Some(event) =
            buffs.next_if(|event| buff_time(event) <= end + TAIL_US && buff_time(event) < next)
        {
            log.buff(event);
        }
        ended_before = end;
        records.extend(log.newest());
    }
    records
}

fn count(fight: &FightLog, kind: fn(&What) -> bool) -> usize {
    fight
        .entries
        .iter()
        .filter(|entry| kind(&entry.what))
        .count()
}

/// What a stored hit knows that a new reading of it may not: read by the
/// decoders of the time, which could know what the current ones do not.
struct Known {
    critical: Option<bool>,
    element: Option<u32>,
    break_bar: Option<BreakBar>,
    effect: Option<String>,
    ability: Option<String>,
    dealt_by: Option<String>,
}

impl Known {
    fn of(what: &What) -> Option<Self> {
        match what {
            What::Hit {
                critical,
                element,
                break_bar,
                effect,
                ability,
                dealt_by,
                ..
            } => Some(Self {
                critical: *critical,
                element: *element,
                break_bar: *break_bar,
                effect: effect.clone(),
                ability: ability.clone(),
                dealt_by: dealt_by.clone(),
            }),
            _ => None,
        }
    }

    /// The first kind of data the hit has, as a reason names it; `None`
    /// when it has none.
    fn kind(&self) -> Option<&'static str> {
        [
            (self.critical.is_some(), "Critical"),
            (self.break_bar.is_some(), "Break bar"),
            (self.element.is_some(), "element"),
            (self.effect.is_some(), "effect"),
        ]
        .into_iter()
        .find_map(|(has, kind)| has.then_some(kind))
    }
}

/// Give the hits of `new` the Critical, Break bar, element and effect data
/// that the same hits of `old` have and the new reading did not give. A hit
/// is the same when it was reported at the same time with the same damage:
/// names can change between readings. Returns how many hits took something,
/// or the reason the reading is turned down: a stored hit with such data
/// that the new reading has no hit for.
fn keep_known(old: &FightLog, new: &mut FightLog) -> Result<u32, String> {
    let mut stored: HashMap<(i64, i64), Vec<Known>> = HashMap::new();
    for entry in &old.entries {
        if let What::Hit { damage, .. } = &entry.what {
            if let Some(known) = Known::of(&entry.what) {
                stored
                    .entry((entry.at_us, *damage))
                    .or_default()
                    .push(known);
            }
        }
    }
    // What a hit took from the Break bar goes to the last hit of its answer.
    // A reading that gives the same loss to another hit must not get it
    // twice: a bar the new reading already has is not restored.
    let bars: Vec<BreakBar> = new
        .entries
        .iter()
        .filter_map(|entry| match &entry.what {
            What::Hit { break_bar, .. } => *break_bar,
            _ => None,
        })
        .collect();
    let same_loss = |bar: &BreakBar| {
        bars.iter().any(|known| {
            known.left == bar.left && known.max == bar.max && known.emptied == bar.emptied
        })
    };
    let mut kept = 0;
    for entry in &mut new.entries {
        let What::Hit {
            damage,
            critical,
            element,
            break_bar,
            effect,
            ability,
            dealt_by,
            ..
        } = &mut entry.what
        else {
            continue;
        };
        let Some(same) = stored
            .get_mut(&(entry.at_us, *damage))
            .filter(|known| !known.is_empty())
            .map(|known| known.remove(0))
        else {
            continue;
        };
        let mut took = false;
        if critical.is_none() && same.critical.is_some() {
            *critical = same.critical;
            took = true;
        }
        if element.is_none() && same.element.is_some() {
            *element = same.element;
            took = true;
        }
        if break_bar.is_none() && same.break_bar.is_some_and(|bar| !same_loss(&bar)) {
            *break_bar = same.break_bar;
            took = true;
        }
        // The ability is the effect's, and the damage is called by the
        // effect before the section: both go with it.
        if effect.is_none() && same.effect.is_some() {
            *effect = same.effect;
            *ability = same.ability.or_else(|| ability.take());
            *dealt_by = same.dealt_by.or_else(|| dealt_by.take());
            took = true;
        }
        kept += u32::from(took);
    }
    // A stored hit that no hit of the new reading answers to would lose
    // its data with the record.
    let mut unmatched: Vec<(i64, &'static str)> = stored
        .iter()
        .flat_map(|((at_us, _), known)| {
            known
                .iter()
                .filter_map(|known| Some((*at_us, known.kind()?)))
        })
        .collect();
    unmatched.sort_unstable();
    match unmatched.first() {
        Some((at_us, kind)) => Err(format!(
            "the capture now gives no hit for the stored one at {:.3} s with {kind} data",
            (at_us - old.started_at_us) as f64 / 1e6
        )),
        None => Ok(kept),
    }
}

/// Complete a new reading of a fight with what only the live run knows.
///
/// A reading that finds fewer hits than are stored, or no skill call where
/// some are, is turned down: the decoders follow the current game version,
/// and a capture of an older one may no longer be read in full. For the
/// same reason the Critical, Break bar, element and effect data of a stored
/// hit stay when the new reading of that hit lacks them, and a reading with
/// no hit for a stored one that has such data is turned down
/// ([`keep_known`]). Returns the record and how many hits kept stored data.
fn merge(old: &FightLog, mut new: FightLog) -> Result<(FightLog, u32), String> {
    let is_hit = |what: &What| matches!(what, What::Hit { .. });
    let is_skill = |what: &What| matches!(what, What::Skill { .. });
    let (had, found) = (count(old, is_hit), count(&new, is_hit));
    if found < had {
        return Err(format!(
            "the capture now gives {found} hits where {had} are stored"
        ));
    }
    if count(old, is_skill) > 0 && count(&new, is_skill) == 0 {
        return Err("the capture now gives no skill calls where some are stored".to_owned());
    }
    let is_buff = |what: &What| matches!(what, What::Buff { .. });
    if count(old, is_buff) > 0 && count(&new, is_buff) == 0 {
        return Err("the capture now gives no buffs where some are stored".to_owned());
    }
    let kept = keep_known(old, &mut new)?;
    for entry in &old.entries {
        if let What::Input { .. } = entry.what {
            new.insert(entry.clone());
        }
    }
    new.index = old.index;
    new.ended_at_us = old.ended_at_us;
    new.place = new.place.or_else(|| old.place.clone());
    new.video.clone_from(&old.video);
    Ok((new, kept))
}

/// Read stored fights again from their captures: the one named, or all.
pub(crate) fn reread(
    store: &Store,
    names: &Names,
    only: Option<i64>,
) -> Result<RereadReport, EngineError> {
    struct Old {
        id: i64,
        fight: FightLog,
    }
    let ids: Vec<i64> = match only {
        Some(id) => vec![id],
        None => store.fights(usize::MAX)?.iter().map(|row| row.id).collect(),
    };
    let mut report = RereadReport::default();
    let mut by_session: HashMap<i64, Vec<Old>> = HashMap::new();

    for id in ids {
        let (row, entries) = store.fight(id)?.ok_or(EngineError::UnknownFight(id))?;
        let started_at_us = row.started_at_us;
        let session = match row.session_id {
            Some(session) => Some(session),
            None => store.session_at(started_at_us)?,
        };
        let old = record(&row.summary, &entries)
            .map_err(|error| format!("its record could not be read: {}", unreadable(&error)));
        match (session, old) {
            (Some(session), Ok(fight)) => {
                by_session
                    .entry(session)
                    .or_default()
                    .push(Old { id, fight });
            }
            (None, _) => report.failed.push(NotReread {
                id,
                started_at_us,
                reason: "the capture it was seen in is not known".to_owned(),
            }),
            (_, Err(reason)) => report.failed.push(NotReread {
                id,
                started_at_us,
                reason,
            }),
        }
    }

    for (session, mut olds) in by_session {
        olds.sort_by_key(|old| old.fight.started_at_us);
        let reading = match store.session(session)? {
            Some(row) => read_capture(Path::new(&row.pcap_path))
                .map_err(|error| format!("its capture could not be read: {error}")),
            None => Err("the capture it was seen in is not known".to_owned()),
        };
        let results: Vec<Result<(FightLog, u32), String>> = match &reading {
            Err(reason) => olds.iter().map(|_| Err(reason.clone())).collect(),
            Ok(reading) => {
                let fights: Vec<&FightLog> = olds.iter().map(|old| &old.fight).collect();
                replay(names, reading, &fights)
                    .into_iter()
                    .zip(&fights)
                    .map(|(new, old)| {
                        if reading.first_us > old.started_at_us
                            || reading.last_us < old.started_at_us
                        {
                            return Err("its capture does not hold the fight".to_owned());
                        }
                        merge(old, new)
                    })
                    .collect()
            }
        };
        for (old, result) in olds.iter().zip(results) {
            let started_at_us = old.fight.started_at_us;
            match result {
                Ok((new, kept)) => {
                    let (summary, entries) = texts(&new).map_err(json_error)?;
                    store.replace_fight(old.id, session, &summary, &entries, clock::now_us())?;
                    report.read.push(Reread {
                        id: old.id,
                        started_at_us,
                        hits_before: old.fight.hits,
                        hits_after: new.hits,
                        damage_before: old.fight.damage,
                        damage_after: new.damage,
                        kept,
                    });
                }
                Err(reason) => report.failed.push(NotReread {
                    id: old.id,
                    started_at_us,
                    reason,
                }),
            }
        }
    }
    report.read.sort_by_key(|fight| fight.started_at_us);
    report.failed.sort_by_key(|fight| fight.started_at_us);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddrV4};

    use nte_capture::packet::build_udp_ipv4;
    use nte_capture::pcap::PcapWriter;
    use nte_protocol::abilities::synth_ability_list;
    use nte_protocol::buffs::{synth_effect_block, SynthItem};
    use nte_protocol::hits::{
        synth_answer, synth_report, Change, Claim, HitAnswer, HitRecord, HitReport, Unit,
        HEALTH_KEY,
    };
    use nte_protocol::skills::{synth_skill_use, START_CALL};
    use nte_protocol::unreal::{
        synth_call_block, synth_exports_packet, synth_packet, synth_part_call_block, SynthBunch,
    };

    use super::*;
    use crate::engine::{Engine, EngineConfig, DEFAULT_KEEP_DAYS};

    const SECOND: i64 = 1_000_000;
    /// 2026-12-27 12:00:00 UTC.
    const NOON: i64 = 1_798_372_800 * SECOND;
    /// Zankou's held attack, "Flickering Shadow" in his kit.
    const BRANCH: u32 = 5253;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("nte-fights-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("recordings")).unwrap();
            Self(path)
        }

        fn engine(&self) -> Engine {
            Engine::new(EngineConfig::new(self.0.clone())).unwrap()
        }

        /// The database the engine uses, opened beside it.
        fn store(&self) -> Store {
            Store::open(&self.0.join("companion.sqlite")).unwrap()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A capture file of a made-up session.
    struct Capture {
        frames: Vec<(i64, Vec<u8>)>,
        counts: [u16; 2],
        request: u32,
    }

    impl Capture {
        fn new() -> Self {
            Self {
                frames: Vec::new(),
                counts: [0; 2],
                request: 0,
            }
        }

        fn send(&mut self, at_us: i64, sender: Sender, channel: u32, block: (Vec<u8>, usize)) {
            self.send_with(at_us, sender, channel, block, false);
        }

        fn send_with(
            &mut self,
            at_us: i64,
            sender: Sender,
            channel: u32,
            block: (Vec<u8>, usize),
            exports: bool,
        ) {
            let client = SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 50), 51_000);
            let server = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 10), 30_000);
            let end = usize::from(sender == Sender::Server);
            self.counts[end] += 1;
            let bunch = SynthBunch {
                channel,
                reliable: Some(self.counts[end]),
                data: block.0,
                data_bits: block.1,
                ..SynthBunch::default()
            };
            let payload = if exports {
                synth_exports_packet(sender, self.counts[end], 0, &[bunch])
            } else {
                synth_packet(sender, self.counts[end], 0, &[bunch])
            };
            let frame = if sender == Sender::Client {
                build_udp_ipv4(client, server, &payload)
            } else {
                build_udp_ipv4(server, client, &payload)
            };
            self.frames.push((at_us, frame));
        }

        fn skill(&mut self, at_us: i64, section: &str) {
            let (arguments, bits) = synth_skill_use(9_000, Some(section));
            let block = synth_part_call_block(409, 100, &[(START_CALL, &arguments, bits)]);
            self.send(at_us, Sender::Client, 9, block);
        }

        /// The server names the class of a buff: its default object is
        /// [`BUFF_CLASS`].
        fn buff_class(&mut self, at_us: i64) {
            let block = synth_ability_list(&[(
                BUFF_CLASS - 1,
                BUFF_CLASS,
                "/Game/Blueprints/Buffs/Buff_Fork_DemonBlade_CritDmgUp",
                0,
            )]);
            self.send_with(at_us, Sender::Server, 9, block, true);
        }

        /// The server changes the list of buffs on Zankou's part.
        fn buffs(&mut self, at_us: i64, key: i32, deleted: &[i32], items: &[SynthItem]) {
            let block = synth_effect_block(409, key, key - 1, deleted, items);
            self.send(at_us, Sender::Server, 9, block);
        }

        /// A capture is written in the order of time, however the frames
        /// were added.
        fn sort(&mut self) {
            self.frames.sort_by_key(|(at_us, _)| *at_us);
        }

        /// Zankou hits a monster, reported at `at_us` and answered 50 ms
        /// later. The report names the effect, and has no calculation.
        fn hit(&mut self, at_us: i64, member: i32, damage: i32, effect: u32, defeated: bool) {
            self.hit_with(at_us, member, damage, Some(effect), defeated, None);
        }

        /// A hit whose report says what the test wants: the effect or none,
        /// and a calculation with its critical factor and element, or none.
        fn hit_with(
            &mut self,
            at_us: i64,
            member: i32,
            damage: i32,
            effect: Option<u32>,
            defeated: bool,
            calculation: Option<(f32, u32)>,
        ) {
            self.request += 1;
            let (report, bits) = synth_report(&HitReport {
                request: self.request,
                effects: effect.into_iter().collect(),
                claims: vec![Claim {
                    damage: damage as f32,
                    health_before: 9_000.0,
                    max_health: 9_000.0,
                    critical_factor: calculation.map(|(factor, _)| factor),
                    element: calculation.map(|(_, element)| element),
                }],
            });
            let block = synth_call_block(256, &[(101, &report, bits)]);
            self.send(at_us, Sender::Client, 3, block);
            let (answer, bits) = synth_answer(&HitAnswer {
                request: self.request,
                attacker: Unit::Character {
                    id: "1036".to_owned(),
                },
                hits: vec![HitRecord {
                    target: Unit::Entity {
                        id: [7, 8, 9, 10],
                        group: 0,
                        member,
                        extra: 0,
                    },
                    health_left: if defeated { 1.0 } else { 500.0 },
                    state: u32::from(defeated),
                    flag: 1,
                    changes: vec![Change {
                        key: HEALTH_KEY,
                        value: -damage,
                    }],
                }],
                effects: Vec::new(),
                server_seconds: 100.0,
                tail_flags: 0,
                tail_name: None,
            });
            let block = synth_call_block(256, &[(150, &answer, bits)]);
            self.send(at_us + 50_000, Sender::Server, 3, block);
        }

        fn write(&self, path: &Path) {
            let mut writer = PcapWriter::new(fs::File::create(path).unwrap()).unwrap();
            for (at_us, frame) in &self.frames {
                writer.write_packet(*at_us, frame).unwrap();
            }
            writer.flush().unwrap();
        }
    }

    /// The session of the tests: a hit outside fights, a fight from
    /// 10 s to 14 s with two enemies, then one from 20 s to 21 s.
    fn session() -> Capture {
        let mut capture = Capture::new();
        capture.hit(NOON + 2 * SECOND, 5, 40, BRANCH, false);
        capture.skill(NOON + 9 * SECOND, "Branch1");
        capture.hit(NOON + 10 * SECOND, 1, 2_000, BRANCH, false);
        capture.hit(NOON + 11 * SECOND, 2, 700, BRANCH, true);
        capture.hit(NOON + 13 * SECOND, 1, 3_000, BRANCH, false);
        // Answered after the fight's end.
        capture.hit(NOON + 14 * SECOND - 10_000, 1, 500, BRANCH, true);
        capture.skill(NOON + 20 * SECOND, "Melee1");
        capture.hit(NOON + 20 * SECOND, 1, 9, BRANCH, false);
        capture
    }

    /// The id of the default object of the buff class [`session_with_a_buff`]
    /// names.
    const BUFF_CLASS: u32 = 1_300;

    /// [`session`], with a buff put on Zankou 5 s in, stacked once more
    /// during the first fight and removed before its end.
    fn session_with_a_buff() -> Capture {
        let mut capture = session();
        capture.buff_class(NOON + SECOND);
        capture.buffs(
            NOON + 5 * SECOND,
            10,
            &[],
            &[SynthItem {
                id: 51,
                class: Some(BUFF_CLASS),
                duration: Some(15.0),
                stacks: Some(1),
                context_bits: 90,
                ..SynthItem::default()
            }],
        );
        capture.buffs(
            NOON + 11 * SECOND,
            11,
            &[],
            &[SynthItem {
                id: 51,
                stacks: Some(2),
                ..SynthItem::default()
            }],
        );
        capture.buffs(NOON + 12 * SECOND, 12, &[51], &[]);
        capture.sort();
        capture
    }

    /// What a build that knew less wrote about the first fight.
    fn old_log() -> Value {
        serde_json::json!({
            "index": 4,
            "startedAtUs": NOON + 10 * SECOND,
            "endedAtUs": NOON + 14 * SECOND,
            "place": { "kind": "openWorld" },
            "hits": 2,
            "damage": 5_000,
            "dealt": [{ "name": "Zankou", "damage": 5_000, "hits": 2 }],
            "pausedUs": 1_500_000,
            "pausedSinceUs": null,
            "entries": [
                { "atUs": NOON + 9 * SECOND - 60_000, "kind": "input", "key": "LMB",
                  "action": "Basic attack", "heldUs": 600_000 },
                { "atUs": NOON + 9 * SECOND, "kind": "skill", "part": 9_000,
                  "character": null, "section": "Branch1", "animation": 100 },
                { "atUs": NOON + 10 * SECOND, "kind": "hit", "attacker": "Zankou",
                  "target": "enemy 1", "damage": 2_000, "after": "Branch1",
                  "defeated": false, "byPlayer": true },
                { "atUs": NOON + 10 * SECOND + 500_000, "kind": "interface", "shown": true },
                { "atUs": NOON + 12 * SECOND, "kind": "interface", "shown": false },
                { "atUs": NOON + 13 * SECOND, "kind": "interface", "shown": true },
                { "atUs": NOON + 13 * SECOND, "kind": "hit", "attacker": "Zankou",
                  "target": "enemy 1", "damage": 3_000, "after": "Branch1",
                  "defeated": false, "byPlayer": true }
            ],
            "dropped": 0
        })
    }

    fn write_log(directory: &TempDir, name: &str, log: &Value) {
        fs::write(
            directory.0.join("recordings").join(name),
            serde_json::to_vec_pretty(log).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn logs_of_older_builds_are_taken_in_once() {
        let directory = TempDir::new("import");
        write_log(&directory, "fight-20261227-120010.log.json", &old_log());
        write_log(&directory, "fight-broken.log.json", &Value::Null);
        write_log(&directory, "notes.log.json", &old_log());
        let video = directory
            .0
            .join("recordings")
            .join("fight-20261227-120010.mkv");
        fs::write(&video, b"video").unwrap();

        let engine = directory.engine();
        let list = engine.fights(10, None).unwrap().unwrap();
        assert_eq!((list.total, list.fights.len()), (1, 1));
        let one = &list.fights[0];
        assert_eq!((one.session_id, one.reread_at_us), (None, None));
        assert_eq!(one.fight.damage, 5_000);
        assert_eq!(one.fight.enemies[0].name, "enemy 1");
        // Its rate counts from the first hit to the last, which old logs do
        // not say.
        assert_eq!(one.fight.first_hit_us, Some(NOON + 10 * SECOND));
        assert_eq!(one.fight.paused_before_hit_us, 0);
        assert_eq!(one.fight.last_hit_us, Some(NOON + 13 * SECOND));
        assert_eq!(one.fight.paused_after_hit_us, 0);
        // Nothing changed: nothing to send again.
        assert_eq!(engine.fights(10, Some(&list.revision)).unwrap(), None);

        let detail = engine.fight(one.id).unwrap();
        assert_eq!(detail.entries.len(), 7);
        let entries = serde_json::to_value(&detail.entries).unwrap();
        assert_eq!(entries[1]["abilityId"], 100);
        // The section stands in for the name the old log lacks.
        assert_eq!(entries[2]["dealtBy"], "Branch1");
        assert!(detail.video_exists);
        assert_eq!(engine.fight_video(one.id).unwrap(), Some(video.clone()));
        fs::remove_file(&video).unwrap();
        assert_eq!(engine.fight_video(one.id).unwrap(), None);
        assert!(matches!(
            engine.fight(99),
            Err(EngineError::UnknownFight(99))
        ));

        // The next start of the app finds the same file and adds nothing.
        drop(engine);
        let again = directory.engine().fights(10, None).unwrap().unwrap();
        assert_eq!(again, list);
    }

    #[test]
    fn the_rate_of_an_old_log_runs_from_its_first_hit_to_its_last() {
        let bounds = |change: fn(&mut Value)| {
            let mut log = old_log();
            change(&mut log);
            rate_bounds(&serde_json::from_value(log).unwrap()).map(|bounds| RateBounds {
                first_hit_us: bounds.first_hit_us - NOON,
                last_hit_us: bounds.last_hit_us.map(|at_us| at_us - NOON),
                ..bounds
            })
        };
        // Two hits, hidden from the start to 10.5 s and from 12 to 13 s.
        assert_eq!(
            bounds(|_| {}),
            Some(RateBounds {
                first_hit_us: 10 * SECOND,
                paused_before_hit_us: 0,
                last_hit_us: Some(13 * SECOND),
                paused_after_hit_us: 0,
            })
        );
        // The one hit comes after two hides: one from the start on, one
        // still going. The hide of 12 to 14 s is then after it as well.
        let late = bounds(|log| {
            log["entries"][2]["byPlayer"] = false.into();
            log["entries"][5]["atUs"] = (NOON + 14 * SECOND).into();
        });
        assert_eq!(
            late,
            Some(RateBounds {
                first_hit_us: 13 * SECOND,
                paused_before_hit_us: 1_500_000,
                last_hit_us: Some(13 * SECOND),
                paused_after_hit_us: SECOND,
            })
        );
        assert_eq!(
            bounds(|log| log["entries"] = Vec::<Value>::new().into()),
            None
        );
        // The front of a very long fight is lost: the clock runs from the
        // fight's start. Its end is still read, since the end of the
        // timeline is whole.
        let cut = bounds(|log| log["dropped"] = 3.into());
        assert_eq!(
            cut,
            Some(RateBounds {
                first_hit_us: 10 * SECOND,
                paused_before_hit_us: 0,
                last_hit_us: Some(13 * SECOND),
                paused_after_hit_us: 0,
            })
        );
        // And the hides after the last hit with it: moved to 11 s, the hide
        // of 12 to 13 s comes after it.
        let cut_early = bounds(|log| {
            log["dropped"] = 3.into();
            log["entries"][6]["atUs"] = (NOON + 11 * SECOND).into();
        });
        assert_eq!(
            cut_early.map(|bounds| (bounds.last_hit_us, bounds.paused_after_hit_us)),
            Some((Some(11 * SECOND), SECOND))
        );
    }

    #[test]
    fn stored_fights_get_the_end_of_their_rates_clock_once() {
        let directory = TempDir::new("complete");
        let store = directory.store();
        // Stored by a build that kept neither end of the clock, and by one
        // that kept the start only.
        let mut neither = old_log();
        let entries = neither["entries"].take();
        // The same hits, in a fight declared 5 s earlier.
        let mut start_only = neither.clone();
        start_only["startedAtUs"] = (NOON + 5 * SECOND).into();
        start_only["firstHitUs"] = (NOON + 6 * SECOND).into();
        start_only["pausedBeforeHitUs"] = 700_000.into();
        for summary in [&neither, &start_only] {
            assert!(store
                .add_fight(
                    &NewFight {
                        started_at_us: summary["startedAtUs"].as_i64().unwrap(),
                        ended_at_us: summary["endedAtUs"].as_i64(),
                        session_id: None,
                        summary: summary.to_string(),
                        entries: entries.to_string(),
                    },
                    1,
                )
                .unwrap());
        }
        drop(store);

        let engine = directory.engine();
        let list = engine.fights(10, None).unwrap().unwrap();
        let (neither, start_only) = (&list.fights[0].fight, &list.fights[1].fight);
        assert_eq!(neither.first_hit_us, Some(NOON + 10 * SECOND));
        assert_eq!(neither.last_hit_us, Some(NOON + 13 * SECOND));
        assert_eq!(neither.paused_after_hit_us, 0);
        // A start that was kept is not worked out again.
        assert_eq!(start_only.first_hit_us, Some(NOON + 6 * SECOND));
        assert_eq!(start_only.paused_before_hit_us, 700_000);
        assert_eq!(start_only.last_hit_us, Some(NOON + 13 * SECOND));
        // The rest of the summary is as it was stored.
        assert_eq!((neither.damage, neither.paused_us), (5_000, 1_500_000));
        // Nothing was read again from a capture.
        assert_eq!(list.fights[0].reread_at_us, None);

        // The next start finds the field and changes nothing.
        drop(engine);
        assert_eq!(
            directory.engine().fights(10, Some(&list.revision)).unwrap(),
            None
        );
    }

    #[test]
    fn a_fight_whose_timeline_cannot_be_read_keeps_its_old_rate() {
        let directory = TempDir::new("complete-bad");
        let mut summary = old_log();
        summary.as_object_mut().unwrap().remove("entries");
        summary["startedAtUs"] = (NOON + 86_400 * SECOND).into();
        let [first, bad, last] =
            with_a_bad_one(&directory, &summary.to_string(), r#"[{"kind":"dance"}]"#);
        let engine = directory.engine();
        let list = engine.fights(10, None).unwrap().unwrap();
        assert_eq!((list.fights.len(), list.unreadable), (3, 0));
        // The others got the end of their clock; this one is as it was.
        let fight = |id| list.fights.iter().find(|fight| fight.id == id).unwrap();
        assert_eq!(fight(first).fight.last_hit_us, Some(NOON + 13 * SECOND));
        // Its hits come before its start, two days later: counted from it.
        assert_eq!(
            fight(last).fight.last_hit_us,
            Some(NOON + 2 * 86_400 * SECOND)
        );
        assert_eq!(fight(bad).fight.last_hit_us, None);
        let (row, entries) = directory.store().fight(bad).unwrap().unwrap();
        assert_eq!(row.summary, summary.to_string());
        assert_eq!(entries, r#"[{"kind":"dance"}]"#);
    }

    #[test]
    fn old_videos_are_deleted_except_a_locked_fights() {
        let directory = TempDir::new("clean");
        let recordings = directory.0.join("recordings");
        write_log(&directory, "fight-20261227-120010.log.json", &old_log());
        let now = SystemTime::now();
        let aged = |name: &str, old: u32| {
            let path = recordings.join(name);
            fs::write(&path, b"video").unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(now - days(old)).unwrap();
            path
        };
        let of_the_fight = aged("fight-20261227-120010.mkv", 30);
        let old = aged("fight-20261101-080000.mkv", 8);
        let recent = aged("fight-20261227-130000.mkv", 6);
        let not_ours = aged("holiday.mkv", 30);
        // Its small copy shares the lock, and an old one without a lock goes.
        let copy = aged("fight-20261227-120010-small.mp4", 30);
        let old_copy = aged("fight-20261101-080000-small.mp4", 8);

        let engine = directory.engine();
        assert_eq!(engine.video_keep_days(), Some(DEFAULT_KEEP_DAYS));
        assert_eq!(engine.recorder_status().videos, 5);
        assert_eq!(engine.recorder_status().video_bytes, 25);
        let id = engine.fights(10, None).unwrap().unwrap().fights[0].id;
        // Unlocked, its video has a last day.
        let detail = engine.fight(id).unwrap();
        assert!(!detail.stored.locked && detail.video_kept_until_us.is_some());
        let detail = engine.set_fight_locked(id, true).unwrap();
        assert!(detail.stored.locked && detail.video_kept_until_us.is_none());
        assert!(engine.fights(10, None).unwrap().unwrap().fights[0].locked);

        let clean = || clean_videos(&directory.store(), &recordings, 7, now).unwrap();
        assert_eq!(
            clean(),
            Cleaned {
                videos: 2,
                bytes: 10
            }
        );
        assert!(of_the_fight.is_file() && recent.is_file() && not_ours.is_file());
        assert!(copy.is_file());
        assert!(!old.is_file() && !old_copy.is_file());
        assert_eq!(clean(), Cleaned::default());

        // Kept for good: nothing has a last day, and nothing is deleted.
        engine.set_video_keep_days(None).unwrap();
        engine.set_fight_locked(id, false).unwrap();
        assert_eq!(engine.video_keep_days(), None);
        assert_eq!(engine.fight(id).unwrap().video_kept_until_us, None);
        assert_eq!(engine.clean_videos().unwrap(), Cleaned::default());
        assert!(of_the_fight.is_file());

        // Unlocked and with a limit again, its turn comes. The fight stays.
        engine.set_video_keep_days(Some(3)).unwrap();
        assert_eq!(engine.video_keep_days(), Some(3));
        assert_eq!(engine.clean_videos().unwrap().videos, 3);
        assert!(!of_the_fight.is_file() && !recent.is_file() && not_ours.is_file());
        assert!(!copy.is_file());
        assert!(!engine.fight(id).unwrap().video_exists);
        assert!(matches!(
            engine.set_fight_locked(99, true),
            Err(EngineError::UnknownFight(99))
        ));
    }

    /// Three fights a day apart, the middle one's texts as given; their ids.
    fn with_a_bad_one(directory: &TempDir, summary: &str, entries: &str) -> [i64; 3] {
        let store = directory.store();
        let session = store.create_session(NOON, "gone.pcap").unwrap();
        for day in 0..3 {
            let mut log = old_log();
            let started_at_us = NOON + day * 86_400 * SECOND;
            log["startedAtUs"] = started_at_us.into();
            log["video"] = format!("fight-day{day}.mp4").into();
            let mut texts = texts(&serde_json::from_value(log).unwrap()).unwrap();
            if day == 1 {
                texts = (summary.to_owned(), entries.to_owned());
            }
            let fight = NewFight {
                started_at_us,
                ended_at_us: None,
                session_id: Some(session),
                summary: texts.0,
                entries: texts.1,
            };
            assert!(store.add_fight(&fight, day).unwrap());
        }
        let rows = store.fights(3).unwrap();
        [rows[2].id, rows[1].id, rows[0].id]
    }

    #[test]
    fn one_unreadable_fight_does_not_hide_the_others() {
        let directory = TempDir::new("unreadable");
        let bad_summary = r#"{"index":1,"startedAtUs":"secret name"}"#;
        let [first, bad, last] = with_a_bad_one(&directory, bad_summary, "[]");
        let engine = directory.engine();
        let list = engine.fights(10, None).unwrap().unwrap();
        let ids: Vec<_> = list.fights.iter().map(|fight| fight.id).collect();
        assert_eq!(ids, [last, first]);
        assert_eq!((list.total, list.unreadable), (3, 1));
        assert_eq!(list.unreadable_locked, 0);
        // It cannot be locked: nothing is changed when that is refused.
        assert!(engine.set_fight_locked(bad, true).is_err());
        assert!(!directory.store().fight(bad).unwrap().unwrap().0.locked);
        directory.store().set_fight_locked(bad, true, 9).unwrap();
        let list = engine.fights(10, None).unwrap().unwrap();
        assert_eq!((list.unreadable, list.unreadable_locked), (1, 1));
        // Only the fights looked at are counted.
        let list = engine.fights(1, None).unwrap().unwrap();
        assert_eq!((list.total, list.unreadable), (3, 0));

        assert!(engine.fight(first).is_ok());
        let error = engine.fight(bad).unwrap_err().to_string();
        assert!(
            error.starts_with(&format!("the record of fight {bad} cannot be read: ")),
            "{error}"
        );
        assert!(!error.contains("secret name"), "{error}");
        assert!(engine.fight_video(bad).is_err());

        // Reading all again names it, goes on, and leaves it as it was.
        let report = engine.reread_fights(None).unwrap();
        assert_eq!(report.failed.len(), 3);
        assert!(report.failed[1].reason.contains("its record could not"));
        assert!(!report.failed[1].reason.contains("secret name"));
        assert!(report.failed[2].reason.contains("its capture could not"));
        let (row, _) = directory.store().fight(bad).unwrap().unwrap();
        assert_eq!(row.summary, bad_summary);
    }

    #[test]
    fn a_fight_with_a_bad_timeline_is_listed_and_fails_alone() {
        let directory = TempDir::new("timeline");
        let mut log = old_log();
        log["startedAtUs"] = (NOON + 86_400 * SECOND).into();
        let (summary, _) = texts(&serde_json::from_value(log).unwrap()).unwrap();
        let [first, bad, last] = with_a_bad_one(&directory, &summary, r#"[{"kind":"dance"}]"#);
        let engine = directory.engine();
        let list = engine.fights(10, None).unwrap().unwrap();
        assert_eq!((list.fights.len(), list.unreadable), (3, 0));
        assert!(matches!(
            engine.fight(bad),
            Err(EngineError::UnreadableFight { id, .. }) if id == bad
        ));
        assert!(engine.fight(first).is_ok() && engine.fight(last).is_ok());
        engine.reread_fights(None).unwrap();
        let (_, entries) = directory.store().fight(bad).unwrap().unwrap();
        assert_eq!(entries, r#"[{"kind":"dance"}]"#);
    }

    #[test]
    fn a_damaged_locked_fight_never_costs_a_video() {
        let old_files = |directory: &TempDir, names: &[&str]| {
            for name in names {
                let path = directory.0.join("recordings").join(name);
                fs::write(&path, b"video").unwrap();
                let file = fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(SystemTime::now() - days(30)).unwrap();
            }
        };
        let left = |directory: &TempDir| {
            let mut names: Vec<_> = fight_videos(&directory.0.join("recordings"))
                .into_iter()
                .map(|(name, ..)| name)
                .collect();
            names.sort();
            names
        };
        let clean = |directory: &TempDir| {
            let recordings = directory.0.join("recordings");
            clean_videos(&directory.store(), &recordings, 7, SystemTime::now()).unwrap()
        };
        let all = ["fight-day0.mp4", "fight-day1.mp4", "fight-day2.mp4"];

        // Its video cannot be told: what no other fight names is kept.
        for (name, summary) in [
            ("cut", r#"{"index":1,"vid"#),
            ("nameless", "{}"),
            ("a path", r#"{"video":"C:\\x\\fight-day1.mp4"}"#),
        ] {
            let directory = TempDir::new(name);
            let [_, bad, _] = with_a_bad_one(&directory, summary, "[]");
            directory.store().set_fight_locked(bad, true, 9).unwrap();
            old_files(&directory, &all);
            assert_eq!(clean(&directory).videos, 2);
            assert_eq!(left(&directory), ["fight-day1.mp4"]);
        }

        // The name is still there: that one is kept, and an unnamed file goes.
        let directory = TempDir::new("named");
        let [_, bad, _] = with_a_bad_one(&directory, r#"{"video":"fight-day1.mp4"}"#, "[]");
        directory.store().set_fight_locked(bad, true, 9).unwrap();
        old_files(&directory, &all);
        old_files(&directory, &["fight-other.mp4"]);
        assert_eq!(clean(&directory).videos, 3);
        assert_eq!(left(&directory), ["fight-day1.mp4"]);

        // A fight that followed at once may share the video.
        let directory = TempDir::new("shared");
        let [_, bad, _] = with_a_bad_one(&directory, "{", "[]");
        let store = directory.store();
        store.set_fight_locked(bad, true, 9).unwrap();
        let mut next = old_log();
        next["startedAtUs"] = (NOON + 86_430 * SECOND).into();
        next["video"] = "fight-day1.mp4".into();
        keep(&store, None, &serde_json::from_value(next).unwrap()).unwrap();
        old_files(&directory, &all);
        assert_eq!(clean(&directory).videos, 2);
        assert_eq!(left(&directory), ["fight-day1.mp4"]);
    }

    /// Numbers JSON cannot hold were stored as `null` by older builds.
    #[test]
    fn a_break_value_json_cannot_hold_does_not_close_the_fight() {
        let read = |bar: &str| {
            let hit = format!(
                r#"{{"atUs":1,"kind":"hit","attacker":"a","target":"b","damage":1,
                    "defeated":false,"byPlayer":true,"breakBar":{bar}}}"#
            );
            serde_json::from_str::<Entry>(&hit).map(|entry| match entry.what {
                What::Hit { break_bar, .. } => break_bar,
                _ => unreachable!(),
            })
        };
        let lost = r#"{"taken":null,"hits":1,"left":null,"max":null,"emptied":false}"#;
        assert_eq!(read(lost).unwrap(), None);
        let kept = r#"{"taken":0.9,"hits":1,"left":3.1,"max":null,"emptied":false}"#;
        let kept = read(kept).unwrap().unwrap();
        assert_eq!((kept.taken, kept.left), (Some(0.9), 3.1));
        // Anything else that does not fit is still an error.
        assert!(read(r#"{"hits":1,"emptied":false}"#).is_err());
        assert!(read(r#"{"left":1,"hits":"x","emptied":false}"#).is_err());
    }

    #[test]
    fn why_a_record_cannot_be_read_leaves_its_text_out() {
        let why = |text: &str| unreadable(&serde_json::from_str::<EnemyTaken>(text).unwrap_err());
        assert_eq!(
            why(r#"{"name":"x"}"#),
            "missing field `damage` at line 1 column 12"
        );
        assert_eq!(
            why(r#"{"name":"x","damage":"Nitsa, expected: \"a\""}"#),
            "invalid type, expected i64 at line 1 column 45"
        );
        assert_eq!(
            why(r#"{"name":"x""#),
            "EOF while parsing an object at line 1 column 11"
        );
    }

    #[test]
    fn a_video_name_that_leaves_the_folder_is_not_followed() {
        let directory = TempDir::new("video");
        fs::write(directory.0.join("outside.mkv"), b"x").unwrap();
        fs::write(directory.0.join("recordings").join("tool.exe"), b"x").unwrap();
        let recordings = directory.0.join("recordings");
        let look = |name: &str| video_path(&recordings, Some(name));
        assert_eq!(look("../outside.mkv"), None);
        assert_eq!(
            look(&directory.0.join("outside.mkv").to_string_lossy()),
            None
        );
        assert_eq!(look("tool.exe"), None);
        assert_eq!(look("missing.mkv"), None);

        // A video is found in either format, the MP4 first.
        let recording = recordings.join("fight-1.mkv");
        fs::write(&recording, b"x").unwrap();
        assert_eq!(look("fight-1.mp4"), Some(recording.clone()));
        let finished = recordings.join("fight-1.mp4");
        fs::write(&finished, b"x").unwrap();
        assert_eq!(look("fight-1.mkv"), Some(finished.clone()));
        assert_eq!(look("fight-1.mp4"), Some(finished));
    }

    #[test]
    fn a_fight_read_again_keeps_what_only_the_live_run_knew() {
        let directory = TempDir::new("reread");
        let pcap = directory.0.join("session.pcap");
        session().write(&pcap);
        let store = directory.store();
        let capture = store.create_session(NOON, &pcap.to_string_lossy()).unwrap();
        write_log(&directory, "fight-20261227-120010.log.json", &old_log());

        let engine = directory.engine();
        let id = engine.fights(1, None).unwrap().unwrap().fights[0].id;
        let report = engine.reread_fights(Some(id)).unwrap();
        assert_eq!(report.failed, []);
        assert_eq!(
            (report.read[0].hits_before, report.read[0].hits_after),
            (2, 4)
        );
        assert_eq!(report.read[0].damage_after, 6_200);

        let detail = engine.fight(id).unwrap();
        let fight = &detail.stored.fight;
        assert_eq!(detail.stored.session_id, Some(capture));
        assert!(detail.stored.reread_at_us.is_some());
        // The place is the stored one: this capture says nothing about it.
        assert_eq!(fight.place, Some(Place::OpenWorld));
        assert_eq!(fight.index, 4);
        // The first half second hidden, and one more: as before.
        assert_eq!(fight.paused_us, 1_500_000);
        // The object hit before the fight took the first label of that
        // spawner, as it did live: the fight's enemy is the second.
        assert_eq!(fight.enemies[0].name, "00000007 2");
        assert!(fight.enemies[0].defeated);
        assert_eq!(fight.enemies[1].damage, 700);
        let entries = serde_json::to_value(&detail.entries).unwrap();
        let kinds: Vec<_> = entries
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["kind"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "input",
                "skill",
                "hit",
                "interface",
                "hit",
                "interface",
                "interface",
                "hit",
                "hit"
            ]
        );
        assert_eq!(entries[0]["heldUs"], 600_000);
        assert_eq!(entries[1]["character"], "Zankou");
        assert_eq!(entries[2]["dealtBy"], "Flickering Shadow");

        // Once more changes nothing but the time.
        let report = engine.reread_fights(None).unwrap();
        assert_eq!(report.read.len(), 1);
        assert_eq!(engine.fight(id).unwrap().entries, detail.entries);
    }

    #[test]
    fn a_fight_read_again_gets_the_buffs_on_during_it() {
        let directory = TempDir::new("reread-buffs");
        let pcap = directory.0.join("session.pcap");
        session_with_a_buff().write(&pcap);
        let store = directory.store();
        store.create_session(NOON, &pcap.to_string_lossy()).unwrap();
        write_log(&directory, "fight-20261227-120010.log.json", &old_log());

        let engine = directory.engine();
        let id = engine.fights(1, None).unwrap().unwrap().fights[0].id;
        let report = engine.reread_fights(Some(id)).unwrap();
        assert_eq!(report.failed, []);
        let detail = engine.fight(id).unwrap();
        let entries = serde_json::to_value(&detail.entries).unwrap();
        let kinds: Vec<_> = entries
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["kind"].as_str().unwrap())
            .collect();
        // The buff was on since before the fight: first, from its start.
        assert_eq!(kinds[..3], ["buff", "input", "skill"]);
        let buff = &entries[0];
        assert_eq!(buff["atUs"], NOON + 5 * SECOND);
        assert_eq!(buff["part"], 409);
        assert_eq!(buff["character"], "Zankou");
        assert_eq!(buff["class"], "Buff_Fork_DemonBlade_CritDmgUp");
        assert_eq!(buff["name"], "Ravenous Blade");
        assert_eq!(buff["durationUs"], 15 * SECOND);
        assert_eq!(buff["stacks"], 2);
        assert_eq!(buff["endedUs"], NOON + 12 * SECOND);
    }

    #[test]
    fn a_poorer_reading_leaves_the_record_alone() {
        let directory = TempDir::new("poorer");
        let store = directory.store();
        // The capture lost everything after the first hit of the fight.
        let pcap = directory.0.join("cut.pcap");
        let mut cut = session();
        cut.frames.retain(|(at_us, _)| *at_us < NOON + 11 * SECOND);
        cut.write(&pcap);
        store.create_session(NOON, &pcap.to_string_lossy()).unwrap();
        write_log(&directory, "fight-20261227-120010.log.json", &old_log());
        let mut elsewhere = old_log();
        elsewhere["startedAtUs"] = (NOON - 60 * SECOND).into();
        write_log(&directory, "fight-20261227-115900.log.json", &elsewhere);

        let engine = directory.engine();
        let before = engine.fights(10, None).unwrap().unwrap();
        let report = engine.reread_fights(None).unwrap();
        assert_eq!(report.read, []);
        let reasons: Vec<_> = report
            .failed
            .iter()
            .map(|fight| fight.reason.as_str())
            .collect();
        assert_eq!(
            reasons,
            [
                "the capture it was seen in is not known",
                "the capture now gives 1 hits where 2 are stored"
            ]
        );
        assert_eq!(engine.fights(10, None).unwrap().unwrap(), before);
        // The capture file is gone.
        fs::remove_file(&pcap).unwrap();
        let report = engine.reread_fights(None).unwrap();
        assert!(report.failed[1]
            .reason
            .starts_with("its capture could not be read"));
    }

    #[test]
    fn a_reading_without_the_stored_buffs_is_turned_down() {
        let mut old: FightLog = serde_json::from_value(old_log()).unwrap();
        let new: FightLog = serde_json::from_value(old_log()).unwrap();
        assert!(merge(&old, new.clone()).is_ok());
        old.insert(Entry {
            at_us: NOON + 11 * SECOND,
            what: What::Buff {
                part: 360_492,
                character: Some("Zankou".to_owned()),
                id: 51,
                class: Some("Buff_Fork_DemonBlade_CritDmgUp".to_owned()),
                name: Some("Ravenous Blade".to_owned()),
                desc: None,
                duration_us: Some(15 * SECOND),
                stacks: Some(1),
                refreshed_us: None,
                ended_us: None,
                gone_us: None,
            },
        });
        assert_eq!(
            merge(&old, new.clone()).unwrap_err(),
            "the capture now gives no buffs where some are stored"
        );
        let mut with_buff = new;
        let buff = old
            .entries
            .iter()
            .find(|entry| matches!(entry.what, What::Buff { .. }))
            .unwrap();
        with_buff.insert(buff.clone());
        assert_eq!(merge(&old, with_buff).err(), None);
    }

    /// The first fight as a build that read the calculations stored it: the
    /// two hits with their Critical, element, effect and Break bar data.
    fn rich_log() -> Value {
        let mut log = old_log();
        let bar = |left: f32, emptied: bool| {
            serde_json::json!({ "taken": 10.0, "hits": 1, "left": left, "max": 70.0,
                                "emptied": emptied })
        };
        let hits = [
            (2, true, 3, bar(60.0, false)),
            (6, false, 3, bar(0.0, true)),
        ];
        for (index, critical, element, bar) in hits {
            let entry = &mut log["entries"][index];
            entry["critical"] = critical.into();
            entry["element"] = element.into();
            entry["effect"] = "GE_Player_Zankou_Branch1_Damage".into();
            entry["ability"] = "GA_Zankou_Melee".into();
            entry["dealtBy"] = "Flickering Shadow".into();
            entry["breakBar"] = bar;
        }
        log
    }

    /// The hit entries of a stored fight, as JSON, oldest first.
    fn hit_entries(engine: &Engine, id: i64) -> Vec<Value> {
        let detail = engine.fight(id).unwrap();
        serde_json::to_value(&detail.entries)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["kind"] == "hit")
            .cloned()
            .collect()
    }

    #[test]
    fn a_break_bar_loss_the_reading_gives_another_hit_is_not_restored() {
        let bar = BreakBar {
            taken: Some(10.0),
            hits: 1,
            left: 60.0,
            max: Some(70.0),
            emptied: false,
        };
        let hit = |at_us: i64, damage: i64, break_bar: Option<BreakBar>| Entry {
            at_us,
            what: What::Hit {
                attacker: "Zankou".to_owned(),
                reported_by: None,
                target: "enemy 1".to_owned(),
                damage,
                effect: None,
                ability: None,
                element: None,
                dealt_by: None,
                after: None,
                defeated: false,
                by_player: true,
                critical: Some(true),
                break_bar,
            },
        };
        let log = |entries: Vec<Entry>| FightLog {
            index: 1,
            started_at_us: NOON,
            ended_at_us: Some(NOON + SECOND),
            place: None,
            hits: 2,
            damage: 300,
            dealt: Vec::new(),
            paused_us: 0,
            paused_since_us: None,
            video: None,
            first_hit_us: None,
            last_hit_us: None,
            paused_before_hit_us: 0,
            paused_after_hit_us: 0,
            hides: Vec::new(),
            entries,
            dropped: 0,
        };
        // Stored, the loss went to the first hit; the reading gives it to
        // the second.
        let old = log(vec![hit(NOON, 100, Some(bar)), hit(NOON + 1, 200, None)]);
        let mut new = log(vec![hit(NOON, 100, None), hit(NOON + 1, 200, Some(bar))]);
        assert_eq!(keep_known(&old, &mut new), Ok(0));
        let bars: Vec<Option<BreakBar>> = new
            .entries
            .iter()
            .map(|entry| match &entry.what {
                What::Hit { break_bar, .. } => *break_bar,
                _ => None,
            })
            .collect();
        assert_eq!(bars, [None, Some(bar)]);

        // Another loss, with other values, is restored.
        let other = BreakBar { left: 20.0, ..bar };
        let mut new = log(vec![hit(NOON, 100, None), hit(NOON + 1, 200, Some(other))]);
        assert_eq!(keep_known(&old, &mut new), Ok(1));
    }

    #[test]
    fn a_fight_read_again_never_loses_the_data_its_hits_have() {
        let directory = TempDir::new("keeps-data");
        let store = directory.store();
        // The capture, read by the decoders of today, gives the same hits
        // without a calculation, and the second one without its effect.
        let pcap = directory.0.join("session.pcap");
        let mut capture = Capture::new();
        capture.hit(NOON + 2 * SECOND, 5, 40, BRANCH, false);
        capture.skill(NOON + 9 * SECOND, "Branch1");
        capture.hit(NOON + 10 * SECOND, 1, 2_000, BRANCH, false);
        capture.hit(NOON + 11 * SECOND, 2, 700, BRANCH, true);
        capture.hit_with(NOON + 13 * SECOND, 1, 3_000, None, false, None);
        capture.write(&pcap);
        store.create_session(NOON, &pcap.to_string_lossy()).unwrap();
        write_log(&directory, "fight-20261227-120010.log.json", &rich_log());

        let engine = directory.engine();
        let id = engine.fights(1, None).unwrap().unwrap().fights[0].id;
        let report = engine.reread_fights(Some(id)).unwrap();
        assert_eq!(report.failed, []);
        assert_eq!(
            (report.read[0].hits_before, report.read[0].hits_after),
            (2, 3)
        );
        assert_eq!(report.read[0].kept, 2);

        let hits = hit_entries(&engine, id);
        assert_eq!(hits.len(), 3);
        let first = &hits[0];
        assert_eq!(first["damage"], 2_000);
        assert_eq!(first["critical"], true);
        assert_eq!(first["element"], 3);
        assert_eq!(first["effect"], "GE_Player_Zankou_Branch1_Damage");
        assert_eq!(first["breakBar"]["left"], 60.0);
        // The hit the capture does not know is the first reading's, without
        // its Critical or Break bar data.
        assert_eq!(hits[1]["damage"], 700);
        assert!(hits[1].get("critical").is_none());
        assert!(hits[1].get("breakBar").is_none());
        let third = &hits[2];
        assert_eq!(third["damage"], 3_000);
        assert_eq!(third["critical"], false);
        assert_eq!(third["element"], 3);
        assert_eq!(third["effect"], "GE_Player_Zankou_Branch1_Damage");
        assert_eq!(third["ability"], "GA_Zankou_Melee");
        assert_eq!(third["dealtBy"], "Flickering Shadow");
        assert_eq!(third["breakBar"]["emptied"], true);

        // Once more: the capture still gives less, the record stays the same.
        let report = engine.reread_fights(Some(id)).unwrap();
        assert_eq!(report.read[0].kept, 2);
        assert_eq!(hit_entries(&engine, id), hits);
    }

    #[test]
    fn reading_again_adds_the_data_a_record_lacks() {
        let directory = TempDir::new("adds-data");
        let store = directory.store();
        let pcap = directory.0.join("session.pcap");
        let mut capture = Capture::new();
        capture.skill(NOON + 9 * SECOND, "Branch1");
        capture.hit_with(
            NOON + 10 * SECOND,
            1,
            2_000,
            Some(BRANCH),
            false,
            Some((2.0, 3)),
        );
        capture.hit_with(
            NOON + 13 * SECOND,
            1,
            3_000,
            Some(BRANCH),
            false,
            Some((1.0, 3)),
        );
        capture.write(&pcap);
        store.create_session(NOON, &pcap.to_string_lossy()).unwrap();
        write_log(&directory, "fight-20261227-120010.log.json", &old_log());

        let engine = directory.engine();
        let id = engine.fights(1, None).unwrap().unwrap().fights[0].id;
        let report = engine.reread_fights(Some(id)).unwrap();
        assert_eq!(report.failed, []);
        assert_eq!(report.read[0].kept, 0);
        let hits = hit_entries(&engine, id);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            (&hits[0]["critical"], &hits[0]["element"]),
            (&true.into(), &3.into())
        );
        assert_eq!(
            (&hits[1]["critical"], &hits[1]["element"]),
            (&false.into(), &3.into())
        );
    }

    #[test]
    fn a_reading_with_no_hit_for_a_stored_one_with_data_is_turned_down() {
        let directory = TempDir::new("less-data");
        let store = directory.store();
        let pcap = directory.0.join("session.pcap");
        // The capture gives more hits than are stored, and one of the new
        // ones has a calculation: as many hits with Critical data as before.
        let mut capture = session();
        capture.hit_with(
            NOON + 12 * SECOND,
            1,
            800,
            Some(BRANCH),
            false,
            Some((2.0, 3)),
        );
        capture.write(&pcap);
        store.create_session(NOON, &pcap.to_string_lossy()).unwrap();
        // The stored second hit has other damage than the capture gives:
        // its Critical data cannot be carried over.
        let mut log = rich_log();
        log["entries"][6]["damage"] = 3_001.into();
        write_log(&directory, "fight-20261227-120010.log.json", &log);

        let engine = directory.engine();
        let before = engine.fights(1, None).unwrap().unwrap();
        let id = before.fights[0].id;
        let report = engine.reread_fights(Some(id)).unwrap();
        assert_eq!(report.read, []);
        assert_eq!(
            report.failed[0].reason,
            "the capture now gives no hit for the stored one at 3.000 s with Critical data"
        );
        assert_eq!(engine.fights(1, None).unwrap().unwrap(), before);
    }
}

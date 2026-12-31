//! The capture engine shared by the desktop app and the CLI.
//!
//! An [`Engine`] owns the database, an in-memory ring of recent packets and (at
//! most) one live capture thread. Front ends drive it with a handful of calls
//! and read state by polling, which keeps back-pressure trivial: a slow UI
//! simply reads less often and never blocks the capture thread.

mod auto;
mod break_bar;
pub mod buffs;
mod calls;
mod clock;
mod combat;
mod combat_log;
mod diagnostics;
mod drift;
mod effects;
mod engine;
mod fights;
#[cfg(windows)]
mod follow;
mod hits;
mod hud;
mod kits;
mod location;
mod model;
mod monsters;
mod names;
mod old_name;
mod overlay;
#[cfg_attr(not(windows), allow(dead_code))]
mod pending;
mod pull_cache;
mod pulls;
mod recorder;
mod ring;
pub mod sample;
mod share;
mod state;
mod stats;
#[cfg(windows)]
mod worker;

use std::path::PathBuf;

pub use auto::{AutoCaptureStatus, AutoState};
pub use break_bar::BreakBar;
pub use calls::{read_calls, CallGroup, CallKind, CallReport};
pub use clock::{date_time as utc_date_time, now_us};
pub use combat::{
    read_fights, CombatEvent, CombatStatus, CombatTracker, Fight, FightEnd, FightReport, FightStart,
};
pub use combat_log::{
    ActionView, CombatLog, CombatLogView, Dealt, Entry, FightLog, FightView, KeyView, TargetView,
    WatchedKey, What, HOLD_US, LEAD_US, VIEW_ACTIONS, VIEW_FIGHTS, WATCHED_KEYS,
};
pub use diagnostics::{diagnose, Diagnostics};
pub use drift::{
    game_data_version, read_drift, DriftReport, DriftTracker, Kind as DriftKind, KANTEI_VERSION,
};
pub use effects::{effect, label as effect_label, Effect};
pub use engine::{Engine, EngineConfig, EngineError, LiveOptions, PullReport, DEFAULT_KEEP_DAYS};
pub use fights::{
    enemies, Cleaned, EnemyTaken, FightDetail, FightList, FightSummary, NotReread, Reread,
    RereadReport, StoredFight,
};
pub use hits::{
    read_hits, skill_label, CharacterSkills, Hit, HitCounts, HitList, HitTracker, Owner, SkillRef,
    Unit, MAX_SKILL_AGE_US,
};
pub use hud::{chat_icon_area, chat_icon_shows, HudWatch};
pub use kits::{Kit, KitAbility, KitPart, KitRatio, KitTerm, Kits, Reaction};
pub use location::{instance_category, instance_name, Location, LocationTracker, Place};
pub use model::{
    FlowStat, Mode, PacketDetail, PacketSummary, PollResult, RateBucket, Stats, Status,
};
pub use monsters::{EnemyLabels, MonsterNames};
pub use names::{NameInfo, Names, RewardKind, NAMES_FILE};
pub use nte_capture::input;
pub use nte_capture::screen;
pub use nte_capture::window::{
    is_topmost, window_above, window_at, window_place, ScreenRect, WindowId, WindowPlace,
};
pub use nte_capture::{Direction, Transport};
pub use nte_protocol::scan::FoundString;
pub use nte_protocol::unreal::Sender;
pub use nte_store::SessionRow;
pub use old_name::take_over_old_data;
pub use overlay::OverlaySettings;
pub use pulls::{
    history_from_boards, read_pull_history, summarize, GameBoard, PullEntry, PullHistory,
    PullOrigin, PullRules, PullSummary, SRankPull, PULL_RULES,
};
pub use recorder::{find_ffmpeg, record_sample, RecorderStatus};
pub use share::{share_video, Shared};

/// Reverse-DNS identifier shared with the desktop bundle, so the CLI and the app
/// use the same data directory.
pub const APP_IDENTIFIER: &str = "dev.kantei.desktop";

/// Executable name of the game client (the launcher is a different process).
pub const DEFAULT_GAME_PROCESS: &str = "HTGame.exe";

/// Names another data directory when set.
const DATA_DIR_VARIABLE: &str = "KANTEI_DATA_DIR";

/// Where captures and the database live unless overridden:
/// `%APPDATA%\dev.kantei.desktop` on Windows, or the folder of the app's old
/// name until [`take_over_old_data`] has copied it.
pub fn default_data_dir() -> Option<PathBuf> {
    explicit_data_dir().or_else(|| data_base().map(|base| old_name::data_dir_in(&base)))
}

/// The data folder under Kantei's own name, whether or not the data of the
/// old name was copied into it yet: where the app's log goes from its first
/// start. The copy leaves the log out, so the two never meet.
pub fn own_data_dir() -> Option<PathBuf> {
    explicit_data_dir().or_else(|| data_base().map(|base| base.join(APP_IDENTIFIER)))
}

fn explicit_data_dir() -> Option<PathBuf> {
    std::env::var_os(DATA_DIR_VARIABLE).map(PathBuf::from)
}

/// The folder that holds the programs' data folders.
fn data_base() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
    }
}

/// Whether this process can open a live capture right now.
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        nte_capture::live::is_elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

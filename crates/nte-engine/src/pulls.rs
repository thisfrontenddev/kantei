//! Pull history as the app presents it.
//!
//! The game sends one reply packet per history page the player opens. Two
//! views are built from those pages, both listing entries newest first as the
//! game does:
//!
//! - [`read_pull_history`]: the pages found in one capture file, as they were.
//! - [`history_from_boards`]: the history stored across captures (see
//!   [`crate::pull_cache`]), with what is known to be missing.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use nte_capture::pcap::PcapReader;
use nte_capture::{parse_ipv4, Transport};
use nte_protocol::pulls::{decode_pull_page, PullPage, PullRecord};
use nte_store::{BoardStateRow, PullBoard};
use serde::Serialize;
use ts_rs::TS;

use crate::clock;
use crate::engine::EngineError;
use crate::names::{Names, RewardKind};
use crate::pull_cache::{HistoryEvent, HistoryWatcher, PAGE_SIZE};

/// The board rules the summary relies on.
///
/// From the game's own rule text (English, version 1.6.6), which words them
/// the same way for limited boards and for the permanent board: the S-rank
/// character is guaranteed within 90 rolls, the rate goes up after 70 rolls
/// without one, and every 10 rolls grant a Points Gift. All limited boards
/// share one counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PullRules {
    pub guarantee: u32,
    pub rate_up_after: u32,
    pub points_gift_every: u32,
}

pub const PULL_RULES: PullRules = PullRules {
    guarantee: 90,
    rate_up_after: 70,
    points_gift_every: 10,
};

/// Board selector of the limited character boards in a history request.
const SELECTOR_LIMITED: u32 = 8;
/// Board selector of the permanent board, per the `nte-exporter` notes.
const SELECTOR_PERMANENT: u32 = 4;

/// How an entry was earned, read from the record's first field.
///
/// The dice range is our own observation. 0 as a Points Gift fits the first
/// capture (such rows come every 10 dice rolls and are all A-rank). -1 as a
/// "Chase Reward" is taken from the `nte-exporter` project's notes and has not
/// been checked against the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PullOrigin {
    /// A dice roll of 1 to 6.
    Dice,
    /// Field value 0: reported as a "Points Gift".
    PointsGift,
    /// Field value -1: reported as a "Chase Reward".
    ChaseReward,
    Unknown,
}

impl PullOrigin {
    pub fn of(roll: i32) -> Self {
        match roll {
            1..=6 => Self::Dice,
            0 => Self::PointsGift,
            -1 => Self::ChaseReward,
            _ => Self::Unknown,
        }
    }
}

/// One line of the in-game history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PullEntry {
    /// Which kind of board the history belongs to (8 = limited character
    /// boards), when the reply carried it. Pity is counted per selector.
    pub selector: Option<u32>,
    /// Page the entry is on in game, when known: read from the reply for one
    /// capture, counted from the newest entry for the stored history (so it
    /// is as of the last time page 1 was seen, and unknown below a gap).
    pub page: Option<u32>,
    /// Position on that page, starting at 1; 0 when the page is unknown.
    pub slot: u32,
    /// Entries may be missing between this entry and the next older one (or,
    /// for the oldest entry, the game may list older ones).
    pub gap_before: bool,
    /// First field of the record: the dice roll for 1 to 6, see [`PullOrigin`]
    /// for the other values.
    pub roll: i32,
    pub origin: PullOrigin,
    /// Reward id as the game names it.
    pub reward: String,
    /// Display name, when the names table has one for the id.
    pub name: Option<String>,
    /// Rank letter (`S`, `A`, `B`), when the names table has one.
    pub rank: Option<String>,
    pub kind: RewardKind,
    pub quantity: u32,
    /// Ids of the items granted on top of the reward.
    pub bonus: Vec<String>,
    /// The same items by display name, falling back to the id.
    pub bonus_names: Vec<String>,
    pub pool: String,
    /// Board id as the game names it, e.g. `Lottery_YeErMu`.
    pub banner: String,
    /// The board's display name, when the names table has one.
    pub banner_name: Option<String>,
    /// Microseconds since the Unix epoch, as the server wrote the time.
    pub time_us: i64,
    /// The same instant as `YYYY-MM-DD HH:MM:SS`, without time-zone conversion.
    pub time: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PullHistory {
    /// Distinct pages decoded.
    pub pages: usize,
    /// Replies for a page that had already been seen (the later one wins).
    pub repeated_pages: usize,
    /// Replies that carry pull records but not in the layout we know.
    pub unreadable_pages: usize,
    /// Page numbers missing between the first and last page seen, per board.
    pub missing_pages: Vec<u32>,
    pub entries: Vec<PullEntry>,
    /// One summary per kind of board found in `entries`.
    pub summaries: Vec<PullSummary>,
}

/// An S-rank character in the history, with what it took to get there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SRankPull {
    pub time: String,
    pub time_us: i64,
    pub banner: String,
    pub banner_name: Option<String>,
    pub reward: String,
    pub name: Option<String>,
    pub origin: PullOrigin,
    /// Dice rolls since the previous S-rank character, this one included.
    pub rolls: u32,
    /// True when `rolls` is only a minimum: entries may be missing somewhere
    /// in that stretch, or it began before the oldest entry known.
    pub open: bool,
}

/// Counts for one kind of board, derived from the history alone.
///
/// These are counts of the entries known, not the game's own counters. One
/// case is untested: a character granted by the 90-roll guarantee, where the
/// rule text says the piece "will not move". If the game records that with a
/// roll of 0 it would be counted here as a Points Gift.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PullSummary {
    pub selector: Option<u32>,
    /// What the selector stands for, e.g. "Limited boards".
    pub label: String,
    pub entries: u32,
    pub dice_rolls: u32,
    pub points_gifts: u32,
    pub chase_rewards: u32,
    /// Oldest first.
    pub s_characters: Vec<SRankPull>,
    /// Dice rolls made since the latest S-rank character.
    pub rolls_since_s: u32,
    /// True when the figure above is only a minimum: entries may be missing
    /// since the latest S-rank character, or none is known at all.
    pub rolls_since_s_open: bool,
    /// Dice rolls made since the latest Points Gift.
    pub rolls_since_points_gift: u32,
    /// True when that figure is only a minimum, as above.
    pub rolls_since_points_gift_open: bool,
    /// Places inside the history where entries may be missing.
    pub gaps: u32,
    /// The game may list entries older than the oldest one known.
    pub older_may_exist: bool,
    /// How many pages the game said this history has, and when it said so
    /// (stored history only; the game sends it when the history opens).
    pub in_game_pages: Option<u32>,
    pub in_game_pages_at_us: Option<i64>,
    /// The in-game page to open next to fill in what is missing, and the last
    /// page worth opening when the game's page count is known. Both are
    /// `None` when nothing is known to be missing.
    pub next_page: Option<u32>,
    pub last_page: Option<u32>,
    /// When page 1 was last seen (stored history only).
    pub synced_at_us: Option<i64>,
}

/// The game's own counters for one kind of board, as the server sent them
/// at the latest login a capture saw. They are as old as that login: rolls
/// made since are not in them.
///
/// Which number is which was worked out from one login (see
/// `nte_protocol::boards`): for the limited boards all three agreed with
/// the stored history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GameBoard {
    /// The kind of board as the game names it, e.g. `CardPool_Character`.
    pub pool: String,
    /// What that stands for, e.g. "Limited boards".
    pub label: String,
    /// The stored history these counters belong to, when there is one.
    pub selector: Option<u32>,
    pub rolls_since_s: u32,
    pub rolls_since_points_gift: u32,
    /// Rolls ever made on this kind of board, including those older than
    /// the history the game still lists.
    pub total_rolls: u32,
    /// When a capture saw the login, microseconds since the Unix epoch.
    pub seen_at_us: i64,
    /// The same instant as `YYYY-MM-DD HH:MM:SS` in UTC.
    pub seen_at: String,
}

/// The board the game files the permanent board's state under.
const PERMANENT_BOARD: &str = "Lottery_Permanent";
/// How history records and the board state name the limited boards.
const LIMITED_POOL: &str = "CardPool_Character";

/// The stored board states in the form the app shows, the limited boards
/// first. `boards` is the stored history, used to tell which history each
/// state belongs to: its entries name the same pool.
pub(crate) fn game_boards(states: Vec<BoardStateRow>, boards: &[PullBoard]) -> Vec<GameBoard> {
    let mut out: Vec<GameBoard> = states
        .into_iter()
        .map(|state| {
            let selector = boards
                .iter()
                .find(|board| board.rows.last().is_some_and(|row| row.pool == state.pool))
                .map(|board| board.selector);
            let label = match selector {
                Some(selector) => selector_label(Some(selector)),
                None if state.board == PERMANENT_BOARD => selector_label(Some(SELECTOR_PERMANENT)),
                None if state.pool == LIMITED_POOL => selector_label(Some(SELECTOR_LIMITED)),
                None => state.pool.clone(),
            };
            GameBoard {
                label,
                selector,
                rolls_since_s: state.rolls_since_top,
                rolls_since_points_gift: state.gift_progress,
                total_rolls: state.total_rolls,
                seen_at_us: state.seen_at_us,
                seen_at: clock::date_time(state.seen_at_us),
                pool: state.pool,
            }
        })
        .collect();
    out.sort_by_key(|board| board.pool != LIMITED_POOL);
    out
}

/// Mark what the game's roll totals show to be only a minimum.
///
/// The game counts every roll ever made on a kind of board, and lists only
/// the later ones in its history. Where a history with nothing missing holds
/// fewer dice rolls than that total, rolls were made before its oldest entry,
/// and whatever was counted from that entry on began earlier than is known:
/// the stretch up to the oldest S-rank character, or the running counts
/// themselves when the history holds no S-rank character or Points Gift.
/// (The total is as old as the login it came with; rolls made since only
/// make the history longer, never shorter than the total.)
pub(crate) fn mark_rolls_before_history(summaries: &mut [PullSummary], game: &[GameBoard]) {
    for summary in summaries {
        let total = game
            .iter()
            .find(|board| board.selector.is_some() && board.selector == summary.selector)
            .map(|board| board.total_rolls);
        let complete = summary.gaps == 0 && !summary.older_may_exist;
        if !complete || total.is_none_or(|total| total <= summary.dice_rolls) {
            continue;
        }
        match summary.s_characters.first_mut() {
            Some(oldest) => oldest.open = true,
            None => summary.rolls_since_s_open = true,
        }
        if summary.points_gifts == 0 {
            summary.rolls_since_points_gift_open = true;
        }
    }
}

fn selector_label(selector: Option<u32>) -> String {
    match selector {
        Some(SELECTOR_LIMITED) => "Limited boards".to_owned(),
        Some(SELECTOR_PERMANENT) => "Permanent board".to_owned(),
        Some(other) => format!("Board type {other}"),
        None => "Unknown board".to_owned(),
    }
}

fn summarize_board(selector: Option<u32>, newest_first: &[&PullEntry]) -> PullSummary {
    let mut summary = PullSummary {
        selector,
        label: selector_label(selector),
        ..PullSummary::default()
    };
    // Position, counted from the newest entry, of the first place where
    // entries may be missing.
    let mut first_gap = None;
    for (index, entry) in newest_first.iter().enumerate().rev() {
        if entry.gap_before {
            // Rolls may be missing just before this entry.
            summary.rolls_since_s_open = true;
            summary.rolls_since_points_gift_open = true;
            if summary.entries == 0 {
                summary.older_may_exist = true;
            } else {
                summary.gaps += 1;
            }
            first_gap = Some(index);
        }
        summary.entries += 1;
        match entry.origin {
            PullOrigin::Dice => {
                summary.dice_rolls += 1;
                summary.rolls_since_s += 1;
                summary.rolls_since_points_gift += 1;
            }
            PullOrigin::PointsGift => {
                summary.points_gifts += 1;
                summary.rolls_since_points_gift = 0;
                summary.rolls_since_points_gift_open = false;
            }
            PullOrigin::ChaseReward => summary.chase_rewards += 1,
            PullOrigin::Unknown => {}
        }
        if entry.kind == RewardKind::Character && entry.rank.as_deref() == Some("S") {
            summary.s_characters.push(SRankPull {
                time: entry.time.clone(),
                time_us: entry.time_us,
                banner: entry.banner.clone(),
                banner_name: entry.banner_name.clone(),
                reward: entry.reward.clone(),
                name: entry.name.clone(),
                origin: entry.origin,
                rolls: summary.rolls_since_s,
                open: summary.rolls_since_s_open,
            });
            summary.rolls_since_s = 0;
            summary.rolls_since_s_open = false;
        }
    }
    // The entry after the first gap is the first one of the page to open.
    summary.next_page = first_gap.map(|index| ((index + 1) / PAGE_SIZE) as u32 + 1);
    summary
}

/// Summarise entries listed newest first, one summary per board selector.
pub fn summarize(entries: &[PullEntry]) -> Vec<PullSummary> {
    let mut selectors: Vec<Option<u32>> = entries.iter().map(|entry| entry.selector).collect();
    selectors.sort_unstable();
    selectors.dedup();
    // The limited boards first: that is the counter most decisions hang on.
    selectors.sort_by_key(|selector| *selector != Some(SELECTOR_LIMITED));
    selectors
        .into_iter()
        .map(|selector| {
            let board: Vec<&PullEntry> = entries
                .iter()
                .filter(|entry| entry.selector == selector)
                .collect();
            summarize_board(selector, &board)
        })
        .collect()
}

/// One history line, with names looked up, in the form the app shows.
fn entry(
    record: PullRecord,
    selector: Option<u32>,
    place: Option<(u32, u32)>,
    gap_before: bool,
    names: &Names,
) -> PullEntry {
    let reward = record.reward_id();
    let known = names.get(reward);
    PullEntry {
        selector,
        page: place.map(|(page, _)| page),
        slot: place.map_or(0, |(_, slot)| slot),
        gap_before,
        roll: record.roll,
        origin: PullOrigin::of(record.roll),
        reward: reward.to_owned(),
        name: known.map(|info| info.name.clone()),
        rank: known.and_then(|info| info.rank.clone()),
        kind: RewardKind::of(reward),
        quantity: record.quantity(),
        bonus: record.bonus_items().map(str::to_owned).collect(),
        bonus_names: record
            .bonus_items()
            .map(|id| names.get(id).map_or(id, |info| &info.name).to_owned())
            .collect(),
        time_us: record.unix_micros(),
        time: clock::date_time(record.unix_micros()),
        banner_name: names.get(&record.banner).map(|info| info.name.clone()),
        pool: record.pool,
        banner: record.banner,
    }
}

/// The history stored across captures, in the form the app shows.
///
/// Boards the game gave a count for but no page (nothing to list) are left out.
pub fn history_from_boards(boards: Vec<PullBoard>, names: &Names) -> PullHistory {
    let mut entries = Vec::new();
    let mut pages = 0;
    /// When page 1 was last seen, the game's page count, and when it gave it.
    type Sync = (Option<i64>, Option<u32>, Option<i64>);
    let mut sync: BTreeMap<u32, Sync> = BTreeMap::new();
    for board in boards {
        if board.rows.is_empty() {
            continue;
        }
        pages += board.rows.len().div_ceil(PAGE_SIZE);
        sync.insert(
            board.selector,
            (board.synced_at_us, board.page_count, board.page_count_at_us),
        );
        // In-game pages are counted from the newest entry and are only known
        // down to the first place where entries may be missing.
        let mut pages_known = true;
        for (index, row) in board.rows.into_iter().rev().enumerate() {
            let place = pages_known.then_some((
                (index / PAGE_SIZE) as u32 + 1,
                (index % PAGE_SIZE) as u32 + 1,
            ));
            pages_known &= !row.gap_before;
            let record = PullRecord {
                roll: row.roll,
                reward: row.reward,
                items: row.items,
                pool: row.pool,
                banner: row.banner,
                ticks: row.ticks,
            };
            entries.push(entry(
                record,
                Some(board.selector),
                place,
                row.gap_before,
                names,
            ));
        }
    }

    let mut summaries = summarize(&entries);
    for summary in &mut summaries {
        let Some(&(synced_at_us, page_count, page_count_at_us)) =
            summary.selector.and_then(|selector| sync.get(&selector))
        else {
            continue;
        };
        summary.synced_at_us = synced_at_us;
        summary.in_game_pages = page_count;
        summary.in_game_pages_at_us = page_count_at_us;
        // A count older than the pages stored can be smaller than what is
        // known; it then says nothing about where the history ends.
        summary.last_page = summary
            .next_page
            .and_then(|next| page_count.filter(|&last| last >= next));
    }
    PullHistory {
        pages,
        repeated_pages: 0,
        unreadable_pages: 0,
        missing_pages: Vec::new(),
        entries,
        summaries,
    }
}

/// Feed every UDP payload of a pcap file, with its capture time, to `visit`.
fn for_each_udp_payload(path: &Path, mut visit: impl FnMut(i64, &[u8])) -> Result<(), EngineError> {
    let mut reader = PcapReader::new(BufReader::new(File::open(path)?))?;
    let linktype = reader.linktype();
    while let Some(record) = reader.next_record()? {
        let Some(frame) = record.ip_frame(linktype) else {
            continue;
        };
        if let Ok(datagram) = parse_ipv4(frame) {
            if datagram.transport == Transport::Udp {
                visit(record.ts_us, datagram.payload);
            }
        }
    }
    Ok(())
}

/// The pull-history messages in a pcap file, in capture order, each with the
/// time it was captured.
pub(crate) fn read_history_events(path: &Path) -> Result<Vec<(i64, HistoryEvent)>, EngineError> {
    let mut watcher = HistoryWatcher::default();
    let mut events = Vec::new();
    for_each_udp_payload(path, |ts_us, payload| {
        if let Some(event) = watcher.offer(ts_us, payload) {
            events.push((ts_us, event));
        }
    })?;
    Ok(events)
}

/// Collects reply pages as they are met in a capture.
#[derive(Default)]
struct Collector {
    /// Keyed by (board selector, page) so pages come out in reading order.
    numbered: BTreeMap<(u32, u32), PullPage>,
    /// Pages whose header we could not read, in capture order.
    unnumbered: Vec<PullPage>,
    repeated: usize,
    unreadable: usize,
}

impl Collector {
    fn offer(&mut self, payload: &[u8]) {
        match decode_pull_page(payload) {
            None => {}
            Some(Err(_)) => self.unreadable += 1,
            Some(Ok(page)) => match (page.selector, page.page) {
                (Some(selector), Some(number)) => {
                    if self.numbered.insert((selector, number), page).is_some() {
                        self.repeated += 1;
                    }
                }
                _ => self.unnumbered.push(page),
            },
        }
    }

    fn finish(self, names: &Names) -> PullHistory {
        let mut missing_pages = Vec::new();
        let mut previous: Option<(u32, u32)> = None;
        for &(selector, number) in self.numbered.keys() {
            if let Some((last_selector, last_number)) = previous {
                if last_selector == selector {
                    missing_pages.extend(last_number + 1..number);
                }
            }
            previous = Some((selector, number));
        }

        let pages = self.numbered.len() + self.unnumbered.len();
        // A page's last entry is followed by the next page's first, unless
        // that page was not captured. Only a short page ends the history.
        let keys: Vec<(u32, u32)> = self.numbered.keys().copied().collect();
        let mut entries: Vec<PullEntry> = Vec::new();
        for (index, ((selector, number), page)) in self.numbered.into_iter().enumerate() {
            let next_captured = keys.get(index + 1) == Some(&(selector, number + 1));
            let ends_history = page.records.len() < PAGE_SIZE;
            let last = page.records.len().saturating_sub(1);
            for (slot, record) in page.records.into_iter().enumerate() {
                let gap_before = slot == last && !next_captured && !ends_history;
                let place = Some((number, slot as u32 + 1));
                entries.push(entry(record, Some(selector), place, gap_before, names));
            }
        }
        for page in self.unnumbered {
            // Without a page number neither the board nor what follows is known.
            let last = page.records.len().saturating_sub(1);
            for (slot, record) in page.records.into_iter().enumerate() {
                let mut unplaced = entry(record, None, None, slot == last, names);
                unplaced.slot = slot as u32 + 1;
                entries.push(unplaced);
            }
        }

        PullHistory {
            pages,
            repeated_pages: self.repeated,
            unreadable_pages: self.unreadable,
            missing_pages,
            summaries: summarize(&entries),
            entries,
        }
    }
}

/// Read every pull-history page found in a pcap file, naming rewards with
/// `names` where it knows them.
pub fn read_pull_history(path: &Path, names: &Names) -> Result<PullHistory, EngineError> {
    let mut collector = Collector::default();
    for_each_udp_payload(path, |_, payload| collector.offer(payload))?;
    Ok(collector.finish(names))
}

#[cfg(test)]
mod tests {
    use nte_protocol::pulls::{synth_pull_page, PullRecord};

    use super::*;

    #[test]
    fn rolls_older_than_the_history_make_its_oldest_counts_minimums() {
        let s_rank = |rolls| SRankPull {
            time: String::new(),
            time_us: 0,
            banner: "Lottery_Test".to_owned(),
            banner_name: None,
            reward: "1078".to_owned(),
            name: None,
            origin: PullOrigin::Dice,
            rolls,
            open: false,
        };
        let history = |dice_rolls, s_characters: Vec<SRankPull>, points_gifts| PullSummary {
            selector: Some(SELECTOR_LIMITED),
            dice_rolls,
            s_characters,
            points_gifts,
            ..PullSummary::default()
        };
        let game = |selector, total_rolls| GameBoard {
            pool: LIMITED_POOL.to_owned(),
            label: String::new(),
            selector,
            rolls_since_s: 0,
            rolls_since_points_gift: 0,
            total_rolls,
            seen_at_us: 0,
            seen_at: String::new(),
        };
        let open = |summary: &PullSummary| {
            (
                summary
                    .s_characters
                    .iter()
                    .map(|pull| pull.open)
                    .collect::<Vec<_>>(),
                summary.rolls_since_s_open,
                summary.rolls_since_points_gift_open,
            )
        };

        // 300 rolls ever, 100 in the history: the oldest stretch began earlier.
        let mut summaries = [history(100, vec![s_rank(40), s_rank(60)], 9)];
        mark_rolls_before_history(&mut summaries, &[game(Some(SELECTOR_LIMITED), 300)]);
        assert_eq!(open(&summaries[0]), (vec![true, false], false, false));

        // With no S-rank character or Points Gift, the running counts did.
        let mut summaries = [history(7, Vec::new(), 0)];
        mark_rolls_before_history(&mut summaries, &[game(Some(SELECTOR_LIMITED), 300)]);
        assert_eq!(open(&summaries[0]), (Vec::new(), true, true));

        // Nothing changes when the history holds every roll, when rolls were
        // made since the login, when the counters are another board's, or
        // when the history is known to be incomplete anyway.
        let untouched = (vec![false, false], false, false);
        for (total, selector) in [
            (100, Some(SELECTOR_LIMITED)),
            (90, Some(SELECTOR_LIMITED)),
            (300, Some(SELECTOR_PERMANENT)),
            (300, None),
        ] {
            let mut summaries = [history(100, vec![s_rank(40), s_rank(60)], 9)];
            mark_rolls_before_history(&mut summaries, &[game(selector, total)]);
            assert_eq!(open(&summaries[0]), untouched);
        }
        let mut summaries = [history(100, vec![s_rank(40), s_rank(60)], 9)];
        summaries[0].gaps = 1;
        mark_rolls_before_history(&mut summaries, &[game(Some(SELECTOR_LIMITED), 300)]);
        assert_eq!(open(&summaries[0]), untouched);
        mark_rolls_before_history(&mut summaries, &[]);
        assert_eq!(open(&summaries[0]), untouched);
    }

    fn page(number: u32, rewards: &[&str]) -> PullPage {
        PullPage {
            page: Some(number),
            selector: Some(8),
            records: rewards
                .iter()
                .map(|&reward| PullRecord {
                    roll: 3,
                    reward: reward.to_owned(),
                    items: vec![
                        "Dice_ticket_01".to_owned(),
                        reward.split(',').next().unwrap().to_owned(),
                    ],
                    pool: "CardPool_Character".to_owned(),
                    banner: "Lottery_Test".to_owned(),
                    // 2026-12-24 16:15:39.105
                    ticks: 621_355_968_000_000_000 + 1_798_128_939_105 * 10_000,
                })
                .collect(),
        }
    }

    #[test]
    fn collects_pages_in_reading_order() {
        let mut collector = Collector::default();
        collector.offer(&synth_pull_page(&page(2, &["1021", "item_c"]), 3));
        collector.offer(&[0u8; 300]);
        collector.offer(&synth_pull_page(&page(1, &["old"]), 3));
        collector.offer(&synth_pull_page(
            &page(1, &["item_a", "Dice_ticket_02,30"]),
            5,
        ));
        collector.offer(&synth_pull_page(&page(5, &["item_z"]), 0));

        let history = collector.finish(&Names::builtin());
        assert_eq!(history.pages, 3);
        assert_eq!(history.repeated_pages, 1);
        assert_eq!(history.unreadable_pages, 0);
        assert_eq!(history.missing_pages, [3, 4]);

        let rewards: Vec<_> = history
            .entries
            .iter()
            .map(|entry| (entry.page, entry.slot, entry.reward.as_str()))
            .collect();
        assert_eq!(
            rewards,
            [
                (Some(1), 1, "item_a"),
                (Some(1), 2, "Dice_ticket_02"),
                (Some(2), 1, "1021"),
                (Some(2), 2, "item_c"),
                (Some(5), 1, "item_z"),
            ]
        );

        let ticket = &history.entries[1];
        assert_eq!(ticket.quantity, 30);
        assert_eq!(ticket.kind, RewardKind::Item);
        assert_eq!(ticket.name.as_deref(), Some("Lost Piece"));
        assert_eq!(ticket.bonus, ["Dice_ticket_01"]);
        assert_eq!(ticket.bonus_names, ["Warp Piece"]);
        assert_eq!(ticket.time, "2026-12-24 16:15:39");
        assert_eq!(ticket.origin, PullOrigin::Dice);

        let character = &history.entries[2];
        assert_eq!(character.kind, RewardKind::Character);
        assert_eq!(character.name.as_deref(), Some("Edgar"));
        assert_eq!(character.rank.as_deref(), Some("A"));
        assert_eq!(character.bonus, ["Dice_ticket_01"]);
        assert_eq!(character.banner, "Lottery_Test");

        // Ids the table does not know keep their raw id and get no rank.
        let unknown = &history.entries[0];
        assert_eq!(
            (unknown.name.as_deref(), unknown.rank.as_deref()),
            (None, None)
        );
    }

    const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

    fn plain_record(roll: i32, reward: &str, time_us: i64) -> PullRecord {
        PullRecord {
            roll,
            reward: reward.to_owned(),
            items: vec![reward.to_owned()],
            pool: "CardPool_Character".to_owned(),
            banner: "Lottery_Exe".to_owned(),
            ticks: UNIX_EPOCH_TICKS + time_us * 10,
        }
    }

    #[test]
    fn summary_counts_rolls_between_s_rank_characters() {
        let names = Names::builtin();
        // Oldest first here; the history lists newest first.
        let mut oldest_first = Vec::new();
        let mut time = 0;
        let mut push = |selector: u32, roll: i32, reward: &str| {
            time += 1_000_000;
            // Each board's oldest entry is where the known history begins.
            let first = !oldest_first
                .iter()
                .any(|entry: &PullEntry| entry.selector == Some(selector));
            let record = plain_record(roll, reward, time);
            oldest_first.push(entry(record, Some(selector), Some((1, 1)), first, &names));
        };
        for _ in 0..3 {
            push(8, 2, "fork_Prokaryon");
        }
        push(8, 5, "1074"); // S after at least 4 rolls
        push(8, 0, "fork_yaodao"); // Points Gift: not a roll
        for _ in 0..6 {
            push(8, 1, "fork_Prokaryon");
        }
        push(8, -1, "Dice_ticket_01"); // Chase Reward: not a roll
        push(8, 3, "1078"); // S after 7 rolls
        push(8, 6, "1021"); // A-rank character: does not reset the count
        push(8, 4, "fork_Prokaryon");
        // Another kind of board keeps its own counters.
        push(4, 2, "fork_Prokaryon");
        oldest_first.reverse();

        let summaries = summarize(&oldest_first);
        assert_eq!(summaries.len(), 2);

        let limited = &summaries[0];
        assert_eq!(
            (limited.selector, limited.label.as_str()),
            (Some(8), "Limited boards")
        );
        assert_eq!(limited.entries, 15);
        assert_eq!(limited.dice_rolls, 13);
        assert_eq!((limited.points_gifts, limited.chase_rewards), (1, 1));
        let s: Vec<_> = limited
            .s_characters
            .iter()
            .map(|pull| (pull.name.as_deref(), pull.rolls, pull.open))
            .collect();
        assert_eq!(s, [(Some("Exe"), 4, true), (Some("Nitsa"), 7, false)]);
        assert_eq!(
            (limited.rolls_since_s, limited.rolls_since_s_open),
            (2, false)
        );
        assert_eq!(
            (
                limited.rolls_since_points_gift,
                limited.rolls_since_points_gift_open
            ),
            (9, false)
        );

        let permanent = &summaries[1];
        assert_eq!(permanent.label, "Permanent board");
        assert_eq!(
            (permanent.rolls_since_s, permanent.rolls_since_s_open),
            (1, true)
        );
        assert!(permanent.rolls_since_points_gift_open);
        assert!(summarize(&[]).is_empty());

        assert_eq!((limited.gaps, limited.older_may_exist), (0, true));
        // 15 entries known: the next one would open page 4.
        assert_eq!(limited.next_page, Some(4));
        assert_eq!((limited.last_page, limited.in_game_pages), (None, None));
    }

    /// A stored board of `count` single rolls one second apart, oldest first,
    /// with `gaps` marking where entries may be missing.
    fn stored_board(count: usize, gaps: &[usize]) -> PullBoard {
        let rows = (0..count)
            .map(|index| nte_store::PullRow {
                ticks: UNIX_EPOCH_TICKS + index as i64 * 10_000_000,
                roll: 2,
                reward: if index == 3 { "1078" } else { "fork_Prokaryon" }.to_owned(),
                items: Vec::new(),
                pool: "CardPool_Character".to_owned(),
                banner: "Lottery_Exe".to_owned(),
                gap_before: gaps.contains(&index),
            })
            .collect();
        PullBoard {
            rows,
            synced_at_us: Some(77),
            ..PullBoard::empty(8)
        }
    }

    #[test]
    fn stored_history_lists_newest_first_with_pages_and_gaps() {
        let names = Names::builtin();
        // 12 entries; entries may be missing before the oldest and before
        // the entry at position 6 (counted from the oldest).
        let mut board = stored_board(12, &[0, 6]);
        board.page_count = Some(4);
        board.page_count_at_us = Some(70);
        let counted_only = PullBoard {
            page_count: Some(533),
            ..PullBoard::empty(0)
        };
        let history = history_from_boards(vec![counted_only, board], &names);

        assert_eq!(history.entries.len(), 12);
        assert_eq!(history.summaries.len(), 1, "a count alone lists nothing");
        let places: Vec<_> = history
            .entries
            .iter()
            .map(|entry| (entry.page, entry.slot, entry.gap_before))
            .collect();
        // Newest first: positions 11 down to 6 are pages 1 and 2, then the gap.
        assert_eq!(places[0], (Some(1), 1, false));
        assert_eq!(places[4], (Some(1), 5, false));
        assert_eq!(places[5], (Some(2), 1, true));
        assert_eq!(places[6], (None, 0, false));
        assert_eq!(places[11], (None, 0, true));
        assert!(history.entries[0].time > history.entries[11].time);

        let summary = &history.summaries[0];
        assert_eq!((summary.gaps, summary.older_may_exist), (1, true));
        assert_eq!(summary.synced_at_us, Some(77));
        assert_eq!(summary.in_game_pages, Some(4));
        // Six entries are known from the top: page 2 continues them.
        assert_eq!((summary.next_page, summary.last_page), (Some(2), Some(4)));
        // Nitsa sits below the gap: rolls since her are a minimum.
        assert_eq!(
            (summary.rolls_since_s, summary.rolls_since_s_open),
            (8, true)
        );
        assert_eq!(summary.s_characters[0].rolls, 4);
        assert!(summary.s_characters[0].open);
    }

    #[test]
    fn stored_history_without_gap_marks_is_complete() {
        let mut board = stored_board(12, &[]);
        // A count from before later pulls: smaller than what is stored.
        board.page_count = Some(2);
        let history = history_from_boards(vec![board], &Names::builtin());
        let summary = &history.summaries[0];
        assert_eq!((summary.gaps, summary.older_may_exist), (0, false));
        assert_eq!(summary.in_game_pages, Some(2));
        assert_eq!((summary.next_page, summary.last_page), (None, None));
        assert!(!summary.s_characters[0].open);
        assert_eq!(
            (summary.rolls_since_s, summary.rolls_since_s_open),
            (8, false)
        );
        assert_eq!(history.entries[11].page, Some(3));
        assert_eq!(history.pages, 3);
    }

    #[test]
    fn origin_follows_the_first_field() {
        assert_eq!(PullOrigin::of(1), PullOrigin::Dice);
        assert_eq!(PullOrigin::of(6), PullOrigin::Dice);
        assert_eq!(PullOrigin::of(0), PullOrigin::PointsGift);
        assert_eq!(PullOrigin::of(-1), PullOrigin::ChaseReward);
        assert_eq!(PullOrigin::of(7), PullOrigin::Unknown);
        assert_eq!(PullOrigin::of(-2), PullOrigin::Unknown);
    }

    #[test]
    fn counts_unreadable_pages_and_keeps_unnumbered_ones() {
        let mut collector = Collector::default();
        let good = synth_pull_page(&page(1, &["item_a"]), 0);
        collector.offer(&good[..good.len() - 30]);
        let mut headless = good.clone();
        headless[0] ^= 0xff;
        collector.offer(&headless);

        let history = collector.finish(&Names::empty());
        assert_eq!(history.unreadable_pages, 1);
        assert_eq!(history.pages, 1);
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].page, None);
        assert_eq!(history.entries[0].selector, None);
        assert_eq!(history.summaries[0].label, "Unknown board");
    }

    #[test]
    fn reads_pages_from_a_capture_file() {
        use std::net::{Ipv4Addr, SocketAddrV4};

        use nte_capture::packet::build_udp_ipv4;
        use nte_capture::pcap::PcapWriter;

        let dir = std::env::temp_dir().join(format!("nte-pulls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pulls.pcap");

        let server = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 10), 30_000);
        let client = SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 50), 51_000);
        let mut writer = PcapWriter::new(File::create(&path).unwrap()).unwrap();
        for (index, number) in [1u32, 2].into_iter().enumerate() {
            let payload = synth_pull_page(&page(number, &["item_a", "1078"]), 3);
            let frame = build_udp_ipv4(server, client, &payload);
            writer.write_packet(index as i64, &frame).unwrap();
        }
        writer
            .write_packet(9, &build_udp_ipv4(client, server, &[1, 2, 3]))
            .unwrap();
        writer.flush().unwrap();
        drop(writer);

        let names = Names::builtin();
        let history = read_pull_history(&path, &names).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(history.pages, 2);
        assert_eq!(history.entries.len(), 4);
        assert_eq!(history.entries[1].name.as_deref(), Some("Nitsa"));
        assert!(history.missing_pages.is_empty());
        assert!(matches!(
            read_pull_history(&dir.join("missing.pcap"), &names),
            Err(EngineError::Io(_))
        ));
    }
}

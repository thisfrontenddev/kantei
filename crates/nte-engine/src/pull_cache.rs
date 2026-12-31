//! Pull history kept across captures.
//!
//! The game lists history newest first, five entries to a page, and sends only
//! the pages the player opens. Entries carry no id and page numbers shift every
//! time a pull is made, so the stored history is built by overlap:
//!
//! - A [`Snapshot`] collects the pages seen while the history did not change.
//!   Consecutive page numbers in one snapshot are known to be adjacent; that
//!   stretch is a [`Run`]. A page that contradicts the snapshot, or a new
//!   page count, means pulls were made and starts a new snapshot.
//! - The stored history is a list of stretches known to be gap-free. A
//!   stretch's first entry carries `gap_before`: entries may be missing
//!   between it and the stretch before.
//! - [`merge_run`] joins a run with every stored stretch it overlaps. Where
//!   both hold the start of the same instant the alignment is exact. Where
//!   they only meet inside one instant (a ten-pull writes up to twelve
//!   entries with one timestamp, and a page boundary can cut it anywhere)
//!   they are joined on their longest matching overlap, or kept apart.
//! - The game says how many pages the history has when it opens. The page
//!   with that number is the last one, even when it is full.
//!
//! Known limit: inside one instant, identical neighbours (same reward and
//! roll; 4 in the first 400 real entries) can make an overlap look longer
//! than it is. A later run that covers the whole instant corrects it.

use std::collections::BTreeMap;

use nte_protocol::boards::{decode_board_states, BoardState, BOARD_STRUCT};
use nte_protocol::known::{self, KnownMessage};
use nte_protocol::pulls::{decode_pull_page, PullPage, PullRecord, RECORD_STRUCT};
use nte_protocol::scan::find_fstring;
use nte_store::{BoardStateRow, PullBoard, PullRow, Store, StoreError};

/// Entries on a full history page.
pub(crate) const PAGE_SIZE: usize = 5;

/// A count reply is trusted only this soon after the request it answers.
const COUNT_REPLY_WINDOW_US: i64 = 5_000_000;
/// Smallest payload worth scanning for a history page (a real one is 500+).
const MIN_PAGE_PAYLOAD: usize = 64;

/// One pull-history message found in the game's traffic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HistoryEvent {
    /// The game was told how many pages a board's history has.
    Count {
        selector: u32,
        pages: u32,
    },
    Page(PullPage),
    /// The game's own counters for each kind of board, sent once at login.
    Boards(Vec<BoardState>),
}

/// A pull-history message that was found but did not decode: the traffic
/// no longer has the shape the decoder knows. For [`crate::drift`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PullProblem {
    pub ts_us: i64,
    /// `true` for a history page, `false` for the board state.
    pub page: bool,
    /// The kind of failure, as the decoder names it.
    pub name: &'static str,
    /// The failure in words.
    pub error: String,
    /// The payload from its struct name on, up to [`PROBLEM_SAMPLE_BYTES`]
    /// bytes. The bytes before the name are not documented and are kept
    /// out, in case one of them identifies the account.
    pub sample: Vec<u8>,
}

/// Bytes of a payload kept with a [`PullProblem`]: the struct name and the
/// start of the first record.
const PROBLEM_SAMPLE_BYTES: usize = 48;
/// Problems kept while nobody takes them.
const MAX_PROBLEMS: usize = 64;

/// Picks pull-history messages out of a stream of UDP payloads.
#[derive(Debug, Default)]
pub(crate) struct HistoryWatcher {
    /// Board and time of the latest count request still waiting for its reply.
    asked: Option<(u32, i64)>,
    /// Messages found that did not decode, since they were last taken.
    problems: Vec<PullProblem>,
}

impl HistoryWatcher {
    /// The messages found since the last call that did not decode.
    pub fn take_problems(&mut self) -> Vec<PullProblem> {
        std::mem::take(&mut self.problems)
    }

    fn problem(
        &mut self,
        ts_us: i64,
        page: bool,
        name: &'static str,
        error: String,
        payload: &[u8],
    ) {
        if self.problems.len() >= MAX_PROBLEMS {
            self.problems.remove(0);
        }
        let anchor = if page { RECORD_STRUCT } else { BOARD_STRUCT };
        let from = find_fstring(payload, anchor).map_or(0, |bit| bit / 8);
        let to = payload.len().min(from + PROBLEM_SAMPLE_BYTES);
        self.problems.push(PullProblem {
            ts_us,
            page,
            name,
            error,
            sample: payload[from..to].to_vec(),
        });
    }

    pub fn offer(&mut self, ts_us: i64, payload: &[u8]) -> Option<HistoryEvent> {
        match known::recognize(payload) {
            Some(KnownMessage::PullCountRequest { selector }) => {
                self.asked = Some((selector, ts_us));
                None
            }
            Some(KnownMessage::PullCountReply { selector, pages }) => {
                // The reply's layout is short enough to match by accident, so
                // it only counts as the answer to a request just seen.
                let (asked, at) = self.asked?;
                let answered =
                    asked == selector && (0..=COUNT_REPLY_WINDOW_US).contains(&(ts_us - at));
                answered.then(|| {
                    self.asked = None;
                    HistoryEvent::Count { selector, pages }
                })
            }
            Some(_) => None,
            None if payload.len() < MIN_PAGE_PAYLOAD => None,
            None => match decode_pull_page(payload) {
                Some(Ok(page)) => Some(HistoryEvent::Page(page)),
                Some(Err(error)) => {
                    self.problem(ts_us, true, error.name(), error.to_string(), payload);
                    None
                }
                None => match decode_board_states(payload)? {
                    Ok(boards) => Some(HistoryEvent::Boards(boards)),
                    Err(error) => {
                        self.problem(ts_us, false, error.name(), error.to_string(), payload);
                        None
                    }
                },
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CachedPull {
    pub record: PullRecord,
    /// Entries may be missing between this one and the one before it (or, for
    /// the oldest entry, the game may list older ones).
    pub gap_before: bool,
}

impl From<PullRow> for CachedPull {
    fn from(row: PullRow) -> Self {
        Self {
            record: PullRecord {
                roll: row.roll,
                reward: row.reward,
                items: row.items,
                pool: row.pool,
                banner: row.banner,
                ticks: row.ticks,
            },
            gap_before: row.gap_before,
        }
    }
}

impl From<&CachedPull> for PullRow {
    fn from(pull: &CachedPull) -> Self {
        let record = pull.record.clone();
        Self {
            ticks: record.ticks,
            roll: record.roll,
            reward: record.reward,
            items: record.items,
            pool: record.pool,
            banner: record.banner,
            gap_before: pull.gap_before,
        }
    }
}

/// Consecutive pages of one snapshot, as one stretch of history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    /// Oldest first.
    pub records: Vec<PullRecord>,
    /// The stretch begins with page 1: its newest entry is the newest there is.
    pub starts_at_head: bool,
    /// The stretch ends with a short page: the game lists nothing older.
    pub reaches_start: bool,
}

/// The pages of one board seen while its history stayed the same.
#[derive(Debug, Default)]
pub(crate) struct Snapshot {
    /// Page number to its records, newest first as the game sends them.
    pages: BTreeMap<u32, Vec<PullRecord>>,
    /// The page count the game was given for this state of the history.
    page_count: Option<u32>,
    /// No page has arrived since that count: it belongs to whatever comes
    /// next, even if that contradicts the pages held.
    count_is_fresh: bool,
}

impl Snapshot {
    /// Whether a page can belong to the same state of the history as the
    /// pages already held.
    fn fits(&self, number: u32, records: &[PullRecord]) -> bool {
        if let Some(seen) = self.pages.get(&number) {
            return seen == records;
        }
        // A newer page holds later entries, and nothing follows a short page.
        let in_order = |newer: &[PullRecord], older: &[PullRecord]| {
            let times_agree = match (newer.last(), older.first()) {
                (Some(above), Some(below)) => above.ticks >= below.ticks,
                _ => true,
            };
            times_agree && (newer.len() == PAGE_SIZE || older.is_empty())
        };
        let newer = number.checked_sub(1).and_then(|n| self.pages.get(&n));
        let older = self.pages.get(&(number + 1));
        newer.is_none_or(|newer| in_order(newer, records))
            && older.is_none_or(|older| in_order(records, older))
    }

    /// The game announced the history's page count. A different count than
    /// before means pulls were made: the pages held are out of date.
    pub fn set_page_count(&mut self, pages: u32) {
        if self.page_count != Some(pages) {
            self.pages.clear();
        }
        self.page_count = Some(pages);
        self.count_is_fresh = true;
    }

    /// Take in a page and return the stretch of consecutive pages around it.
    /// A page that contradicts the snapshot empties it first.
    pub fn add(&mut self, number: u32, records: Vec<PullRecord>) -> Run {
        if !self.fits(number, &records) {
            self.pages.clear();
            if !self.count_is_fresh {
                self.page_count = None;
            }
        }
        self.count_is_fresh = false;
        self.pages.insert(number, records);

        let mut first = number;
        while first > 1 && self.pages.contains_key(&(first - 1)) {
            first -= 1;
        }
        let mut last = number;
        while self.pages.contains_key(&(last + 1)) {
            last += 1;
        }
        let mut records: Vec<PullRecord> = (first..=last)
            .flat_map(|page| self.pages[&page].iter().cloned())
            .collect();
        records.reverse();
        Run {
            records,
            starts_at_head: first == 1,
            // A short page ends the history, and so does the page the game
            // numbered as its last.
            reaches_start: self.pages[&last].len() < PAGE_SIZE || self.page_count == Some(last),
        }
    }
}

/// A stretch of history with nothing missing inside it, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fragment {
    records: Vec<PullRecord>,
    /// The game lists nothing older than the first record.
    origin: bool,
}

impl Fragment {
    /// Oldest and newest instant held. Fragments are never empty.
    fn span(&self) -> (i64, i64) {
        let newest = self.records.len() - 1;
        (self.records[0].ticks, self.records[newest].ticks)
    }
}

fn fragments(history: Vec<CachedPull>) -> Vec<Fragment> {
    let mut out: Vec<Fragment> = Vec::new();
    for (index, pull) in history.into_iter().enumerate() {
        if index == 0 || pull.gap_before {
            out.push(Fragment {
                records: Vec::new(),
                origin: index == 0 && !pull.gap_before,
            });
        }
        if let Some(fragment) = out.last_mut() {
            fragment.records.push(pull.record);
        }
    }
    out
}

fn flatten(fragments: Vec<Fragment>) -> Vec<CachedPull> {
    let mut out = Vec::with_capacity(fragments.iter().map(|f| f.records.len()).sum());
    for (index, fragment) in fragments.into_iter().enumerate() {
        let open = index > 0 || !fragment.origin;
        for (position, record) in fragment.records.into_iter().enumerate() {
            out.push(CachedPull {
                record,
                gap_before: position == 0 && open,
            });
        }
    }
    out
}

/// How a stored fragment stands to the run being merged.
enum Relation {
    /// Apart from the run, on its older side.
    Older,
    /// Apart from the run, on its newer side.
    Newer,
    /// One stretch with the run; this is the two together.
    Joined(Fragment),
    /// It disagrees with the run about entries both should hold.
    Conflict,
}

/// Length of the longest stretch that both ends `older` and starts `newer`.
fn overlap(older: &[PullRecord], newer: &[PullRecord]) -> usize {
    (1..=older.len().min(newer.len()))
        .rev()
        .find(|&shared| older[older.len() - shared..] == newer[..shared])
        .unwrap_or(0)
}

fn contains(haystack: &[PullRecord], needle: &[PullRecord]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// `older` followed by `newer`, whose first `shared` records repeat its end.
fn chain(older: &Fragment, newer: &Fragment, shared: usize) -> Relation {
    let records = older
        .records
        .iter()
        .chain(&newer.records[shared..])
        .cloned()
        .collect();
    Relation::Joined(Fragment {
        records,
        origin: older.origin,
    })
}

/// `inner` adds nothing to `outer`, which already holds its records.
fn absorb(outer: &Fragment, inner: &Fragment) -> Relation {
    Relation::Joined(Fragment {
        records: outer.records.clone(),
        origin: outer.origin || (inner.origin && outer.records.starts_with(&inner.records)),
    })
}

/// Join two fragments known to line up with `run[i] == stored[i + shift]`.
fn align(stored: &Fragment, run: &Fragment, shift: isize) -> Relation {
    let (f, r) = (&stored.records, &run.records);
    let first = (-shift).max(0) as usize;
    let end = (f.len() as isize - shift).clamp(0, r.len() as isize) as usize;
    let agree = first < end && (first..end).all(|i| r[i] == f[(i as isize + shift) as usize]);
    if !agree {
        return Relation::Conflict;
    }
    let mut records = Vec::with_capacity(f.len() + r.len());
    if shift > 0 {
        records.extend_from_slice(&f[..shift as usize]);
    }
    records.extend_from_slice(r);
    let after = (r.len() as isize + shift) as usize;
    if after < f.len() {
        records.extend_from_slice(&f[after..]);
    }
    let origin = match shift {
        1.. => stored.origin,
        0 => stored.origin || run.origin,
        _ => run.origin,
    };
    Relation::Joined(Fragment { records, origin })
}

fn relate(stored: &Fragment, run: &Fragment, run_at_head: bool) -> Relation {
    let (f, r) = (&stored.records, &run.records);
    let (f_old, f_new) = stored.span();
    let (r_old, r_new) = run.span();
    if f_new < r_old {
        return Relation::Older;
    }
    if f_old > r_new {
        return Relation::Newer;
    }

    // An instant both hold.
    let shared = f_new.min(r_new);
    let first_at = |records: &[PullRecord]| records.partition_point(|x| x.ticks < shared);
    if shared > f_old.max(r_old) {
        // Both also hold older entries, so both hold the instant's first
        // entry: an exact anchor.
        return align(stored, run, first_at(f) as isize - first_at(r) as isize);
    }

    // They meet inside one instant only. Which part of that instant each one
    // holds follows from whether it continues on the older or newer side.
    let instant = |records: &[PullRecord]| {
        let from = first_at(records);
        let to = records.partition_point(|x| x.ticks <= shared);
        from..to
    };
    let (stored_older, stored_newer) = (f_old < shared, f_new > shared);
    let (run_older, run_newer) = (r_old < shared, r_new > shared);
    // Joined on the longest overlap when there is one.
    let stored_then_run = || match overlap(f, r) {
        0 => Relation::Older,
        shared => chain(stored, run, shared),
    };
    let run_then_stored = || match overlap(r, f) {
        0 => Relation::Newer,
        shared => chain(run, stored, shared),
    };

    match (stored_older, stored_newer, run_older, run_newer) {
        // One of them holds the whole instant: the other must lie inside it.
        (true, true, ..) if contains(&f[instant(f)], r) => absorb(stored, run),
        (true, true, ..) => Relation::Conflict,
        (_, _, true, true) => absorb(run, stored),
        // The stored one holds the instant's start.
        (true, false, _, true) => stored_then_run(),
        (true, false, _, false) if contains(&f[instant(f)], r) => absorb(stored, run),
        (true, false, _, false) => stored_then_run(),
        // The stored one holds the instant's end.
        (false, true, true, _) => run_then_stored(),
        (false, true, false, _) if contains(&f[instant(f)], r) => absorb(stored, run),
        (false, true, false, _) => run_then_stored(),
        // The stored one lies wholly inside the instant.
        (false, false, _, _) if contains(&r[instant(r)], f) => absorb(run, stored),
        (false, false, true, false) => run_then_stored(),
        (false, false, false, true) => stored_then_run(),
        (false, false, _, _) if contains(f, r) => absorb(stored, run),
        (false, false, _, _) => {
            // Both lie inside the instant and neither holds the other; only
            // a run from page 1 is known to be the newer of the two.
            let after = overlap(f, r);
            let before = if run_at_head { 0 } else { overlap(r, f) };
            if after >= before {
                stored_then_run()
            } else {
                run_then_stored()
            }
        }
    }
}

/// Place a run into a board's history (oldest first). Returns whether the
/// history changed.
pub(crate) fn merge_run(history: &mut Vec<CachedPull>, run: &Run) -> bool {
    if run.records.is_empty() {
        return false;
    }
    if run
        .records
        .windows(2)
        .any(|pair| pair[0].ticks > pair[1].ticks)
    {
        // Never seen; placing by time would be meaningless.
        tracing::warn!("ignoring pull history pages whose timestamps are out of order");
        return false;
    }

    let before = history.clone();
    let mut current = Fragment {
        records: run.records.clone(),
        origin: run.reaches_start,
    };
    let mut older = Vec::new();
    let mut newer = Vec::new();
    for fragment in fragments(std::mem::take(history)) {
        match relate(&fragment, &current, run.starts_at_head) {
            Relation::Older => older.push(fragment),
            Relation::Newer => newer.push(fragment),
            Relation::Joined(joined) => current = joined,
            Relation::Conflict => {
                // The fresh pages win; keep only what lies outside their span.
                tracing::warn!("stored pull history disagrees with the pages just seen");
                let (from, to) = current.span();
                let (mut kept_older, mut kept_newer) = (Vec::new(), Vec::new());
                for record in fragment.records {
                    if record.ticks < from {
                        kept_older.push(record);
                    } else if record.ticks > to {
                        kept_newer.push(record);
                    }
                }
                if !kept_older.is_empty() {
                    older.push(Fragment {
                        records: kept_older,
                        origin: fragment.origin,
                    });
                }
                if !kept_newer.is_empty() {
                    newer.push(Fragment {
                        records: kept_newer,
                        origin: false,
                    });
                }
            }
        }
    }
    older.push(current);
    older.extend(newer);
    *history = flatten(older);
    *history != before
}

/// One board's stored history.
#[derive(Debug, Default)]
pub(crate) struct Board {
    /// Oldest first.
    pub history: Vec<CachedPull>,
    /// When the first page was last seen in a capture.
    pub synced_at_us: Option<i64>,
    /// The latest page count the game was given, and when.
    pub page_count: Option<u32>,
    pub page_count_at_us: Option<i64>,
    /// Changed since it was last written to the database.
    dirty: bool,
}

/// Snapshots of each board for one source of pages (one capture).
pub(crate) type Snapshots = BTreeMap<u32, Snapshot>;

/// Every board's stored history, keyed by the board selector.
#[derive(Debug, Default)]
pub(crate) struct PullCache {
    boards: BTreeMap<u32, Board>,
}

impl PullCache {
    pub fn load(stored: Vec<PullBoard>) -> Self {
        let boards = stored
            .into_iter()
            .map(|board| {
                let loaded = Board {
                    history: board.rows.into_iter().map(CachedPull::from).collect(),
                    synced_at_us: board.synced_at_us,
                    page_count: board.page_count,
                    page_count_at_us: board.page_count_at_us,
                    dirty: false,
                };
                (board.selector, loaded)
            })
            .collect();
        Self { boards }
    }

    /// Take in one history message captured at `seen_at_us`. Pages whose
    /// header could not be read are skipped: without a page number they
    /// cannot be placed.
    pub fn offer(&mut self, snapshots: &mut Snapshots, seen_at_us: i64, event: HistoryEvent) {
        match event {
            HistoryEvent::Count { selector, pages } => {
                snapshots.entry(selector).or_default().set_page_count(pages);
                let board = self.boards.entry(selector).or_default();
                if board.page_count_at_us.is_none_or(|at| at < seen_at_us) {
                    board.page_count = Some(pages);
                    board.page_count_at_us = Some(seen_at_us);
                    board.dirty = true;
                }
            }
            HistoryEvent::Page(page) => {
                let (Some(selector), Some(number)) = (page.selector, page.page) else {
                    return;
                };
                if number == 0 {
                    return;
                }
                let snapshot = snapshots.entry(selector).or_default();
                let run = snapshot.add(number, page.records);
                let board = self.boards.entry(selector).or_default();
                board.dirty |= merge_run(&mut board.history, &run);
                if number == 1 && board.synced_at_us.is_none_or(|at| at < seen_at_us) {
                    board.synced_at_us = Some(seen_at_us);
                    board.dirty = true;
                }
            }
            // Not history: [`store_events`] keeps these as they are.
            HistoryEvent::Boards(_) => {}
        }
    }

    /// Boards changed since the last call, in the form the database stores.
    pub fn take_changed(&mut self) -> Vec<PullBoard> {
        self.boards
            .iter_mut()
            .filter_map(|(&selector, board)| {
                std::mem::take(&mut board.dirty).then(|| PullBoard {
                    selector,
                    synced_at_us: board.synced_at_us,
                    page_count: board.page_count,
                    page_count_at_us: board.page_count_at_us,
                    rows: board.history.iter().map(PullRow::from).collect(),
                })
            })
            .collect()
    }
}

/// Write what a capture gave to the database: pages and page counts merged
/// into the stored history, the game's own counters kept as they were sent.
pub(crate) fn store_events(
    store: &Store,
    snapshots: &mut Snapshots,
    events: Vec<(i64, HistoryEvent)>,
) -> Result<(), StoreError> {
    let mut states = Vec::new();
    let mut history = Vec::new();
    for (seen_at_us, event) in events {
        match event {
            HistoryEvent::Boards(boards) => {
                states.extend(boards.into_iter().map(|board| BoardStateRow {
                    pool: board.pool,
                    board: board.board,
                    map_id: board.map_id,
                    rolls_since_top: board.rolls_since_top,
                    total_rolls: board.total_rolls,
                    gift_progress: board.gift_progress,
                    total_rolls_again: board.total_rolls_again,
                    flag: board.flag,
                    unknown: board.unknown,
                    seen_at_us,
                }));
            }
            other => history.push((seen_at_us, other)),
        }
    }
    if !states.is_empty() {
        store.record_board_states(&states)?;
    }
    if !history.is_empty() {
        store.update_pull_boards(|stored| apply(stored, snapshots, history))?;
    }
    Ok(())
}

/// Merge history messages into the stored boards and return the boards that
/// changed. Shaped for [`nte_store::Store::update_pull_boards`].
pub(crate) fn apply(
    stored: Vec<PullBoard>,
    snapshots: &mut Snapshots,
    events: impl IntoIterator<Item = (i64, HistoryEvent)>,
) -> Vec<PullBoard> {
    let mut cache = PullCache::load(stored);
    for (seen_at_us, event) in events {
        cache.offer(snapshots, seen_at_us, event);
    }
    cache.take_changed()
}

#[cfg(test)]
mod tests {
    use nte_protocol::known::{synth_pull_count_reply, synth_pull_count_request};
    use nte_protocol::pulls::synth_pull_page;

    use super::*;

    const LIMITED: u32 = 8;

    fn record(ticks: i64, reward: &str) -> PullRecord {
        PullRecord {
            roll: 3,
            reward: reward.to_owned(),
            items: vec![reward.to_owned()],
            pool: "CardPool_Character".to_owned(),
            banner: "Lottery_Test".to_owned(),
            ticks,
        }
    }

    /// A history, oldest first, of pulls made in groups: `(instant, size)`.
    /// Every record is distinct.
    fn history(groups: &[(i64, usize)]) -> Vec<PullRecord> {
        groups
            .iter()
            .flat_map(|&(ticks, size)| {
                (0..size).map(move |index| record(ticks, &format!("r{ticks}_{index}")))
            })
            .collect()
    }

    /// Page `number` of a history, as the game would send it.
    fn page(truth: &[PullRecord], number: u32) -> HistoryEvent {
        let newest_first: Vec<PullRecord> = truth.iter().rev().cloned().collect();
        let records = newest_first
            .chunks(PAGE_SIZE)
            .nth(number as usize - 1)
            .map(<[PullRecord]>::to_vec)
            .unwrap_or_default();
        HistoryEvent::Page(PullPage {
            page: Some(number),
            selector: Some(LIMITED),
            records,
        })
    }

    fn count(truth: &[PullRecord]) -> HistoryEvent {
        HistoryEvent::Count {
            selector: LIMITED,
            pages: truth.len().div_ceil(PAGE_SIZE) as u32,
        }
    }

    /// A cache plus the snapshots of the capture feeding it.
    #[derive(Default)]
    struct Feed {
        cache: PullCache,
        snapshots: Snapshots,
        clock: i64,
    }

    impl Feed {
        fn send(&mut self, event: HistoryEvent) {
            self.clock += 1;
            self.cache.offer(&mut self.snapshots, self.clock, event);
        }

        fn pages(&mut self, truth: &[PullRecord], numbers: impl IntoIterator<Item = u32>) {
            for number in numbers {
                self.send(page(truth, number));
            }
        }

        /// A later capture: nothing is remembered about earlier pages.
        fn new_capture(&mut self) {
            self.snapshots.clear();
        }

        fn board(&self) -> &Board {
            &self.cache.boards[&LIMITED]
        }

        fn records(&self) -> Vec<PullRecord> {
            let history = &self.board().history;
            history.iter().map(|pull| pull.record.clone()).collect()
        }

        /// Positions (oldest first) of the entries marked `gap_before`.
        fn gaps(&self) -> Vec<usize> {
            let history = self.board().history.iter().enumerate();
            history
                .filter_map(|(index, pull)| pull.gap_before.then_some(index))
                .collect()
        }
    }

    #[test]
    fn pages_in_order_build_the_whole_history() {
        // 23 entries: pages 1 to 4 are full, page 5 holds three.
        let truth = history(&[(10, 1), (20, 11), (30, 11)]);
        let mut feed = Feed::default();
        feed.pages(&truth, 1..=4);
        assert_eq!(feed.records(), truth[3..]);
        assert_eq!(feed.gaps(), [0], "older entries may exist");
        assert_eq!(feed.board().synced_at_us, Some(1));

        feed.pages(&truth, [5]);
        assert_eq!(feed.records(), truth);
        assert!(feed.gaps().is_empty(), "a short page is the start");

        // Seeing the same pages again changes nothing but the sync time.
        feed.cache.take_changed();
        feed.pages(&truth, 1..=5);
        assert_eq!(feed.records(), truth);
        assert!(feed.gaps().is_empty());
        let changed = feed.cache.take_changed();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].rows.len(), truth.len());
    }

    #[test]
    fn later_pulls_join_on_once_the_pages_reach_known_history() {
        let mut truth = history(&[(10, 12), (20, 11)]);
        let mut feed = Feed::default();
        feed.pages(&truth, 1..=5);
        assert_eq!(feed.records(), truth);

        // Two ten-pulls later, in a new capture.
        truth.extend(history(&[(30, 11), (40, 12)]));
        feed.new_capture();
        feed.pages(&truth, 1..=4);
        // 20 of the 23 new entries are in: not connected yet.
        assert_eq!(feed.records().len(), 23 + 20);
        assert_eq!(feed.gaps(), [23]);

        feed.pages(&truth, [5]);
        assert_eq!(feed.records(), truth);
        assert!(feed.gaps().is_empty());
    }

    #[test]
    fn the_games_page_count_marks_the_last_page_even_when_full() {
        // Ten entries: two full pages, so no short page ends the history.
        let mut truth = history(&[(10, 4), (20, 6)]);
        let mut feed = Feed::default();
        feed.pages(&truth, 1..=2);
        assert_eq!(feed.records(), truth);
        assert_eq!(
            feed.gaps(),
            [0],
            "without the count, older entries may exist"
        );

        feed.new_capture();
        feed.send(count(&truth));
        feed.pages(&truth, 1..=2);
        assert!(feed.gaps().is_empty());
        assert_eq!(feed.board().page_count, Some(2));

        // Five more pulls. The count changes, and page 1 alone shares nothing
        // with what is stored: entries may lie between.
        truth.extend(history(&[(30, 5)]));
        feed.send(count(&truth));
        feed.pages(&truth, [1]);
        assert_eq!(feed.gaps(), [10]);
        assert_eq!(feed.board().page_count, Some(3));
        // Page 2 connects them.
        feed.pages(&truth, [2]);
        assert_eq!(feed.records(), truth);
        assert!(feed.gaps().is_empty());
    }

    #[test]
    fn a_count_that_arrives_with_changed_pages_is_kept() {
        // Three pulls between two openings of the history: the page count
        // stays at two, but page 1 no longer matches the one seen before.
        let mut truth = history(&[(10, 7)]);
        let mut feed = Feed::default();
        feed.send(count(&truth));
        feed.pages(&truth, 1..=2);
        truth.extend(history(&[(20, 3)]));
        feed.send(count(&truth));
        feed.pages(&truth, 1..=2);
        // Page 2 is full now; only the count says it is the last.
        assert_eq!(feed.records(), truth);
        assert!(feed.gaps().is_empty());
    }

    #[test]
    fn a_full_first_page_alone_is_marked_incomplete_until_counted() {
        // Five entries exactly: the page is full, so more may follow.
        let truth = history(&[(10, 5)]);
        let mut feed = Feed::default();
        feed.pages(&truth, [1]);
        assert_eq!(feed.gaps(), [0]);
        feed.send(count(&truth));
        feed.pages(&truth, [1]);
        assert!(feed.gaps().is_empty());
    }

    #[test]
    fn pages_cut_inside_one_instant_are_joined_by_overlap() {
        // One twelve-entry instant between two others.
        let truth = history(&[(10, 6), (20, 12), (30, 7)]);
        let mut feed = Feed::default();
        // Pages 1 and 2 reach three entries into the big instant.
        feed.pages(&truth, 1..=2);
        assert_eq!(feed.records(), truth[15..]);

        // More pulls; the next capture stops inside the same instant again.
        let mut later = truth.clone();
        later.extend(history(&[(40, 4)]));
        feed.new_capture();
        feed.pages(&later, 1..=4);
        assert_eq!(feed.records(), later[9..]);
        assert_eq!(feed.gaps(), [0]);

        feed.pages(&later, 5..=6);
        assert_eq!(feed.records(), later);
        assert!(feed.gaps().is_empty());
    }

    #[test]
    fn a_stretch_from_the_middle_is_kept_apart_then_absorbed() {
        let truth = history(&[(10, 8), (20, 11), (30, 11), (40, 10)]);
        let mut feed = Feed::default();
        // The capture started while page 4 was open.
        feed.pages(&truth, 4..=5);
        assert_eq!(feed.records(), truth[15..25]);
        assert_eq!(feed.board().synced_at_us, None);

        feed.new_capture();
        feed.pages(&truth, 1..=2);
        assert_eq!(feed.records().len(), 20);
        assert_eq!(feed.gaps(), [0, 10]);

        // Page 3 ends exactly where the old stretch begins. They share no
        // entry, so nothing proves that none lies between: the mark stays.
        feed.pages(&truth, [3]);
        assert_eq!(feed.records(), truth[15..]);
        assert_eq!(feed.gaps(), [0, 10]);
        feed.pages(&truth, 6..=8);
        assert_eq!(feed.records(), truth);
        // Page 8 is full, so older entries may exist as well.
        assert_eq!(feed.gaps(), [0, 15, 25]);

        // Opening the pages between in the same capture closes both.
        feed.pages(&truth, 4..=5);
        assert_eq!(feed.records(), truth);
        assert_eq!(feed.gaps(), [0]);
    }

    #[test]
    fn a_changed_history_starts_a_new_snapshot() {
        let mut truth = history(&[(10, 12), (20, 12)]);
        let mut feed = Feed::default();
        feed.pages(&truth, 1..=2);

        // A pull is made mid-capture; page 1 is opened again and differs, so
        // the old page 2 must not be taken as the new page 2.
        truth.extend(history(&[(30, 5)]));
        feed.pages(&truth, [1]);
        assert_eq!(feed.records(), truth[14..]);
        feed.pages(&truth, 2..=6);
        assert_eq!(feed.records(), truth);
        assert!(feed.gaps().is_empty());
    }

    #[test]
    fn stored_entries_that_disagree_give_way_to_fresh_pages() {
        let truth = history(&[(10, 5), (20, 5), (30, 5)]);
        let mut feed = Feed::default();
        feed.pages(&truth, 1..=3);

        // The same instants, but the middle one now reads differently.
        let mut changed = truth.clone();
        changed[7] = record(20, "rewritten");
        feed.new_capture();
        feed.pages(&changed, 1..=3);
        assert_eq!(feed.records(), changed);
    }

    #[test]
    fn out_of_order_and_unnumbered_pages_are_ignored() {
        let mut feed = Feed::default();
        feed.send(HistoryEvent::Page(PullPage {
            page: None,
            selector: None,
            records: vec![record(10, "a")],
        }));
        assert!(feed.cache.boards.is_empty());
        feed.send(HistoryEvent::Page(PullPage {
            page: Some(1),
            selector: Some(LIMITED),
            // Newest first is expected; this page claims the reverse.
            records: vec![record(10, "a"), record(20, "b")],
        }));
        assert!(feed.board().history.is_empty());
    }

    /// A small deterministic generator, so the test needs no dependency.
    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, bound: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % bound
        }
    }

    #[test]
    fn random_sync_sessions_never_lose_duplicate_or_hide_entries() {
        for seed in 0..200 {
            let mut random = Lcg(seed);
            let mut truth: Vec<PullRecord> = Vec::new();
            let mut seen: Vec<bool> = Vec::new();
            let mut feed = Feed::default();
            let mut instant = 0;

            for _session in 0..8 {
                // Some pulls: single rolls and ten-pulls with gifts.
                for _ in 0..random.below(5) {
                    instant += 10;
                    let size = [1, 1, 10, 11, 12][random.below(5) as usize];
                    truth.extend(history(&[(instant, size)]));
                    seen.resize(truth.len(), false);
                }
                if truth.is_empty() {
                    continue;
                }
                // Then the history is opened and paged some way down.
                feed.new_capture();
                let with_count = random.below(2) == 0;
                if with_count {
                    feed.send(count(&truth));
                }
                let last_page = truth.len().div_ceil(PAGE_SIZE) as u64;
                let opened = 1 + random.below(last_page);
                feed.pages(&truth, 1..=opened as u32);
                let reached = truth.len().saturating_sub(opened as usize * PAGE_SIZE);
                for flag in &mut seen[reached..] {
                    *flag = true;
                }

                // Exactly the entries seen so far are stored, in order.
                let expected: Vec<PullRecord> = truth
                    .iter()
                    .zip(&seen)
                    .filter(|&(_, &seen)| seen)
                    .map(|(record, _)| record.clone())
                    .collect();
                assert_eq!(feed.records(), expected, "seed {seed}");

                // Every place where entries are missing carries a mark.
                let stored_at: Vec<usize> = (0..truth.len()).filter(|&at| seen[at]).collect();
                let gaps = feed.gaps();
                for (position, &at) in stored_at.iter().enumerate() {
                    let previous = position.checked_sub(1).map(|p| stored_at[p]);
                    let missing_before = match previous {
                        Some(previous) => at > previous + 1,
                        None => at > 0,
                    };
                    if missing_before {
                        assert!(gaps.contains(&position), "seed {seed}: hidden gap");
                    }
                }
                // Paged to the end in one go, nothing can be missing, as long
                // as the last page shows itself: by being short, or by its
                // number being the game's page count.
                let end_shows = with_count || truth.len() % PAGE_SIZE != 0;
                if opened == last_page && end_shows {
                    assert!(gaps.is_empty(), "seed {seed}: complete but marked");
                }
            }
        }
    }

    #[test]
    fn watcher_pairs_counts_with_their_request_and_finds_pages() {
        let mut watcher = HistoryWatcher::default();
        let reply = synth_pull_count_reply(LIMITED, 475);
        // A reply nobody asked for is not trusted.
        assert_eq!(watcher.offer(0, &reply), None);
        assert_eq!(watcher.offer(10, &synth_pull_count_request(4)), None);
        assert_eq!(watcher.offer(20, &reply), None, "another board was asked");
        assert_eq!(watcher.offer(30, &synth_pull_count_request(LIMITED)), None);
        assert_eq!(
            watcher.offer(30 + COUNT_REPLY_WINDOW_US + 1, &reply),
            None,
            "too late"
        );
        assert_eq!(
            watcher.offer(40, &reply),
            Some(HistoryEvent::Count {
                selector: LIMITED,
                pages: 475
            })
        );
        assert_eq!(watcher.offer(50, &reply), None, "answered already");

        let sent = PullPage {
            page: Some(2),
            selector: Some(LIMITED),
            records: vec![record(10, "a")],
        };
        assert_eq!(
            watcher.offer(60, &synth_pull_page(&sent, 3)),
            Some(HistoryEvent::Page(sent))
        );
        assert_eq!(watcher.offer(70, &[0u8; 300]), None);
    }

    #[test]
    fn apply_returns_only_the_boards_that_changed() {
        let truth = history(&[(10, 7)]);
        let events = vec![
            (5, count(&truth)),
            (6, page(&truth, 1)),
            (7, page(&truth, 2)),
        ];
        let changed = apply(Vec::new(), &mut Snapshots::default(), events.clone());
        assert_eq!(changed.len(), 1);
        let board = &changed[0];
        assert_eq!((board.selector, board.page_count), (LIMITED, Some(2)));
        assert_eq!(
            (board.synced_at_us, board.page_count_at_us),
            (Some(6), Some(5))
        );
        assert_eq!(board.rows.len(), 7);
        assert!(board.rows.iter().all(|row| !row.gap_before));

        // The same messages against what is now stored: nothing to write.
        assert!(apply(changed, &mut Snapshots::default(), events).is_empty());
    }

    #[test]
    fn storing_after_every_message_matches_storing_once() {
        // A live capture writes as pages arrive and reads the stored rows
        // back each time; an import writes once. Both must end the same.
        let old = history(&[(10, 6), (20, 12), (30, 7)]);
        let mut now = old.clone();
        now.extend(history(&[(40, 11), (50, 3)]));
        let earlier: Vec<_> = (1..=3u32)
            .map(|number| (i64::from(number), page(&old, number)))
            .collect();
        let today: Vec<_> = std::iter::once((100, count(&now)))
            .chain((1..=8u32).map(|number| (100 + i64::from(number), page(&now, number))))
            .collect();

        let stored = apply(Vec::new(), &mut Snapshots::default(), earlier);
        let at_once = apply(stored.clone(), &mut Snapshots::default(), today.clone());

        let mut live = stored;
        let mut snapshots = Snapshots::default();
        for event in today {
            for board in apply(live.clone(), &mut snapshots, vec![event]) {
                live.retain(|kept| kept.selector != board.selector);
                live.push(board);
            }
        }
        assert_eq!(live, at_once);
        assert_eq!(live[0].rows.len(), now.len());
        assert!(live[0].rows.iter().all(|row| !row.gap_before));
    }
}

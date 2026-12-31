//! The live capture thread (Windows).

use std::fs::File;
use std::io::{self, BufWriter};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nte_capture::live::RawSocketCapture;
use nte_capture::pcap::PcapWriter;
use nte_capture::process::ProcessFilter;
use nte_capture::{parse_ipv4, Datagram, Direction, Transport};
use nte_protocol::unreal::Sender;
use nte_store::Store;

use crate::clock;
use crate::combat::{CombatEvent, CombatStatus, CombatTracker};
use crate::combat_log::{CombatLog, FightLog};
use crate::drift::DriftTracker;
use crate::engine::Outcome;
use crate::fights;
use crate::hits::HitTracker;
use crate::location::{self, Location, LocationTracker};
use crate::names::Names;
use crate::pending::Pending;
use crate::pull_cache::{self, HistoryEvent, HistoryWatcher, Snapshots};
use crate::recorder::FightRecorder;
use crate::state::{self, Inner};

const HOUSEKEEPING: Duration = Duration::from_secs(1);

/// Lock the record of fights. Like the shared state, it is plain
/// bookkeeping: a poisoned lock is carried on with.
fn lock_log(log: &Mutex<CombatLog>) -> std::sync::MutexGuard<'_, CombatLog> {
    log.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What reads meaning out of the captured packets, and what it starts from.
pub(crate) struct Readers {
    /// Where pull history, fights and the last location are kept.
    pub store: Arc<Store>,
    /// This capture in the database, for the fights seen in it.
    pub session_id: i64,
    pub recorder: FightRecorder,
    /// Where the player was when an earlier capture of this game ended.
    pub carried: Option<Location>,
    /// The record of fights the overlay shows.
    pub log: Arc<Mutex<CombatLog>>,
    /// The names table, for the ids the drift tracker checks.
    pub names: Names,
    /// Whether the drift tracker checks the game channel's framing at the
    /// end: only when the capture is filtered to the game's traffic.
    pub check_framing: bool,
}

/// Pull-history messages on their way from the capture to the database.
struct PullFeed {
    store: Arc<Store>,
    watcher: HistoryWatcher,
    /// Pages seen so far in this capture, per board.
    snapshots: Snapshots,
    /// Messages not written yet.
    waiting: Vec<(i64, HistoryEvent)>,
    /// False once a write failed: the capture file must be read again later.
    saved: bool,
}

impl PullFeed {
    fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            watcher: HistoryWatcher::default(),
            snapshots: Snapshots::default(),
            waiting: Vec::new(),
            saved: true,
        }
    }

    /// Returns the message found, if any; it is written at the next flush.
    fn offer(&mut self, ts_us: i64, datagram: &Datagram<'_>) -> Option<&HistoryEvent> {
        if datagram.transport != Transport::Udp {
            return None;
        }
        let event = self.watcher.offer(ts_us, datagram.payload)?;
        self.waiting.push((ts_us, event));
        self.waiting.last().map(|(_, event)| event)
    }

    /// Merge what arrived since the last call into the stored history.
    fn flush(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        let events = std::mem::take(&mut self.waiting);
        let written = pull_cache::store_events(&self.store, &mut self.snapshots, events);
        if let Err(e) = written {
            tracing::warn!("could not store pull history: {e}");
            self.saved = false;
        }
    }
}

struct Sink {
    writer: PcapWriter<BufWriter<File>>,
    shared: Arc<Mutex<Inner>>,
    local_ip: Ipv4Addr,
    outcome: Outcome,
    pulls: PullFeed,
    combat: CombatTracker,
    /// The combat state last copied to the shared state.
    combat_published: CombatStatus,
    recorder: FightRecorder,
    /// The recording's file name last copied to the shared state.
    recording_published: Option<String>,
    location: LocationTracker,
    hits: HitTracker,
    /// Where the traffic no longer matches what the readers expect.
    drift: DriftTracker,
    log: Arc<Mutex<CombatLog>>,
    session_id: i64,
    /// Fights that are over and not stored yet.
    unsaved: Vec<FightLog>,
}

impl Sink {
    /// Persist a packet to the pcap file and publish it to the UI.
    fn keep(&mut self, ts_us: i64, frame: &[u8], datagram: &Datagram<'_>) -> io::Result<()> {
        self.writer.write_packet(ts_us, frame)?;
        self.outcome.packets += 1;
        self.outcome.bytes += datagram.payload.len() as u64;
        if let Some(event) = self.pulls.offer(ts_us, datagram) {
            self.drift.pull_event(ts_us, event);
        }
        for problem in self.pulls.watcher.take_problems() {
            self.drift.pull_problem(&problem);
        }
        self.watch_combat(ts_us, datagram);
        state::ingest(&self.shared, ts_us, datagram, self.local_ip);
        Ok(())
    }

    /// Feed the fight tracker with what the game client sent, and the
    /// location tracker with what the server sent.
    fn watch_combat(&mut self, ts_us: i64, datagram: &Datagram<'_>) {
        if datagram.transport != Transport::Udp {
            return;
        }
        let direction = datagram.direction(self.local_ip);
        let (_, remote) = datagram.endpoints(direction);
        if direction == Direction::Outbound {
            // A fight opens on the client's packet, before what the packet
            // holds is added to it.
            let events = self.combat.offer(ts_us, remote, datagram.payload);
            self.publish_combat(&events);
        }
        self.watch_hits(ts_us, direction, datagram.payload);
        let sender = if direction == Direction::Outbound {
            Sender::Client
        } else {
            Sender::Server
        };
        self.drift.offer(ts_us, remote, sender, datagram.payload);
        if direction != Direction::Outbound {
            // The server says where the player is.
            if let Some(location) = self.location.offer(ts_us, remote, datagram.payload) {
                let location = location.clone();
                tracing::info!(place = %location.place.label(), "location changed");
                self.drift.location(&location);
                self.recorder.set_place(Some(location.place.clone()));
                let pid = {
                    let mut inner = state::lock(&self.shared);
                    inner.location = Some(location.clone());
                    inner.game_pids.first().copied()
                };
                // For a capture started later in this same game session.
                if let Some(pid) = pid {
                    location::remember(&self.pulls.store, pid, &location);
                }
            }
        }
    }

    /// Read hits and skill calls, and add them to the record of fights.
    fn watch_hits(&mut self, ts_us: i64, direction: Direction, payload: &[u8]) {
        let sender = if direction == Direction::Outbound {
            Sender::Client
        } else {
            Sender::Server
        };
        let hits = self.hits.offer(ts_us, sender, payload);
        self.drift.hits(&hits);
        let skills = self.hits.take_skill_uses();
        let breaks = self.hits.take_break_hits();
        let buffs = self.hits.take_buff_events();
        if hits.is_empty() && skills.is_empty() && breaks.is_empty() && buffs.is_empty() {
            return;
        }
        let owners = self.hits.owners();
        let mut log = lock_log(&self.log);
        log.set_owners(&owners);
        for (part, skill) in &skills {
            log.skill(*part, skill);
        }
        for event in &buffs {
            log.buff(event);
        }
        for hit in &hits {
            log.hit(hit);
        }
        for hit in &breaks {
            log.hit_broke(hit);
        }
    }

    /// Log fights starting and ending, and share the combat state when it changed.
    fn publish_combat(&mut self, events: &[CombatEvent]) {
        let now_us = clock::now_us();
        for event in events {
            self.recorder.on_event(event, now_us);
            match event {
                CombatEvent::Entered(fight) => {
                    tracing::info!(started_by = ?fight.started_by, "fight started");
                    self.drift.fight_started(fight);
                    let place = self
                        .location
                        .current()
                        .map(|location| location.place.clone());
                    lock_log(&self.log).fight_started(fight, place);
                }
                CombatEvent::Exited(fight) => {
                    self.drift.fight_ended(fight);
                    {
                        let mut log = lock_log(&self.log);
                        if let Some(video) = self.recorder.recording() {
                            log.set_video(video.to_owned());
                        }
                        log.fight_ended(fight);
                    }
                    tracing::info!(
                    seconds = (fight.ended_at_us.unwrap_or(fight.started_at_us) - fight.started_at_us) / 1_000_000,
                    hit_reports = fight.hit_reports,
                    ended_by = ?fight.ended_by,
                    "fight ended"
                    );
                }
            }
        }
        if self.combat.status() != &self.combat_published {
            self.combat_published = self.combat.status().clone();
            state::lock(&self.shared).combat = self.combat_published.clone();
        }
        self.publish_recording();
    }

    /// Store the fights that are over. One that could not be stored is tried
    /// again the next time.
    fn save_fights(&mut self, now_us: i64) {
        // Taken first: the log is not held while the database is written.
        let finished = lock_log(&self.log).take_finished(now_us);
        self.unsaved.extend(finished);
        while let Some(fight) = self.unsaved.first() {
            if let Err(e) = fights::keep(&self.pulls.store, Some(self.session_id), fight) {
                tracing::warn!("could not store a fight: {e}");
                break;
            }
            self.unsaved.remove(0);
        }
    }

    fn publish_recording(&mut self) {
        if self.recorder.recording() != self.recording_published.as_deref() {
            self.recording_published = self.recorder.recording().map(str::to_owned);
            state::lock(&self.shared).recording = self.recording_published.clone();
        }
    }
}

/// Read frames until `stop` is set or the capture fails.
///
/// With a `filter`, only packets on ports owned by the watched process are
/// kept; everything else is counted and dropped.
pub(crate) fn run(
    mut capture: RawSocketCapture,
    writer: PcapWriter<BufWriter<File>>,
    shared: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    mut filter: Option<ProcessFilter>,
    readers: Readers,
) -> Outcome {
    let Readers {
        store,
        session_id,
        mut recorder,
        carried,
        log,
        names,
        check_framing,
    } = readers;
    lock_log(&log).reset();
    recorder.set_place(carried.as_ref().map(|location| location.place.clone()));
    let local_ip = capture.local_ip();
    let mut sink = Sink {
        writer,
        shared,
        local_ip,
        outcome: Outcome::default(),
        pulls: PullFeed::new(store),
        combat: CombatTracker::new(),
        combat_published: CombatStatus::default(),
        recorder,
        recording_published: None,
        location: LocationTracker::starting_at(carried),
        hits: HitTracker::new(),
        drift: DriftTracker::new(names).with_framing_check(check_framing),
        log,
        session_id,
        unsaved: Vec::new(),
    };
    let mut pending = Pending::default();
    let mut ignored: u64 = 0;
    let mut last_housekeeping = Instant::now();

    let error = loop {
        if stop.load(Ordering::Relaxed) {
            break None;
        }

        if let Some(filter) = filter.as_mut() {
            let refresh = filter.refresh_if_due();
            if refresh.pids_changed {
                state::lock(&sink.shared).game_pids = filter.pids().to_vec();
                tracing::info!(pids = ?filter.pids(), "game process set changed");
            }
            if refresh.ports_added {
                let released = pending.release(|transport, port| filter.matches(transport, port));
                let mut failed = None;
                for held in released {
                    if let Ok(datagram) = parse_ipv4(&held.frame) {
                        if let Err(e) = sink.keep(held.ts_us, &held.frame, &datagram) {
                            failed = Some(e);
                            break;
                        }
                    }
                }
                if let Some(e) = failed {
                    break Some(format!("could not write the capture file: {e}"));
                }
            }
            if !filter.is_running() {
                pending.clear();
            }
        }

        if last_housekeeping.elapsed() >= HOUSEKEEPING {
            last_housekeeping = Instant::now();
            if let Err(e) = sink.writer.flush() {
                break Some(format!("could not write the capture file: {e}"));
            }
            sink.pulls.flush();
            let now_us = clock::now_us();
            let ended = sink.combat.tick(now_us);
            sink.publish_combat(ended.as_slice());
            sink.recorder.tick(now_us);
            sink.publish_recording();
            sink.save_fights(now_us);
            sink.drift.flush(&sink.pulls.store, Some(sink.session_id));
            if ignored > 0 {
                state::lock(&sink.shared).ignored_packets += ignored;
                ignored = 0;
            }
        }

        let frame = match capture.next_frame() {
            Ok(Some(frame)) => frame,
            Ok(None) => continue,
            Err(e) => break Some(e.to_string()),
        };
        let ts_us = clock::now_us();
        let Ok(datagram) = parse_ipv4(frame) else {
            continue;
        };

        let direction = datagram.direction(local_ip);
        let local_port = datagram.endpoints(direction).0.port();
        let wanted = filter
            .as_ref()
            .is_none_or(|f| f.matches(datagram.transport, local_port));
        if wanted {
            if let Err(e) = sink.keep(ts_us, frame, &datagram) {
                break Some(format!("could not write the capture file: {e}"));
            }
        } else {
            ignored += 1;
            if filter.as_ref().is_some_and(ProcessFilter::is_running) {
                pending.hold(ts_us, datagram.transport, local_port, frame);
            }
        }
    };

    if let Err(e) = sink.writer.flush() {
        tracing::warn!("final flush of the capture file failed: {e}");
    }
    sink.pulls.flush();
    let ended = sink.combat.finish(clock::now_us());
    sink.publish_combat(ended.as_slice());
    sink.save_fights(i64::MAX);
    sink.drift.finish(clock::now_us());
    sink.drift.flush(&sink.pulls.store, Some(sink.session_id));
    sink.recorder.finish();
    sink.publish_recording();
    sink.outcome.pulls_saved = sink.pulls.saved;
    if ignored > 0 {
        state::lock(&sink.shared).ignored_packets += ignored;
    }
    sink.outcome.error = error;
    sink.outcome
}

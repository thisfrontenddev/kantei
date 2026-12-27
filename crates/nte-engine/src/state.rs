//! State shared between the engine's API and its capture thread.

use std::net::Ipv4Addr;
use std::sync::{Mutex, MutexGuard};

use nte_capture::{Datagram, Transport};
use nte_protocol::Annotation;

use crate::combat::CombatStatus;
use crate::location::Location;
use crate::model::{Mode, PacketSummary, Status};
use crate::ring::Ring;
use crate::stats::StatsAcc;

pub(crate) struct Inner {
    pub epoch: u64,
    pub mode: Mode,
    pub session_id: Option<i64>,
    pub source: Option<String>,
    pub local_ip: Option<Ipv4Addr>,
    pub filtering: bool,
    pub game_pids: Vec<u32>,
    pub started_at_us: Option<i64>,
    pub ignored_packets: u64,
    pub last_error: Option<String>,
    pub combat: CombatStatus,
    pub recording: Option<String>,
    pub location: Option<Location>,
    pub ring: Ring,
    pub stats: StatsAcc,
}

impl Inner {
    pub fn new(ring: Ring) -> Self {
        Self {
            epoch: 0,
            mode: Mode::Idle,
            session_id: None,
            source: None,
            local_ip: None,
            filtering: false,
            game_pids: Vec::new(),
            started_at_us: None,
            ignored_packets: 0,
            last_error: None,
            combat: CombatStatus::default(),
            recording: None,
            location: None,
            ring,
            stats: StatsAcc::default(),
        }
    }

    /// Drop all loaded packets and start a new epoch.
    pub fn reset(&mut self) {
        self.epoch += 1;
        self.mode = Mode::Idle;
        self.session_id = None;
        self.source = None;
        self.local_ip = None;
        self.filtering = false;
        self.game_pids.clear();
        self.started_at_us = None;
        self.ignored_packets = 0;
        self.last_error = None;
        self.combat = CombatStatus::default();
        self.recording = None;
        self.location = None;
        self.ring.clear();
        self.stats = StatsAcc::default();
    }

    fn admit(
        &mut self,
        ts_us: i64,
        datagram: &Datagram<'_>,
        local_ip: Ipv4Addr,
        annotation: Annotation,
    ) {
        let direction = datagram.direction(local_ip);
        let (local, remote) = datagram.endpoints(direction);
        let transport = datagram.transport;
        let len = datagram.payload.len();
        self.stats
            .record(ts_us, direction, transport, local.port(), remote, len);
        self.ring.push(datagram.payload, |id| PacketSummary {
            id,
            ts_us,
            direction,
            transport,
            local_port: local.port(),
            remote: remote.to_string(),
            len: len as u32,
            label: annotation.label,
            strings: annotation.strings,
        });
    }

    pub fn status(&self) -> Status {
        Status {
            mode: self.mode,
            session_id: self.session_id,
            source: self.source.clone(),
            local_ip: self.local_ip.map(|ip| ip.to_string()),
            filtering: self.filtering,
            game_pids: self.game_pids.clone(),
            started_at_us: self.started_at_us,
            last_packet_us: self.stats.last_ts_us,
            ignored_packets: self.ignored_packets,
            last_error: self.last_error.clone(),
            combat: self.combat.clone(),
            recording: self.recording.clone(),
            location: self.location.clone(),
        }
    }
}

/// Lock the shared state. A poisoned lock means a thread panicked mid-update;
/// the data is plain bookkeeping, so carrying on beats taking the app down.
pub(crate) fn lock(shared: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Annotate a datagram (outside the lock) and add it to the ring and statistics.
pub(crate) fn ingest(
    shared: &Mutex<Inner>,
    ts_us: i64,
    datagram: &Datagram<'_>,
    local_ip: Ipv4Addr,
) {
    let annotation = nte_protocol::annotate(datagram.transport == Transport::Udp, datagram.payload);
    lock(shared).admit(ts_us, datagram, local_ip, annotation);
}

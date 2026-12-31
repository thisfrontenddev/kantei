//! Whether the player is in a fight, from the game channel.
//!
//! [`CombatTracker`] is fed every UDP payload of the game, in order, and
//! turns the two signals of [`nte_protocol::combat`] into fights:
//!
//! - The fight state call starts and ends a fight. It is the game's own
//!   notion of being in combat, so nothing is guessed.
//! - A hit report while no fight is on starts one too. That covers a capture
//!   that began mid-fight, and a game update that moved the fight state call.
//!   Such a fight ends when the call says so, or after [`HIT_IDLE_US`]
//!   without a hit report.
//! - A hit report in the [`AFTERMATH_US`] after the call ended a fight
//!   starts nothing: an effect left on the field still ticks then, also
//!   while the player is already leaving an instance.
//!
//! [`Fight::started_by`] says which of the two started each fight. Fights
//! started by hits while the call never appears mean the call has moved.

use std::collections::HashMap;
use std::net::SocketAddrV4;
use std::path::Path;

use nte_protocol::combat::{signal, CombatSignal};
use nte_protocol::unreal::{parse_packet, Assembler, Sender};
use serde::Serialize;
use ts_rs::TS;

use crate::calls::{busiest_flow, find_server, read_udp, Captured};
use crate::engine::EngineError;
use crate::location::{LocationTracker, Place};

/// A fight started by hits ends after this long without a hit report.
pub const HIT_IDLE_US: i64 = 8_000_000;
/// After the fight state call ended a fight, hit reports do not start a new
/// one for this long. In the captures such stray reports came 1.8 to 5.0 s
/// after the end; the soonest real fight noticed by its hits came 9.4 s
/// after one.
pub const AFTERMATH_US: i64 = 6_000_000;
/// Most remote endpoints tracked at once; the game channel is a single one.
const MAX_ENDPOINTS: usize = 4;

/// What told the tracker a fight had started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FightStart {
    /// The game's own fight state call.
    StateCall,
    /// A hit report with no fight on.
    Hits,
}

/// How a fight ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FightEnd {
    /// The game's own fight state call.
    StateCall,
    /// No hit report for [`HIT_IDLE_US`].
    Idle,
    /// The capture ended with the fight still on.
    CaptureEnded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Fight {
    pub started_at_us: i64,
    pub started_by: FightStart,
    pub ended_at_us: Option<i64>,
    pub ended_by: Option<FightEnd>,
    /// Hit reports sent during the fight. One report holds one or more hits.
    pub hit_reports: u32,
    pub first_hit_us: Option<i64>,
    pub last_hit_us: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatEvent {
    Entered(Fight),
    Exited(Fight),
}

/// The live view of combat for front ends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CombatStatus {
    /// The fight in progress, if any.
    pub current: Option<Fight>,
    /// The fight that ended most recently.
    pub last: Option<Fight>,
    /// Fights ended since the capture started.
    pub fights: u32,
    /// How many of those were started by hits, not by the fight state call.
    pub started_by_hits: u32,
}

/// Follows one game session's fights. See the module documentation.
#[derive(Default)]
pub struct CombatTracker {
    assemblers: HashMap<SocketAddrV4, Assembler>,
    status: CombatStatus,
}

impl CombatTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn status(&self) -> &CombatStatus {
        &self.status
    }

    /// Offer one UDP payload the game client sent to `remote`. Payloads that
    /// are not game channel packets are ignored.
    pub fn offer(&mut self, ts_us: i64, remote: SocketAddrV4, payload: &[u8]) -> Vec<CombatEvent> {
        // Only the client's packets carry combat signals.
        if parse_packet(payload, Sender::Client).is_err() {
            return Vec::new();
        }
        if !self.assemblers.contains_key(&remote) && self.assemblers.len() >= MAX_ENDPOINTS {
            self.assemblers.clear();
        }
        let assembler = self.assemblers.entry(remote).or_default();
        let Ok(messages) = assembler.offer(payload, Sender::Client) else {
            return Vec::new();
        };
        let mut events = Vec::new();
        for message in &messages {
            match signal(message) {
                Some(CombatSignal::FightState(true)) => match &mut self.status.current {
                    // A fight noticed by its hits turns out to be a real one.
                    Some(fight) => fight.started_by = FightStart::StateCall,
                    None => events.push(self.enter(ts_us, FightStart::StateCall)),
                },
                Some(CombatSignal::FightState(false)) => {
                    events.extend(self.exit(ts_us, FightEnd::StateCall));
                }
                Some(CombatSignal::HitReport) => {
                    if self.status.current.is_none() && !self.in_aftermath(ts_us) {
                        events.push(self.enter(ts_us, FightStart::Hits));
                    }
                    if let Some(fight) = &mut self.status.current {
                        fight.hit_reports += 1;
                        fight.first_hit_us.get_or_insert(ts_us);
                        fight.last_hit_us = Some(ts_us);
                    }
                }
                None => {}
            }
        }
        events
    }

    /// Call regularly with the current time: ends a fight that was started by
    /// hits once the hits have stopped.
    pub fn tick(&mut self, now_us: i64) -> Option<CombatEvent> {
        let fight = self.status.current?;
        let quiet_since = fight.last_hit_us.unwrap_or(fight.started_at_us);
        if fight.started_by == FightStart::Hits && now_us - quiet_since >= HIT_IDLE_US {
            return self.exit(quiet_since + HIT_IDLE_US, FightEnd::Idle);
        }
        None
    }

    /// The capture is over: end the fight in progress, if any.
    pub fn finish(&mut self, now_us: i64) -> Option<CombatEvent> {
        self.assemblers.clear();
        self.exit(now_us, FightEnd::CaptureEnded)
    }

    /// The fight state call ended a fight less than [`AFTERMATH_US`] ago.
    fn in_aftermath(&self, ts_us: i64) -> bool {
        self.status.last.is_some_and(|last| {
            last.ended_by == Some(FightEnd::StateCall)
                && last
                    .ended_at_us
                    .is_some_and(|ended| ts_us - ended < AFTERMATH_US)
        })
    }

    fn enter(&mut self, ts_us: i64, started_by: FightStart) -> CombatEvent {
        let fight = Fight {
            started_at_us: ts_us,
            started_by,
            ended_at_us: None,
            ended_by: None,
            hit_reports: 0,
            first_hit_us: None,
            last_hit_us: None,
        };
        self.status.current = Some(fight);
        CombatEvent::Entered(fight)
    }

    fn exit(&mut self, ts_us: i64, ended_by: FightEnd) -> Option<CombatEvent> {
        let mut fight = self.status.current.take()?;
        fight.ended_at_us = Some(ts_us);
        fight.ended_by = Some(ended_by);
        self.status.last = Some(fight);
        self.status.fights += 1;
        if fight.started_by == FightStart::Hits {
            self.status.started_by_hits += 1;
        }
        Some(CombatEvent::Exited(fight))
    }
}

/// The fights of a capture file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FightReport {
    /// The server's end of the game channel, when one was found.
    pub server: Option<String>,
    /// Time of the file's first UDP packet, which the CLI counts seconds from.
    pub origin_us: Option<i64>,
    pub fights: Vec<Fight>,
    /// Where each fight started, in the same order, when the capture says.
    pub places: Vec<Option<Place>>,
}

/// Read a capture file and list its fights, oldest first.
pub fn read_fights(path: &Path) -> Result<FightReport, EngineError> {
    let packets = read_udp(path)?;
    let mut report = FightReport {
        server: None,
        origin_us: packets.first().map(|packet| packet.ts_us),
        fights: Vec::new(),
        places: Vec::new(),
    };
    let Some(ends) = busiest_flow(&packets) else {
        return Ok(report);
    };
    let flow: Vec<&Captured> = packets
        .iter()
        .filter(|p| (p.src, p.dst) == ends || (p.dst, p.src) == ends)
        .collect();
    let server = find_server(&flow, ends);
    report.server = Some(server.to_string());

    let mut tracker = CombatTracker::new();
    let mut location = LocationTracker::new();
    // Where the player was when the fight in progress started.
    let mut started_in: Option<Place> = None;
    let mut last_ts = 0;
    for packet in &flow {
        last_ts = packet.ts_us;
        let mut events: Vec<CombatEvent> = tracker.tick(packet.ts_us).into_iter().collect();
        if packet.dst == server {
            events.extend(tracker.offer(packet.ts_us, server, &packet.payload));
        } else {
            location.offer(packet.ts_us, server, &packet.payload);
        }
        let here = || location.current().map(|location| location.place.clone());
        for event in events {
            match event {
                CombatEvent::Entered(_) => started_in = here(),
                CombatEvent::Exited(fight) => {
                    report.fights.push(fight);
                    report.places.push(started_in.take().or_else(here));
                }
            }
        }
    }
    if let Some(CombatEvent::Exited(fight)) = tracker.finish(last_ts) {
        report.fights.push(fight);
        report
            .places
            .push(started_in.or_else(|| location.current().map(|location| location.place.clone())));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use nte_protocol::combat::{synth_fight_state, synth_hit_report};
    use nte_protocol::unreal::{synth_packet, Fragment, SynthBunch};

    use super::*;

    const SERVER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(34, 0, 0, 1), 30_168);
    const SECOND: i64 = 1_000_000;

    struct Client {
        sequence: u16,
        reliable: u16,
    }

    impl Client {
        fn new() -> Self {
            Self {
                sequence: 0,
                reliable: 0,
            }
        }

        fn packet(&mut self, (data, data_bits): (Vec<u8>, usize)) -> Vec<u8> {
            self.sequence += 1;
            self.reliable += 1;
            let bunch = SynthBunch {
                channel: 4,
                reliable: Some(self.reliable),
                data,
                data_bits,
                ..SynthBunch::default()
            };
            synth_packet(Sender::Client, self.sequence, 0, &[bunch])
        }

        fn state(&mut self, entering: bool) -> Vec<u8> {
            self.packet(synth_fight_state(entering))
        }

        fn hit(&mut self) -> Vec<u8> {
            self.packet(synth_hit_report())
        }
    }

    #[test]
    fn the_state_call_starts_and_ends_a_fight() {
        let mut client = Client::new();
        let mut tracker = CombatTracker::new();
        assert!(tracker.offer(SECOND, SERVER, &client.hit()).len() == 1);
        // That fight was started by a hit; end it and start over cleanly.
        tracker.offer(2 * SECOND, SERVER, &client.state(false));
        assert_eq!(tracker.status().started_by_hits, 1);

        let entered = tracker.offer(10 * SECOND, SERVER, &client.state(true));
        let [CombatEvent::Entered(fight)] = entered[..] else {
            panic!("expected one fight to start, got {entered:?}");
        };
        assert_eq!(
            (fight.started_at_us, fight.started_by),
            (10 * SECOND, FightStart::StateCall)
        );
        assert!(tracker.offer(11 * SECOND, SERVER, &client.hit()).is_empty());
        assert!(tracker.offer(12 * SECOND, SERVER, &client.hit()).is_empty());
        // A fight the game declared does not end for lack of hits.
        assert_eq!(tracker.tick(60 * SECOND), None);
        // Entering twice changes nothing.
        assert!(tracker
            .offer(61 * SECOND, SERVER, &client.state(true))
            .is_empty());

        let exited = tracker.offer(62 * SECOND, SERVER, &client.state(false));
        let [CombatEvent::Exited(fight)] = exited[..] else {
            panic!("expected the fight to end, got {exited:?}");
        };
        assert_eq!(fight.ended_at_us, Some(62 * SECOND));
        assert_eq!(fight.ended_by, Some(FightEnd::StateCall));
        assert_eq!(fight.hit_reports, 2);
        assert_eq!(
            (fight.first_hit_us, fight.last_hit_us),
            (Some(11 * SECOND), Some(12 * SECOND))
        );
        assert_eq!(tracker.status().current, None);
        assert_eq!(tracker.status().last, Some(fight));
        assert_eq!(
            (tracker.status().fights, tracker.status().started_by_hits),
            (2, 1)
        );
        // Leaving with no fight on is ignored.
        assert!(tracker
            .offer(63 * SECOND, SERVER, &client.state(false))
            .is_empty());
    }

    #[test]
    fn hits_alone_start_a_fight_that_ends_when_they_stop() {
        let mut client = Client::new();
        let mut tracker = CombatTracker::new();
        let entered = tracker.offer(5 * SECOND, SERVER, &client.hit());
        assert!(
            matches!(entered[..], [CombatEvent::Entered(f)] if f.started_by == FightStart::Hits)
        );
        tracker.offer(9 * SECOND, SERVER, &client.hit());
        assert_eq!(tracker.tick(9 * SECOND + HIT_IDLE_US - 1), None);
        let Some(CombatEvent::Exited(fight)) = tracker.tick(30 * SECOND) else {
            panic!("expected the fight to end");
        };
        // Ended when the quiet period ran out, not when the tracker was asked.
        assert_eq!(fight.ended_at_us, Some(9 * SECOND + HIT_IDLE_US));
        assert_eq!(
            (fight.ended_by, fight.hit_reports),
            (Some(FightEnd::Idle), 2)
        );
    }

    #[test]
    fn a_stray_hit_right_after_a_declared_end_starts_nothing() {
        let mut client = Client::new();
        let mut tracker = CombatTracker::new();
        tracker.offer(SECOND, SERVER, &client.state(true));
        tracker.offer(2 * SECOND, SERVER, &client.hit());
        tracker.offer(10 * SECOND, SERVER, &client.state(false));
        // An effect left on the field ticks once more.
        assert!(tracker
            .offer(10 * SECOND + AFTERMATH_US - 1, SERVER, &client.hit())
            .is_empty());
        assert_eq!(tracker.status().current, None);
        assert_eq!(tracker.status().fights, 1);
        // The game's own call still starts a fight at once.
        assert!(matches!(
            tracker.offer(11 * SECOND, SERVER, &client.state(true))[..],
            [CombatEvent::Entered(_)]
        ));
        tracker.offer(12 * SECOND, SERVER, &client.state(false));
        // Later hits do start one.
        let entered = tracker.offer(12 * SECOND + AFTERMATH_US, SERVER, &client.hit());
        assert!(
            matches!(entered[..], [CombatEvent::Entered(f)] if f.started_by == FightStart::Hits)
        );
        // A fight that ended because its hits stopped has no such pause.
        tracker.tick(60 * SECOND);
        assert_eq!(tracker.status().current, None);
        assert!(!tracker.offer(61 * SECOND, SERVER, &client.hit()).is_empty());
    }

    #[test]
    fn a_fight_noticed_by_hits_is_taken_over_by_the_state_call() {
        let mut client = Client::new();
        let mut tracker = CombatTracker::new();
        tracker.offer(SECOND, SERVER, &client.hit());
        assert!(tracker
            .offer(2 * SECOND, SERVER, &client.state(true))
            .is_empty());
        assert_eq!(tracker.tick(100 * SECOND), None);
        let fight = tracker.status().current.unwrap();
        assert_eq!(
            (fight.started_at_us, fight.started_by),
            (SECOND, FightStart::StateCall)
        );
        let Some(CombatEvent::Exited(fight)) = tracker.finish(120 * SECOND) else {
            panic!("expected the fight to end with the capture");
        };
        assert_eq!(fight.ended_by, Some(FightEnd::CaptureEnded));
        assert_eq!(tracker.finish(121 * SECOND), None);
    }

    #[test]
    fn a_state_call_split_over_two_packets_is_still_read() {
        let (data, data_bits) = synth_fight_state(true);
        let half = |first: bool, start: usize, bits: usize| {
            let mut piece = vec![0u8; bits.div_ceil(8)];
            for bit in 0..bits {
                if (data[(start + bit) / 8] >> ((start + bit) % 8)) & 1 == 1 {
                    piece[bit / 8] |= 1 << (bit % 8);
                }
            }
            SynthBunch {
                channel: 4,
                reliable: Some(1),
                fragment: Some(Fragment {
                    first,
                    last: !first,
                }),
                must_map: false,
                data: piece,
                data_bits: bits,
            }
        };
        let mut tracker = CombatTracker::new();
        let first = synth_packet(Sender::Client, 1, 0, &[half(true, 0, 16)]);
        let second = synth_packet(Sender::Client, 2, 0, &[half(false, 16, data_bits - 16)]);
        assert!(tracker.offer(SECOND, SERVER, &first).is_empty());
        assert_eq!(tracker.offer(SECOND, SERVER, &second).len(), 1);
    }

    #[test]
    fn other_traffic_is_ignored() {
        let mut tracker = CombatTracker::new();
        assert!(tracker.offer(SECOND, SERVER, &[]).is_empty());
        assert!(tracker
            .offer(SECOND, SERVER, &[0x17, 0x03, 0x03, 0x00, 0x20, 0xaa, 0xbb])
            .is_empty());
        // The server's packets do not parse as the client's.
        let from_server = synth_packet(Sender::Server, 1, 0, &[]);
        assert!(tracker.offer(SECOND, SERVER, &from_server).is_empty());
        assert_eq!(tracker.status(), &CombatStatus::default());
    }
}

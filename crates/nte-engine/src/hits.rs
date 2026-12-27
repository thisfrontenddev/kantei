//! The hits of a fight: who hit whom, for how much, and what was left.
//!
//! [`HitTracker`] is fed every UDP payload of the game channel, in order and
//! from both ends. It pairs each hit report of the client with the server's
//! answer (see [`nte_protocol::hits`]) and turns every target of an answer
//! into one [`Hit`]. The damage and the health left are the server's; the
//! target's maximum health and the damage the client worked out come from
//! the report, when the two list the same number of hits.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use nte_protocol::hits::{read, HitMessage, HitReport};
use nte_protocol::unreal::{parse_packet, Assembler, Sender};
use serde::Serialize;

pub use nte_protocol::hits::Unit;

use crate::calls::{busiest_flow, find_server, read_udp, Captured};
use crate::engine::EngineError;

/// Reports kept while waiting for their answer. The server answers within a
/// fraction of a second; a report this far back was never answered.
const MAX_PENDING: usize = 256;

/// One hit on one target, as the server applied it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    /// When the server's answer was captured.
    pub at_us: i64,
    /// The request number the client and the server used for this exchange.
    pub request: u32,
    pub attacker: Unit,
    pub target: Unit,
    /// Health taken from the target: the number the game shows. Negative
    /// when the target gained health.
    pub damage: i64,
    /// The target's health afterwards; 0 when this hit defeated it.
    pub health_left: f32,
    pub defeated: bool,
    /// The damage the client worked out before the server applied its own.
    pub claimed: Option<f32>,
    pub max_health: Option<f32>,
    /// The values of the answer's other changes, whose meaning is unknown.
    pub other_changes: Vec<i32>,
    /// The server's clock, in seconds.
    pub server_seconds: f64,
}

impl Hit {
    /// The target hit itself. The game does this, for the target's whole
    /// health, to remove what is left of an encounter; it is not damage
    /// anybody dealt.
    pub fn by_itself(&self) -> bool {
        self.attacker == self.target
    }
}

/// What a [`HitTracker`] has seen, beside the hits themselves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitCounts {
    pub reports: u32,
    pub answers: u32,
    /// Answers whose report was not captured.
    pub answers_without_report: u32,
    /// Answers that list a different number of hits than their report, so
    /// the report's numbers could not be matched to targets.
    pub count_mismatches: u32,
    /// Records without changes: notices that a target was removed.
    pub removals: u32,
}

/// Follows one game session's hits. See the module documentation.
#[derive(Default)]
pub struct HitTracker {
    assembler: Assembler,
    pending: HashMap<u32, HitReport>,
    order: VecDeque<u32>,
    counts: HitCounts,
}

impl HitTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn counts(&self) -> HitCounts {
        self.counts
    }

    /// Offer one UDP payload of the game channel, sent by `sender`. Payloads
    /// that are not game channel packets are ignored.
    pub fn offer(&mut self, ts_us: i64, sender: Sender, payload: &[u8]) -> Vec<Hit> {
        if parse_packet(payload, sender).is_err() {
            return Vec::new();
        }
        let Ok(messages) = self.assembler.offer(payload, sender) else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        for message in &messages {
            for found in read(message) {
                match found {
                    HitMessage::Report(report) => self.remember(report),
                    HitMessage::Answer(answer) => {
                        self.counts.answers += 1;
                        // The report lists its hits in the answer's order.
                        let claims = match self.pending.remove(&answer.request) {
                            Some(report) if report.claims.len() == answer.hits.len() => {
                                Some(report.claims)
                            }
                            Some(_) => {
                                self.counts.count_mismatches += 1;
                                None
                            }
                            None => {
                                self.counts.answers_without_report += 1;
                                None
                            }
                        };
                        for (index, record) in answer.hits.iter().enumerate() {
                            let Some(change) = record.health_change() else {
                                self.counts.removals += 1;
                                continue;
                            };
                            let claim = claims.as_ref().map(|claims| claims[index]);
                            hits.push(Hit {
                                at_us: ts_us,
                                request: answer.request,
                                attacker: answer.attacker.clone(),
                                target: record.target.clone(),
                                damage: -i64::from(change),
                                health_left: if record.defeated() {
                                    0.0
                                } else {
                                    record.health_left
                                },
                                defeated: record.defeated(),
                                claimed: claim.map(|claim| claim.damage),
                                max_health: claim.map(|claim| claim.max_health),
                                other_changes: record
                                    .changes
                                    .iter()
                                    .filter(|change| change.key != nte_protocol::hits::HEALTH_KEY)
                                    .map(|change| change.value)
                                    .collect(),
                                server_seconds: answer.server_seconds,
                            });
                        }
                    }
                }
            }
        }
        hits
    }

    fn remember(&mut self, report: HitReport) {
        self.counts.reports += 1;
        if self
            .pending
            .insert(report.request, report.clone())
            .is_none()
        {
            self.order.push_back(report.request);
        }
        while self.order.len() > MAX_PENDING {
            if let Some(oldest) = self.order.pop_front() {
                self.pending.remove(&oldest);
            }
        }
    }
}

/// The hits of a capture file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitList {
    /// The server's end of the game channel, when one was found.
    pub server: Option<String>,
    /// Time of the file's first UDP packet, which the CLI counts seconds from.
    pub origin_us: Option<i64>,
    pub hits: Vec<Hit>,
    pub counts: HitCounts,
}

/// Read a capture file and list its hits, oldest first.
pub fn read_hits(path: &Path) -> Result<HitList, EngineError> {
    let packets = read_udp(path)?;
    let mut list = HitList {
        server: None,
        origin_us: packets.first().map(|packet| packet.ts_us),
        hits: Vec::new(),
        counts: HitCounts::default(),
    };
    let Some(ends) = busiest_flow(&packets) else {
        return Ok(list);
    };
    let flow: Vec<&Captured> = packets
        .iter()
        .filter(|p| (p.src, p.dst) == ends || (p.dst, p.src) == ends)
        .collect();
    let server = find_server(&flow, ends);
    list.server = Some(server.to_string());
    let mut tracker = HitTracker::new();
    for packet in &flow {
        let sender = if packet.dst == server {
            Sender::Client
        } else {
            Sender::Server
        };
        list.hits
            .extend(tracker.offer(packet.ts_us, sender, &packet.payload));
    }
    list.counts = tracker.counts();
    Ok(list)
}

#[cfg(test)]
mod tests {
    use nte_protocol::hits::{
        synth_answer, synth_report, Change, Claim, HitAnswer, HitRecord, HEALTH_KEY,
    };
    use nte_protocol::unreal::{synth_call_block, synth_packet, SynthBunch};

    use super::*;

    /// Packets of both ends of one session, numbered as the game numbers them.
    struct Session {
        sequence: [u16; 2],
        reliable: [u16; 2],
    }

    impl Session {
        fn new() -> Self {
            Self {
                sequence: [0; 2],
                reliable: [0; 2],
            }
        }

        fn packet(&mut self, sender: Sender, call: u32, arguments: (Vec<u8>, usize)) -> Vec<u8> {
            let end = usize::from(sender == Sender::Server);
            self.sequence[end] += 1;
            self.reliable[end] += 1;
            let (data, data_bits) = synth_call_block(256, &[(call, &arguments.0, arguments.1)]);
            let bunch = SynthBunch {
                channel: 3,
                reliable: Some(self.reliable[end]),
                data,
                data_bits,
                ..SynthBunch::default()
            };
            synth_packet(sender, self.sequence[end], 0, &[bunch])
        }
    }

    fn character(id: &str) -> Unit {
        Unit::Character { id: id.to_owned() }
    }

    fn monster(member: i32) -> Unit {
        Unit::Entity {
            id: [7, 8, 9, 10],
            group: 0,
            member,
            extra: 0,
        }
    }

    fn record(target: Unit, health_left: f32, state: u32, change: Option<i32>) -> HitRecord {
        HitRecord {
            target,
            health_left,
            state,
            flag: 1,
            changes: change
                .map(|value| {
                    vec![
                        Change {
                            key: HEALTH_KEY,
                            value,
                        },
                        Change {
                            key: 1055,
                            value: 4,
                        },
                    ]
                })
                .unwrap_or_default(),
        }
    }

    fn answer(request: u32, attacker: Unit, hits: Vec<HitRecord>) -> HitAnswer {
        HitAnswer {
            request,
            attacker,
            hits,
            effects: Vec::new(),
            server_seconds: 100.0,
            tail_flags: 0,
            tail_name: None,
        }
    }

    fn claim(damage: f32, max_health: f32) -> Claim {
        Claim {
            damage,
            health_before: max_health,
            max_health,
        }
    }

    #[test]
    fn a_report_and_its_answer_make_one_hit_per_target() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let report = HitReport {
            request: 5,
            claims: vec![claim(49.0, 1000.0), claim(300.0, 2000.0)],
        };
        let sent = session.packet(Sender::Client, 101, synth_report(&report));
        assert!(tracker.offer(1, Sender::Client, &sent).is_empty());

        let answered = answer(
            5,
            character("1036"),
            vec![
                record(monster(0), 506.0, 0, Some(-494)),
                record(monster(1), 1.0, 1, Some(-300)),
            ],
        );
        let received = session.packet(Sender::Server, 150, synth_answer(&answered));
        let hits = tracker.offer(2, Sender::Server, &received);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            hits[0],
            Hit {
                at_us: 2,
                request: 5,
                attacker: character("1036"),
                target: monster(0),
                damage: 494,
                health_left: 506.0,
                defeated: false,
                claimed: Some(49.0),
                max_health: Some(1000.0),
                other_changes: vec![4],
                server_seconds: 100.0,
            }
        );
        assert_eq!(
            (hits[1].damage, hits[1].health_left, hits[1].defeated),
            (300, 0.0, true)
        );
        assert_eq!(
            tracker.counts(),
            HitCounts {
                reports: 1,
                answers: 1,
                ..HitCounts::default()
            }
        );
    }

    #[test]
    fn an_answer_alone_still_gives_the_hit() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        let answered = answer(
            9,
            character("1078"),
            vec![record(monster(2), 10.0, 0, Some(-7))],
        );
        let received = session.packet(Sender::Server, 150, synth_answer(&answered));
        let hits = tracker.offer(1, Sender::Server, &received);
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].claimed, hits[0].max_health), (None, None));
        assert_eq!(tracker.counts().answers_without_report, 1);
    }

    #[test]
    fn removal_notices_and_mismatched_reports_are_counted_not_guessed() {
        let mut session = Session::new();
        let mut tracker = HitTracker::new();
        // The report claims two hits, the server answers one.
        let report = HitReport {
            request: 3,
            claims: vec![claim(1.0, 10.0), claim(2.0, 20.0)],
        };
        let sent = session.packet(Sender::Client, 101, synth_report(&report));
        tracker.offer(1, Sender::Client, &sent);
        let answered = answer(
            3,
            character("1036"),
            vec![record(monster(0), 8.0, 0, Some(-2))],
        );
        let received = session.packet(Sender::Server, 150, synth_answer(&answered));
        let hits = tracker.offer(2, Sender::Server, &received);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].claimed, None);

        let removal = answer(4, monster(0), vec![record(monster(0), 0.0, 2, None)]);
        let received = session.packet(Sender::Server, 150, synth_answer(&removal));
        assert!(tracker.offer(3, Sender::Server, &received).is_empty());
        let counts = tracker.counts();
        assert_eq!((counts.count_mismatches, counts.removals), (1, 1));
    }
}

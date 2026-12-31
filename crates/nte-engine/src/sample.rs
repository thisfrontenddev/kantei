//! Synthetic traffic for trying the tools without the game running.
//!
//! **None of this is real game data.** Payloads are pseudo-random bytes. A few
//! packets embed Unreal-style strings at odd bit offsets so the string scanner
//! has something to find: two names that have been observed on the wire by the
//! community (`CardPool_NewRole`, `FGashaponLotteryRecordData`) and several
//! invented ones prefixed `Sample_`. In the middle, one fight is written the
//! way the game writes it (see [`nte_protocol::combat`], [`nte_protocol::skills`]
//! and [`nte_protocol::hits`]): the fight state call, a skill call and a hit
//! report with its answer every third of a second. [`frames_with`] writes it
//! with a call number moved, as a game update moves one, for trying the drift
//! reports ([`crate::drift`]). The output is deterministic.

use std::fs::File;
use std::io::{self, BufWriter};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;

use nte_capture::packet::{build_tcp_ipv4, build_udp_ipv4};
use nte_capture::pcap::PcapWriter;
use nte_protocol::bits::BitWriter;
use nte_protocol::combat::FIGHT_STATE_CALL;
use nte_protocol::hits::{
    synth_answer, synth_report, Change, Claim, HitAnswer, HitRecord, HitReport, Unit, HEALTH_KEY,
};
use nte_protocol::known::synth_pull_history_request;
use nte_protocol::skills::{synth_skill_use, START_CALL};
use nte_protocol::unreal::{
    synth_call_block, synth_packet, synth_part_call_block, Sender, SynthBunch,
};

/// Shown as the capture source when sample data is loaded.
pub const SOURCE_NAME: &str = "sample";

/// 2026-12-27 12:00:00 UTC.
const START_US: i64 = 1_798_372_800_000_000;
const TICK_US: i64 = 33_333;
const TICKS: i64 = 900;

const CLIENT_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 50);
// 203.0.113.0/24 is reserved for documentation; these are not real servers.
const GAME_SERVER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 10), 20_001);
const WEB_SERVER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 20), 443);
const GAME_CLIENT: SocketAddrV4 = SocketAddrV4::new(CLIENT_IP, 51_820);
const WEB_CLIENT: SocketAddrV4 = SocketAddrV4::new(CLIENT_IP, 50_123);

/// The fight: from this tick to [`FIGHT_END`], a skill call, a hit report
/// and its answer every [`HIT_EVERY`] ticks.
const FIGHT_START: i64 = 400;
const FIGHT_END: i64 = 520;
const HIT_EVERY: i64 = 10;
/// The part of the character that casts, and its channel.
const PART: u32 = 412;
const PART_CHANNEL: u32 = 12;
/// The channel hit reports and answers travel on, and the number of the
/// call that carries them (any below 230 reads the same way).
const HIT_CHANNEL: u32 = 3;
const HIT_CALL: u32 = 101;
/// Every this many ticks, both ends send a small call, as the game channel
/// never falls silent. The readers tell the server's end by them.
const KEEPALIVE_EVERY: i64 = 4;
const KEEPALIVE_CALL: u32 = 500;
/// A made-up ability number, and an effect number that `effects.json`
/// names, so that the sample's hits read as the player's own.
const ABILITY: u32 = 12_000;
const EFFECT: u32 = 1;
/// The character that fights: Zankou.
const CHARACTER: &str = "1036";

/// A call number moved, as a game update moves one: `(from, to)`. The
/// numbers [`frames_with`] knows are [`FIGHT_STATE_CALL`] and [`START_CALL`].
pub type Move = (u32, u32);

const NAMES: [&str; 5] = [
    "Sample_DamageEvent",
    "Sample_SkillCast",
    "Sample_BuffApplied",
    "Sample_EnemySpawn",
    "FGashaponLotteryRecordData",
];

/// Small deterministic generator (64-bit LCG, high bits used).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 32) as u32
    }

    fn below(&mut self, bound: u32) -> u32 {
        self.next() % bound
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() >> 8) as u8).collect()
    }
}

/// A payload with `text` embedded as an FString `shift` bits into a byte.
fn payload_with_string(rng: &mut Lcg, text: &str, shift: u8) -> Vec<u8> {
    let mut writer = BitWriter::new();
    writer.write_bytes(&rng.bytes(12));
    writer.write_bits(u64::from(rng.next()), shift);
    writer.write_fstring(text);
    writer.write_bytes(&rng.bytes(24));
    writer.into_bytes()
}

/// One end of the game channel: its packets are numbered as the game
/// numbers them.
struct Peer {
    sender: Sender,
    sequence: u16,
    reliable: u16,
}

impl Peer {
    fn new(sender: Sender) -> Self {
        Self {
            sender,
            sequence: 0,
            reliable: 0,
        }
    }

    /// A packet with one reliable bunch on `channel` holding `block`.
    fn packet(&mut self, channel: u32, (data, data_bits): (Vec<u8>, usize)) -> Vec<u8> {
        self.sequence += 1;
        self.reliable += 1;
        let bunch = SynthBunch {
            channel,
            reliable: Some(self.reliable),
            data,
            data_bits,
            ..SynthBunch::default()
        };
        synth_packet(self.sender, self.sequence, 0, &[bunch])
    }
}

/// The game channel's messages of the fight, written as the game writes
/// them, with the call numbers `moves` names moved.
struct Fight {
    client: Peer,
    server: Peer,
    request: u32,
    state_call: u32,
    start_call: u32,
}

impl Fight {
    fn new(moves: &[Move]) -> Self {
        let moved = |call: u32| {
            moves
                .iter()
                .find(|(from, _)| *from == call)
                .map_or(call, |(_, to)| *to)
        };
        Self {
            client: Peer::new(Sender::Client),
            server: Peer::new(Sender::Server),
            request: 7_000,
            state_call: moved(FIGHT_STATE_CALL),
            start_call: moved(START_CALL),
        }
    }

    /// A small call from each end, outside of what the readers look for.
    fn keepalive(&mut self, tick: i64) -> (Vec<u8>, Vec<u8>) {
        let beat = [(tick % 251) as u8];
        let client = synth_call_block(900, &[(KEEPALIVE_CALL, &beat, 8)]);
        let server = synth_call_block(256, &[(KEEPALIVE_CALL % 256, &beat, 8)]);
        (self.client.packet(4, client), self.server.packet(4, server))
    }

    /// The client tells the server it entered or left a fight.
    fn state(&mut self, entering: bool) -> Vec<u8> {
        let block = synth_call_block(900, &[(self.state_call, &[u8::from(entering)], 1)]);
        self.client.packet(4, block)
    }

    /// The character starts an animation that has one section.
    fn skill(&mut self) -> Vec<u8> {
        let (arguments, bits) = synth_skill_use(ABILITY, None);
        let block = synth_part_call_block(PART, 100, &[(self.start_call, &arguments, bits)]);
        self.client.packet(PART_CHANNEL, block)
    }

    /// The client reports one hit; the server's answer follows.
    fn hit(&mut self, damage: f32, health_before: f32) -> (Vec<u8>, Vec<u8>) {
        self.request += 1;
        let report = HitReport {
            request: self.request,
            claims: vec![Claim {
                damage,
                health_before,
                max_health: 10_000.0,
                critical_factor: Some(1.0),
                element: Some(2),
            }],
            effects: vec![EFFECT],
        };
        let (data, bits) = synth_report(&report);
        let sent = self.client.packet(
            HIT_CHANNEL,
            synth_call_block(256, &[(HIT_CALL, &data, bits)]),
        );
        let answer = HitAnswer {
            request: self.request,
            attacker: Unit::Character {
                id: CHARACTER.to_owned(),
            },
            hits: vec![HitRecord {
                target: Unit::Entity {
                    id: [7, 8, 9, 10],
                    group: 0,
                    member: 0,
                    extra: 0,
                },
                health_left: health_before - damage,
                state: 0,
                flag: 1,
                changes: vec![Change {
                    key: HEALTH_KEY,
                    value: -(damage as i32),
                }],
            }],
            effects: Vec::new(),
            server_seconds: 100.0 + f64::from(self.request - 7_000),
            tail_flags: 0,
            tail_name: None,
        };
        let (data, bits) = synth_answer(&answer);
        let answered = self.server.packet(
            HIT_CHANNEL,
            synth_call_block(256, &[(HIT_CALL, &data, bits)]),
        );
        (sent, answered)
    }
}

/// `(timestamp in µs, IPv4 frame)` pairs in chronological order.
pub fn frames() -> Vec<(i64, Vec<u8>)> {
    frames_with(&[])
}

/// [`frames`] with the call numbers `moves` names written under their new
/// numbers, as after a game update that moved them. With none, the same
/// as [`frames`].
pub fn frames_with(moves: &[Move]) -> Vec<(i64, Vec<u8>)> {
    let mut rng = Lcg(0x4e54_455f_5341_4d50);
    let mut frames = Vec::new();
    let mut fight = Fight::new(moves);
    let mut health = 10_000.0;

    for tick in 0..TICKS {
        let ts = START_US + tick * TICK_US;

        // Client input / acknowledgements.
        let outbound_len = 24 + rng.below(64) as usize;
        let outbound = rng.bytes(outbound_len);
        frames.push((ts, build_udp_ipv4(GAME_CLIENT, GAME_SERVER, &outbound)));

        // Server state updates, with a burst in the middle to mimic a fight.
        let burst = if (400..520).contains(&tick) { 3 } else { 1 };
        for index in 0..burst {
            let inbound = if tick % 45 == 7 && index == 0 {
                let name = NAMES[rng.below(NAMES.len() as u32) as usize];
                let shift = rng.below(8) as u8;
                payload_with_string(&mut rng, name, shift)
            } else {
                let inbound_len = 60 + rng.below(600) as usize;
                rng.bytes(inbound_len)
            };
            frames.push((
                ts + 4_000 + index * 900,
                build_udp_ipv4(GAME_SERVER, GAME_CLIENT, &inbound),
            ));
        }

        // The game channel itself, which the readers follow: small calls
        // both ways all along.
        if tick % KEEPALIVE_EVERY == 2 {
            let (client, server) = fight.keepalive(tick);
            frames.push((ts + 500, build_udp_ipv4(GAME_CLIENT, GAME_SERVER, &client)));
            frames.push((
                ts + 6_000,
                build_udp_ipv4(GAME_SERVER, GAME_CLIENT, &server),
            ));
        }

        // The fight, as the game writes it: the state call brackets it, and
        // a skill call, a hit report and its answer repeat inside it.
        if tick == FIGHT_START {
            frames.push((
                ts + 1_000,
                build_udp_ipv4(GAME_CLIENT, GAME_SERVER, &fight.state(true)),
            ));
        }
        if (FIGHT_START..FIGHT_END).contains(&tick) && (tick - FIGHT_START) % HIT_EVERY == 5 {
            frames.push((
                ts + 1_000,
                build_udp_ipv4(GAME_CLIENT, GAME_SERVER, &fight.skill()),
            ));
            let damage = 100.0 + f32::from((tick % 7) as u8) * 10.0;
            let (report, answer) = fight.hit(damage, health);
            health -= damage;
            frames.push((
                ts + 2_000,
                build_udp_ipv4(GAME_CLIENT, GAME_SERVER, &report),
            ));
            frames.push((
                ts + 3_000,
                build_udp_ipv4(GAME_SERVER, GAME_CLIENT, &answer),
            ));
        }
        if tick == FIGHT_END {
            frames.push((
                ts + 1_000,
                build_udp_ipv4(GAME_CLIENT, GAME_SERVER, &fight.state(false)),
            ));
        }

        // Opening a pull-history page: a recognizable request and a reply that
        // names the banner, as the real client does.
        if tick == 300 {
            let request = synth_pull_history_request(8, 1);
            frames.push((
                ts + 9_000,
                build_udp_ipv4(GAME_CLIENT, GAME_SERVER, &request),
            ));
        }
        if tick == 302 {
            let reply = payload_with_string(&mut rng, "CardPool_NewRole", 2);
            frames.push((ts + 9_000, build_udp_ipv4(GAME_SERVER, GAME_CLIENT, &reply)));
        }

        // Occasional HTTPS-like exchange (launcher / web view traffic).
        if tick % 150 == 20 {
            let request = rng.bytes(180);
            let response = rng.bytes(900);
            frames.push((
                ts + 12_000,
                build_tcp_ipv4(WEB_CLIENT, WEB_SERVER, 0x18, &request),
            ));
            frames.push((
                ts + 31_000,
                build_tcp_ipv4(WEB_SERVER, WEB_CLIENT, 0x18, &response),
            ));
        }
    }

    frames.sort_by_key(|(ts, _)| *ts);
    frames
}

/// Write the sample as a pcap file, with the call numbers `moves` names
/// moved; returns the number of packets written.
pub fn write_pcap(path: &Path, moves: &[Move]) -> io::Result<usize> {
    let frames = frames_with(moves);
    if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut writer = PcapWriter::new(BufWriter::new(File::create(path)?))?;
    for (ts_us, frame) in &frames {
        writer.write_packet(*ts_us, frame)?;
    }
    writer.flush()?;
    Ok(frames.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nte_capture::parse_ipv4;

    #[test]
    fn is_deterministic_and_ordered() {
        let first = frames();
        assert_eq!(first, frames());
        assert!(first.len() > 2_000);
        assert!(first.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        assert!(first.iter().all(|(_, frame)| parse_ipv4(frame).is_ok()));
    }

    #[test]
    fn spans_thirty_seconds() {
        let frames = frames();
        let span = frames.last().unwrap().0 - frames.first().unwrap().0;
        assert!((29_000_000..31_000_000).contains(&span));
    }

    /// The fight is read the way a real one is, by every reader.
    #[test]
    fn the_fight_is_read_as_the_game_wrote_it() {
        let dir = std::env::temp_dir().join(format!("nte-sample-fight-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.pcap");
        write_pcap(&path, &[]).unwrap();

        let fights = crate::read_fights(&path).unwrap();
        assert_eq!(fights.fights.len(), 1);
        let fight = fights.fights[0];
        assert_eq!(fight.started_by, crate::FightStart::StateCall);
        assert_eq!(fight.ended_by, Some(crate::FightEnd::StateCall));
        assert_eq!(fight.hit_reports, 12);

        let hits = crate::read_hits(&path).unwrap();
        assert_eq!(hits.hits.len(), 12);
        assert_eq!(hits.counts.skill_uses, 12);
        assert_eq!(hits.counts.count_mismatches, 0);
        assert_eq!(hits.counts.answers_without_report, 0);
        assert!(hits.hits.iter().all(|hit| hit.effect == Some(EFFECT)));
        assert!(hits.hits.iter().all(|hit| hit.skill.is_some()));

        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_moved_call_is_written_under_its_new_number() {
        let same = frames_with(&[(FIGHT_STATE_CALL, FIGHT_STATE_CALL)]);
        assert_eq!(same, frames());
        let moved = frames_with(&[(FIGHT_STATE_CALL, FIGHT_STATE_CALL + 1)]);
        assert_eq!(moved.len(), frames().len());
        assert_ne!(moved, frames());
    }
}

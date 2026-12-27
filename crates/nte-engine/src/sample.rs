//! Synthetic traffic for trying the tools without the game running.
//!
//! **None of this is real game data.** Payloads are pseudo-random bytes. A few
//! packets embed Unreal-style strings at odd bit offsets so the string scanner
//! has something to find: two names that have been observed on the wire by the
//! community (`CardPool_NewRole`, `FGashaponLotteryRecordData`) and several
//! invented ones prefixed `Sample_`. The output is deterministic.

use std::fs::File;
use std::io::{self, BufWriter};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;

use nte_capture::packet::{build_tcp_ipv4, build_udp_ipv4};
use nte_capture::pcap::PcapWriter;
use nte_protocol::bits::BitWriter;
use nte_protocol::known::synth_pull_history_request;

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

/// `(timestamp in µs, IPv4 frame)` pairs in chronological order.
pub fn frames() -> Vec<(i64, Vec<u8>)> {
    let mut rng = Lcg(0x4e54_455f_5341_4d50);
    let mut frames = Vec::new();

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

/// Write the sample as a pcap file; returns the number of packets written.
pub fn write_pcap(path: &Path) -> io::Result<usize> {
    let frames = frames();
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
}

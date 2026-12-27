//! A capture's remote calls: what the game and its server asked of each
//! other, counted per channel. This is a reverse-engineering view. It names
//! nothing, because call numbers belong to one game build, but it shows which
//! calls fire when the player does something, which is where decoding starts.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::net::SocketAddrV4;
use std::path::Path;

use nte_capture::pcap::PcapReader;
use nte_capture::{parse_ipv4, Transport};
use nte_protocol::unreal::{calls, content_blocks, Assembler, Block, Message, Sender};
use serde::Serialize;

use crate::engine::EngineError;

/// Widest call number tried when fitting a channel's blocks.
const MAX_INDEX_BITS: u32 = 16;
/// Blocks of a group tried against each candidate count of calls; the best
/// count is then checked against all of them.
const FIT_SAMPLE: usize = 400;
/// Packets tried each way round to tell the server's end of the flow.
const ORIENTATION_SAMPLE: usize = 400;
/// Most common argument sizes kept per call.
const SIZES_KEPT: usize = 3;

/// One kind of call seen on a channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallKind {
    pub index: u32,
    pub count: usize,
    /// The most common argument lengths in bits, each with how often it occurred.
    pub sizes: Vec<(usize, usize)>,
}

/// The calls one end sent to one actor, or to one part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallGroup {
    pub sender: Sender,
    pub channel: u32,
    pub part: Option<u32>,
    /// Blocks seen that hold calls only.
    pub blocks: usize,
    /// The receiving class's count of calls and properties, which sets how
    /// call numbers are written. It is not sent: this is the range of counts
    /// under which the most blocks divide exactly.
    pub limit_min: u32,
    pub limit_max: u32,
    /// How many of `blocks` divide exactly under those counts.
    pub fitted: usize,
    pub calls: Vec<CallKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallReport {
    /// The server's end of the game channel, when one was found.
    pub server: Option<String>,
    /// Packets on the game channel, and how many of them split exactly.
    pub packets: usize,
    pub framed: usize,
    /// Whole messages inside the requested time window.
    pub messages: usize,
    /// Blocks in the window that start with replicated properties, which are
    /// not decoded.
    pub property_blocks: usize,
    pub groups: Vec<CallGroup>,
}

/// Who sent a block and what it is for: sender, channel and part.
type Target = (Sender, u32, Option<u32>);

pub(crate) struct Captured {
    pub ts_us: i64,
    pub src: SocketAddrV4,
    pub dst: SocketAddrV4,
    pub payload: Vec<u8>,
}

/// Every UDP datagram of a capture file, in order.
pub(crate) fn read_udp(path: &Path) -> Result<Vec<Captured>, EngineError> {
    let mut reader = PcapReader::new(BufReader::new(File::open(path)?))?;
    let linktype = reader.linktype();
    let mut packets = Vec::new();
    while let Some(record) = reader.next_record()? {
        let Some(frame) = record.ip_frame(linktype) else {
            continue;
        };
        if let Ok(datagram) = parse_ipv4(frame) {
            if datagram.transport == Transport::Udp {
                packets.push(Captured {
                    ts_us: record.ts_us,
                    src: datagram.src,
                    dst: datagram.dst,
                    payload: datagram.payload.to_vec(),
                });
            }
        }
    }
    Ok(packets)
}

/// The two ends of the flow that carried the most bytes.
pub(crate) fn busiest_flow(packets: &[Captured]) -> Option<(SocketAddrV4, SocketAddrV4)> {
    let mut bytes: BTreeMap<(SocketAddrV4, SocketAddrV4), usize> = BTreeMap::new();
    for packet in packets {
        let key = if packet.src <= packet.dst {
            (packet.src, packet.dst)
        } else {
            (packet.dst, packet.src)
        };
        *bytes.entry(key).or_default() += packet.payload.len();
    }
    bytes
        .into_iter()
        .max_by_key(|&(_, total)| total)
        .map(|(flow, _)| flow)
}

/// Which end of the flow is the server: the one whose packets split exactly
/// when read as the server's. Only the server's packets carry a frame time,
/// so the wrong way round fails on most of them.
pub(crate) fn find_server(
    packets: &[&Captured],
    ends: (SocketAddrV4, SocketAddrV4),
) -> SocketAddrV4 {
    let score = |server: SocketAddrV4| {
        packets
            .iter()
            .take(ORIENTATION_SAMPLE)
            .filter(|packet| {
                let sender = if packet.src == server {
                    Sender::Server
                } else {
                    Sender::Client
                };
                nte_protocol::unreal::parse_packet(&packet.payload, sender).is_ok()
            })
            .count()
    };
    if score(ends.1) > score(ends.0) {
        ends.1
    } else {
        ends.0
    }
}

/// Count the remote calls in a capture file. `window` limits the result to
/// messages captured between two times, in seconds from the file's first UDP
/// packet; packets outside it are still read, so split messages stay whole.
pub fn read_calls(path: &Path, window: Option<(f64, f64)>) -> Result<CallReport, EngineError> {
    let packets = read_udp(path)?;
    let mut report = CallReport {
        server: None,
        packets: 0,
        framed: 0,
        messages: 0,
        property_blocks: 0,
        groups: Vec::new(),
    };
    let Some(ends) = busiest_flow(&packets) else {
        return Ok(report);
    };
    let origin = packets[0].ts_us;
    let flow: Vec<&Captured> = packets
        .iter()
        .filter(|p| (p.src, p.dst) == ends || (p.dst, p.src) == ends)
        .collect();
    let server = find_server(&flow, ends);
    report.server = Some(server.to_string());
    report.packets = flow.len();

    let mut assembler = Assembler::new();
    let mut messages: Vec<Message> = Vec::new();
    for packet in &flow {
        let sender = if packet.src == server {
            Sender::Server
        } else {
            Sender::Client
        };
        let Ok(done) = assembler.offer(&packet.payload, sender) else {
            continue;
        };
        report.framed += 1;
        let seconds = (packet.ts_us - origin) as f64 / 1_000_000.0;
        if window.is_none_or(|(from, to)| seconds >= from && seconds <= to) {
            messages.extend(done);
        }
    }
    report.messages = messages.len();

    let mut groups: BTreeMap<Target, Vec<(usize, Block)>> = BTreeMap::new();
    for (at, message) in messages.iter().enumerate() {
        for block in content_blocks(message).unwrap_or_default() {
            if block.has_properties {
                report.property_blocks += 1;
            } else {
                groups
                    .entry((message.sender, message.channel, block.part))
                    .or_default()
                    .push((at, block));
            }
        }
    }
    for ((sender, channel, part), blocks) in groups {
        let (limit_min, limit_max) = fit_limit(&messages, &blocks);
        let fitted = blocks
            .iter()
            .filter(|(at, block)| calls(&messages[*at], block, limit_max).is_some())
            .count();
        let mut kinds: BTreeMap<u32, BTreeMap<usize, usize>> = BTreeMap::new();
        for (at, block) in &blocks {
            for call in calls(&messages[*at], block, limit_max).unwrap_or_default() {
                *kinds
                    .entry(call.index)
                    .or_default()
                    .entry(call.bits)
                    .or_default() += 1;
            }
        }
        let mut kinds: Vec<CallKind> = kinds
            .into_iter()
            .map(|(index, sizes)| {
                let count = sizes.values().sum();
                let mut sizes: Vec<(usize, usize)> = sizes.into_iter().collect();
                sizes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                sizes.truncate(SIZES_KEPT);
                CallKind {
                    index,
                    count,
                    sizes,
                }
            })
            .collect();
        kinds.sort_by(|a, b| b.count.cmp(&a.count).then(a.index.cmp(&b.index)));
        report.groups.push(CallGroup {
            sender,
            channel,
            part,
            blocks: blocks.len(),
            limit_min,
            limit_max,
            fitted,
            calls: kinds,
        });
    }
    report
        .groups
        .sort_by_key(|group| std::cmp::Reverse(group.blocks));
    Ok(report)
}

/// The range of call counts under which the most of a group's blocks divide
/// exactly. A power of two is found first, then every count around it: a
/// count that is not a power of two writes its highest numbers one bit
/// shorter, so only the exact range fits every block.
fn fit_limit(messages: &[Message], blocks: &[(usize, Block)]) -> (u32, u32) {
    let step = blocks.len().div_ceil(FIT_SAMPLE).max(1);
    let sample: Vec<&(usize, Block)> = blocks.iter().step_by(step).collect();
    let fits = |limit: u32| {
        sample
            .iter()
            .filter(|(at, block)| calls(&messages[*at], block, limit).is_some())
            .count()
    };
    let mut width = 1;
    let mut most = 0;
    for bits in 1..=MAX_INDEX_BITS {
        let fitted = fits(1 << bits);
        if fitted > most {
            (width, most) = (bits, fitted);
        }
    }
    let mut range = (1 << width, 1 << width);
    for limit in (1 << (width - 1)) + 1..=1 << (width + 1).min(MAX_INDEX_BITS) {
        let fitted = fits(limit);
        if fitted > most {
            (most, range) = (fitted, (limit, limit));
        } else if fitted == most {
            range = (range.0.min(limit), range.1.max(limit));
        }
    }
    range
}

#[cfg(test)]
mod tests {
    use std::io::BufWriter;
    use std::net::Ipv4Addr;

    use nte_capture::packet::build_udp_ipv4;
    use nte_capture::pcap::PcapWriter;
    use nte_protocol::unreal::{synth_call_block, synth_packet, SynthBunch};

    use super::*;

    #[test]
    fn calls_are_counted_per_sender_and_channel() {
        let client = SocketAddrV4::new(Ipv4Addr::new(10, 2, 0, 2), 51_000);
        let server = SocketAddrV4::new(Ipv4Addr::new(34, 0, 0, 1), 30_168);
        let message = |limit, calls: &[(u32, &[u8], usize)]| {
            let (data, data_bits) = synth_call_block(limit, calls);
            SynthBunch {
                channel: 3,
                reliable: Some(1),
                data,
                data_bits,
                ..SynthBunch::default()
            }
        };
        let path = std::env::temp_dir().join(format!("nte-calls-test-{}.pcap", std::process::id()));
        let mut writer = PcapWriter::new(BufWriter::new(File::create(&path).unwrap())).unwrap();
        let mut ts_us = 1_000_000;
        let mut send = |from: SocketAddrV4, to: SocketAddrV4, payload: Vec<u8>| {
            writer
                .write_packet(ts_us, &build_udp_ipv4(from, to, &payload))
                .unwrap();
            ts_us += 1_000_000;
        };
        // Three hit reports from the client, then one answer holding two calls.
        for sequence in 0..3 {
            let report = message(256, &[(101, &[0xaa; 40], 317)]);
            send(
                client,
                server,
                synth_packet(Sender::Client, sequence, 0, &[report]),
            );
        }
        let answer = message(500, &[(150, &[0x55; 20], 155), (18, &[], 0)]);
        send(
            server,
            client,
            synth_packet(Sender::Server, 0, 3, &[answer]),
        );
        writer.flush().unwrap();
        drop(writer);

        let report = read_calls(&path, None).unwrap();
        let late = read_calls(&path, Some((2.5, 10.0))).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(report.server.as_deref(), Some("34.0.0.1:30168"));
        assert_eq!((report.packets, report.framed, report.messages), (4, 4, 4));
        let [sent, answered] = &report.groups[..] else {
            panic!("expected two groups, got {:?}", report.groups);
        };
        assert_eq!(
            (sent.sender, sent.channel, sent.blocks),
            (Sender::Client, 3, 3)
        );
        // 101 takes 8 bits under any count from 230 to 357.
        assert_eq!((sent.limit_min, sent.limit_max, sent.fitted), (230, 357, 3));
        assert_eq!(
            sent.calls,
            vec![CallKind {
                index: 101,
                count: 3,
                sizes: vec![(317, 3)]
            }]
        );
        assert_eq!(answered.sender, Sender::Server);
        assert!(answered.limit_min <= 500 && 500 <= answered.limit_max);
        assert_eq!((answered.limit_min, answered.limit_max), (407, 530));
        assert_eq!(
            answered
                .calls
                .iter()
                .map(|c| (c.index, c.count))
                .collect::<Vec<_>>(),
            vec![(18, 1), (150, 1)]
        );

        // Only the last second of the capture: the server's answer alone.
        assert_eq!(late.messages, 1);
        assert_eq!(late.groups.len(), 1);
        assert_eq!(late.groups[0].sender, Sender::Server);
    }
}

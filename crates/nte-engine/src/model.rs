//! Data shapes exposed to front ends. Serialized as camelCase JSON; run
//! `bun run types` after changing anything here.

use nte_capture::{Direction, Transport};
use nte_protocol::scan::FoundString;
use serde::Serialize;
use ts_rs::TS;

use crate::combat::CombatStatus;
use crate::location::Location;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Not capturing. Packets from the last capture or replay may still be loaded.
    Idle,
    /// Capturing from the network.
    Live,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub mode: Mode,
    /// Database id of the running (or just finished) live session.
    pub session_id: Option<i64>,
    /// Where the loaded packets came from: a pcap path, or "sample".
    pub source: Option<String>,
    pub local_ip: Option<String>,
    /// `true` when only the game's traffic is kept (the default).
    pub filtering: bool,
    /// Process ids of the running game client, when filtering.
    pub game_pids: Vec<u32>,
    pub started_at_us: Option<i64>,
    /// When the newest packet kept was sent or received.
    pub last_packet_us: Option<i64>,
    /// Packets seen on the wire that did not belong to the game.
    pub ignored_packets: u64,
    /// Why the last capture stopped, if it stopped on its own.
    pub last_error: Option<String>,
    /// Fights seen by the running capture.
    pub combat: CombatStatus,
    /// File name of the fight recording in progress, if any.
    pub recording: Option<String>,
    /// Where the player is, once the game server has said.
    pub location: Option<Location>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PacketSummary {
    /// Monotonic within one epoch, starting at 1.
    pub id: u64,
    pub ts_us: i64,
    pub direction: Direction,
    pub transport: Transport,
    pub local_port: u16,
    /// Remote endpoint as `ip:port`.
    pub remote: String,
    /// Payload length in bytes (transport headers excluded).
    pub len: u32,
    pub label: Option<String>,
    pub strings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PacketDetail {
    pub summary: PacketSummary,
    /// Payload as lowercase hex.
    pub payload_hex: String,
    /// Length-prefixed strings with their bit positions.
    pub fstrings: Vec<FoundString>,
    /// Unprefixed printable runs (noisier).
    pub ascii_runs: Vec<FoundString>,
}

/// Traffic within one wall-clock second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RateBucket {
    /// Second since the Unix epoch.
    pub t: i64,
    pub packets_in: u32,
    pub packets_out: u32,
    pub bytes_in: u64,
    pub bytes_out: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FlowStat {
    pub transport: Transport,
    pub remote: String,
    pub local_port: u16,
    pub packets_in: u64,
    pub packets_out: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub last_ts_us: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub packets_in: u64,
    pub packets_out: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    /// One bucket per second for the most recent window, oldest first, gaps filled with zeros.
    pub series: Vec<RateBucket>,
    /// Busiest remote endpoints by payload bytes.
    pub flows: Vec<FlowStat>,
    pub flow_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PollResult {
    /// Bumps whenever the loaded packets are replaced; ids restart at 1.
    pub epoch: u64,
    pub status: Status,
    pub stats: Stats,
    pub packets: Vec<PacketSummary>,
    /// Oldest id still held in memory, if any.
    pub first_id: Option<u64>,
    /// Newest id, if any.
    pub last_id: Option<u64>,
    /// More packets are available after the returned ones.
    pub has_more: bool,
}

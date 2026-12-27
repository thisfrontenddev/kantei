//! Running traffic statistics: totals, a per-second series and per-endpoint flows.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddrV4;

use nte_capture::{Direction, Transport};

use crate::model::{FlowStat, RateBucket, Stats};

/// Seconds of history kept for the rate series.
const MAX_BUCKETS: usize = 3_600;
/// Seconds returned in a snapshot.
pub(crate) const SERIES_WINDOW: i64 = 60;
/// Flows returned in a snapshot.
const TOP_FLOWS: usize = 25;

#[derive(Default)]
struct FlowAcc {
    packets_in: u64,
    packets_out: u64,
    bytes_in: u64,
    bytes_out: u64,
    last_ts_us: i64,
}

#[derive(Default)]
pub(crate) struct StatsAcc {
    packets_in: u64,
    packets_out: u64,
    bytes_in: u64,
    bytes_out: u64,
    /// Ascending by second.
    buckets: VecDeque<RateBucket>,
    flows: HashMap<(Transport, SocketAddrV4, u16), FlowAcc>,
    pub last_ts_us: Option<i64>,
}

impl StatsAcc {
    pub fn record(
        &mut self,
        ts_us: i64,
        direction: Direction,
        transport: Transport,
        local_port: u16,
        remote: SocketAddrV4,
        payload_len: usize,
    ) {
        let bytes = payload_len as u64;
        let second = ts_us.div_euclid(1_000_000);
        self.last_ts_us = Some(self.last_ts_us.map_or(ts_us, |last| last.max(ts_us)));

        let flow = self
            .flows
            .entry((transport, remote, local_port))
            .or_default();
        flow.last_ts_us = flow.last_ts_us.max(ts_us);

        let bucket = bucket_mut(&mut self.buckets, second);
        match direction {
            Direction::Inbound => {
                self.packets_in += 1;
                self.bytes_in += bytes;
                flow.packets_in += 1;
                flow.bytes_in += bytes;
                if let Some(bucket) = bucket {
                    bucket.packets_in += 1;
                    bucket.bytes_in += bytes;
                }
            }
            Direction::Outbound => {
                self.packets_out += 1;
                self.bytes_out += bytes;
                flow.packets_out += 1;
                flow.bytes_out += bytes;
                if let Some(bucket) = bucket {
                    bucket.packets_out += 1;
                    bucket.bytes_out += bytes;
                }
            }
        }
    }

    /// Second of the most recent packet, if any.
    pub fn last_second(&self) -> Option<i64> {
        self.last_ts_us.map(|ts| ts.div_euclid(1_000_000))
    }

    /// Snapshot with a zero-filled series covering the [`SERIES_WINDOW`] seconds
    /// that end at `end_second`.
    pub fn snapshot(&self, end_second: i64) -> Stats {
        let start = end_second - SERIES_WINDOW + 1;
        let mut series: Vec<RateBucket> = (start..=end_second)
            .map(|t| RateBucket {
                t,
                ..RateBucket::default()
            })
            .collect();
        for bucket in self.buckets.iter().rev() {
            if bucket.t < start {
                break;
            }
            if bucket.t <= end_second {
                series[(bucket.t - start) as usize] = *bucket;
            }
        }

        let mut flows: Vec<FlowStat> = self
            .flows
            .iter()
            .map(|((transport, remote, local_port), acc)| FlowStat {
                transport: *transport,
                remote: remote.to_string(),
                local_port: *local_port,
                packets_in: acc.packets_in,
                packets_out: acc.packets_out,
                bytes_in: acc.bytes_in,
                bytes_out: acc.bytes_out,
                last_ts_us: acc.last_ts_us,
            })
            .collect();
        flows.sort_by(|a, b| {
            (b.bytes_in + b.bytes_out)
                .cmp(&(a.bytes_in + a.bytes_out))
                .then_with(|| a.remote.cmp(&b.remote))
        });
        flows.truncate(TOP_FLOWS);

        Stats {
            packets_in: self.packets_in,
            packets_out: self.packets_out,
            bytes_in: self.bytes_in,
            bytes_out: self.bytes_out,
            series,
            flows,
            flow_count: self.flows.len(),
        }
    }
}

/// The bucket for `second`, creating it when needed. Returns `None` for seconds
/// older than anything still held.
fn bucket_mut(buckets: &mut VecDeque<RateBucket>, second: i64) -> Option<&mut RateBucket> {
    let fresh = RateBucket {
        t: second,
        ..RateBucket::default()
    };
    if buckets.back().is_none_or(|newest| second > newest.t) {
        buckets.push_back(fresh);
        if buckets.len() > MAX_BUCKETS {
            buckets.pop_front();
        }
        return buckets.back_mut();
    }
    // Slightly late packets (released from the pending buffer) land in an
    // earlier second; it is always near the end.
    let index = buckets.iter().rposition(|bucket| bucket.t <= second)?;
    if buckets[index].t != second {
        buckets.insert(index + 1, fresh);
        return buckets.get_mut(index + 1);
    }
    buckets.get_mut(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn remote(last: u8) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, last), 7777)
    }

    #[test]
    fn totals_series_and_flows() {
        let mut stats = StatsAcc::default();
        let second = 1_000_000;
        stats.record(
            100 * second,
            Direction::Outbound,
            Transport::Udp,
            5000,
            remote(1),
            10,
        );
        stats.record(
            100 * second + 5,
            Direction::Inbound,
            Transport::Udp,
            5000,
            remote(1),
            300,
        );
        stats.record(
            102 * second,
            Direction::Inbound,
            Transport::Udp,
            5000,
            remote(2),
            50,
        );
        // Late arrival for an earlier second, and one for a second never seen.
        stats.record(
            100 * second + 9,
            Direction::Inbound,
            Transport::Udp,
            5000,
            remote(1),
            1,
        );
        stats.record(
            101 * second,
            Direction::Outbound,
            Transport::Tcp,
            6000,
            remote(3),
            7,
        );

        assert_eq!(stats.last_second(), Some(102));
        let snapshot = stats.snapshot(102);
        assert_eq!((snapshot.packets_in, snapshot.packets_out), (3, 2));
        assert_eq!((snapshot.bytes_in, snapshot.bytes_out), (351, 17));

        assert_eq!(snapshot.series.len(), SERIES_WINDOW as usize);
        let tail: Vec<_> = snapshot.series[57..]
            .iter()
            .map(|b| (b.t, b.packets_in, b.packets_out, b.bytes_in, b.bytes_out))
            .collect();
        assert_eq!(
            tail,
            [(100, 2, 1, 301, 10), (101, 0, 1, 0, 7), (102, 1, 0, 50, 0)]
        );
        assert!(snapshot.series[..57].iter().all(|b| b.packets_in == 0));

        assert_eq!(snapshot.flow_count, 3);
        assert_eq!(snapshot.flows[0].remote, "203.0.113.1:7777");
        assert_eq!(snapshot.flows[0].bytes_in, 301);
        assert_eq!(snapshot.flows[2].transport, Transport::Tcp);
    }

    #[test]
    fn window_can_end_after_the_last_packet() {
        let mut stats = StatsAcc::default();
        stats.record(
            10_000_000,
            Direction::Inbound,
            Transport::Udp,
            1,
            remote(1),
            4,
        );
        let snapshot = stats.snapshot(10 + 30);
        assert_eq!(snapshot.series.last().unwrap().t, 40);
        assert_eq!(snapshot.series[29].packets_in, 1);
        let far = stats.snapshot(10 + 600);
        assert!(far.series.iter().all(|b| b.packets_in == 0));
    }

    #[test]
    fn history_is_bounded() {
        let mut stats = StatsAcc::default();
        for second in 0..(MAX_BUCKETS as i64 + 50) {
            stats.record(
                second * 1_000_000,
                Direction::Inbound,
                Transport::Udp,
                1,
                remote(1),
                1,
            );
        }
        assert_eq!(stats.buckets.len(), MAX_BUCKETS);
        // A packet older than all history still counts in totals.
        stats.record(0, Direction::Inbound, Transport::Udp, 1, remote(1), 1);
        assert_eq!(stats.snapshot(0).packets_in, MAX_BUCKETS as u64 + 51);
    }
}

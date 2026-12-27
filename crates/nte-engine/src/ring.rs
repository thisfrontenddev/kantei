//! Bounded in-memory store of the most recent packets.

use std::collections::VecDeque;

use crate::model::PacketSummary;

pub(crate) struct Stored {
    pub summary: PacketSummary,
    pub payload: Box<[u8]>,
}

/// A FIFO bounded by both packet count and payload bytes. Ids are assigned on
/// push, are contiguous, and restart at 1 after [`Ring::clear`].
pub(crate) struct Ring {
    items: VecDeque<Stored>,
    next_id: u64,
    payload_bytes: usize,
    max_packets: usize,
    max_bytes: usize,
}

impl Ring {
    pub fn new(max_packets: usize, max_bytes: usize) -> Self {
        Self {
            items: VecDeque::new(),
            next_id: 1,
            payload_bytes: 0,
            max_packets: max_packets.max(1),
            max_bytes,
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.next_id = 1;
        self.payload_bytes = 0;
    }

    /// Append a packet; `build` receives the id it was assigned.
    pub fn push(&mut self, payload: &[u8], build: impl FnOnce(u64) -> PacketSummary) {
        let id = self.next_id;
        self.next_id += 1;
        self.payload_bytes += payload.len();
        self.items.push_back(Stored {
            summary: build(id),
            payload: payload.into(),
        });
        while self.items.len() > self.max_packets
            || (self.payload_bytes > self.max_bytes && self.items.len() > 1)
        {
            if let Some(evicted) = self.items.pop_front() {
                self.payload_bytes -= evicted.payload.len();
            }
        }
    }

    pub fn first_id(&self) -> Option<u64> {
        self.items.front().map(|stored| stored.summary.id)
    }

    pub fn last_id(&self) -> Option<u64> {
        self.items.back().map(|stored| stored.summary.id)
    }

    pub fn get(&self, id: u64) -> Option<&Stored> {
        let index = id.checked_sub(self.first_id()?)?;
        self.items.get(usize::try_from(index).ok()?)
    }

    /// Up to `limit` summaries with an id greater than `after` (or from the
    /// oldest held packet), oldest first, plus whether more remain.
    pub fn since(&self, after: Option<u64>, limit: usize) -> (Vec<PacketSummary>, bool) {
        let Some(first) = self.first_id() else {
            return (Vec::new(), false);
        };
        let start_id = after.map_or(first, |id| id.saturating_add(1).max(first));
        let start = usize::try_from(start_id - first).unwrap_or(usize::MAX);
        if start >= self.items.len() {
            return (Vec::new(), false);
        }
        let packets: Vec<PacketSummary> = self
            .items
            .range(start..)
            .take(limit)
            .map(|stored| stored.summary.clone())
            .collect();
        let has_more = start + packets.len() < self.items.len();
        (packets, has_more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nte_capture::{Direction, Transport};

    fn summary(id: u64) -> PacketSummary {
        PacketSummary {
            id,
            ts_us: id as i64,
            direction: Direction::Inbound,
            transport: Transport::Udp,
            local_port: 1,
            remote: "203.0.113.1:2".into(),
            len: 0,
            label: None,
            strings: Vec::new(),
        }
    }

    fn ids(packets: &[PacketSummary]) -> Vec<u64> {
        packets.iter().map(|p| p.id).collect()
    }

    #[test]
    fn evicts_by_count() {
        let mut ring = Ring::new(3, usize::MAX);
        for _ in 0..5 {
            ring.push(&[0; 10], summary);
        }
        assert_eq!(ring.first_id(), Some(3));
        assert_eq!(ring.last_id(), Some(5));
        assert!(ring.get(2).is_none());
        assert_eq!(ring.get(4).unwrap().summary.id, 4);
        assert!(ring.get(6).is_none());
    }

    #[test]
    fn evicts_by_bytes_but_keeps_the_newest() {
        let mut ring = Ring::new(100, 25);
        ring.push(&[0; 10], summary);
        ring.push(&[0; 10], summary);
        ring.push(&[0; 10], summary);
        assert_eq!(ring.first_id(), Some(2));
        ring.push(&[0; 100], summary);
        assert_eq!((ring.first_id(), ring.last_id()), (Some(4), Some(4)));
    }

    #[test]
    fn pages_through_packets() {
        let mut ring = Ring::new(10, usize::MAX);
        for _ in 0..5 {
            ring.push(&[], summary);
        }
        let (page, more) = ring.since(None, 2);
        assert_eq!((ids(&page), more), (vec![1, 2], true));
        let (page, more) = ring.since(Some(2), 10);
        assert_eq!((ids(&page), more), (vec![3, 4, 5], false));
        let (page, more) = ring.since(Some(5), 10);
        assert!(page.is_empty() && !more);
        let (page, more) = ring.since(Some(1), 0);
        assert!(page.is_empty() && more);
    }

    #[test]
    fn skips_to_oldest_when_the_reader_fell_behind() {
        let mut ring = Ring::new(2, usize::MAX);
        for _ in 0..6 {
            ring.push(&[], summary);
        }
        let (page, _) = ring.since(Some(1), 10);
        assert_eq!(ids(&page), [5, 6]);
    }

    #[test]
    fn clear_restarts_ids() {
        let mut ring = Ring::new(10, usize::MAX);
        ring.push(&[1], summary);
        ring.clear();
        assert_eq!(ring.first_id(), None);
        ring.push(&[1], summary);
        assert_eq!(ring.first_id(), Some(1));
    }
}

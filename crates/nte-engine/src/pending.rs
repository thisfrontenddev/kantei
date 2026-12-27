//! Short-lived buffer for packets whose owning process is not yet known.
//!
//! The socket tables are polled a few times per second, so the first packets on
//! a brand-new game socket (the connection handshake, which matters most for
//! protocol work) arrive before that port is attributed to the game. They wait
//! here and are released once the port shows up.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use nte_capture::Transport;

pub(crate) struct Held {
    at: Instant,
    pub ts_us: i64,
    pub transport: Transport,
    pub local_port: u16,
    pub frame: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct Pending {
    held: VecDeque<Held>,
}

impl Pending {
    const MAX_AGE: Duration = Duration::from_secs(3);
    const MAX_FRAMES: usize = 4_096;

    pub fn hold(&mut self, ts_us: i64, transport: Transport, local_port: u16, frame: &[u8]) {
        self.hold_at(Instant::now(), ts_us, transport, local_port, frame);
    }

    fn hold_at(
        &mut self,
        now: Instant,
        ts_us: i64,
        transport: Transport,
        local_port: u16,
        frame: &[u8],
    ) {
        while self.held.front().is_some_and(|oldest| {
            self.held.len() >= Self::MAX_FRAMES || now.duration_since(oldest.at) > Self::MAX_AGE
        }) {
            self.held.pop_front();
        }
        self.held.push_back(Held {
            at: now,
            ts_us,
            transport,
            local_port,
            frame: frame.to_vec(),
        });
    }

    /// Remove and return, oldest first, every held packet that `wanted` accepts.
    pub fn release(&mut self, mut wanted: impl FnMut(Transport, u16) -> bool) -> Vec<Held> {
        let (released, kept): (Vec<Held>, Vec<Held>) = self
            .held
            .drain(..)
            .partition(|held| wanted(held.transport, held.local_port));
        self.held = kept.into();
        released
    }

    pub fn clear(&mut self) {
        self.held.clear();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.held.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_matching_packets_in_order() {
        let mut pending = Pending::default();
        pending.hold(1, Transport::Udp, 5000, &[1]);
        pending.hold(2, Transport::Udp, 6000, &[2]);
        pending.hold(3, Transport::Tcp, 5000, &[3]);
        pending.hold(4, Transport::Udp, 5000, &[4]);

        let released =
            pending.release(|transport, port| transport == Transport::Udp && port == 5000);
        let order: Vec<i64> = released.iter().map(|held| held.ts_us).collect();
        assert_eq!(order, [1, 4]);
        assert_eq!(released[1].frame, [4]);
        assert_eq!(pending.len(), 2);
        assert!(pending.release(|_, port| port == 1).is_empty());
        pending.clear();
        assert_eq!(pending.len(), 0);
    }

    #[test]
    fn drops_old_packets() {
        let mut pending = Pending::default();
        let start = Instant::now();
        pending.hold_at(start, 1, Transport::Udp, 1, &[]);
        pending.hold_at(start + Duration::from_secs(1), 2, Transport::Udp, 1, &[]);
        pending.hold_at(start + Duration::from_secs(4), 3, Transport::Udp, 1, &[]);
        let kept: Vec<i64> = pending
            .release(|_, _| true)
            .iter()
            .map(|h| h.ts_us)
            .collect();
        assert_eq!(kept, [2, 3]);
    }

    #[test]
    fn is_bounded() {
        let mut pending = Pending::default();
        for index in 0..(Pending::MAX_FRAMES + 10) {
            pending.hold(index as i64, Transport::Udp, 1, &[]);
        }
        assert_eq!(pending.len(), Pending::MAX_FRAMES);
        assert_eq!(pending.release(|_, _| true)[0].ts_us, 10);
    }
}

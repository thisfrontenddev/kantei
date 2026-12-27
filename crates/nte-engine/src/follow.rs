//! Keeps a live capture on the network connection the game uses.
//!
//! The capture's socket is bound to one address of this computer. When a VPN
//! connects or drops, the game's traffic moves to another address and the
//! socket hears nothing more, without an error. [`Listening::moved_to`] tells
//! when that happened; [`crate::Engine::auto_tick`] then ends the capture and
//! starts one on the new address. A capture file so holds one address only,
//! which is what readers of a file rely on to tell sent from received.

use std::net::Ipv4Addr;

/// How long nothing has to arrive before a capture is taken to listen in the
/// wrong place. The game sends many packets a second while connected.
const QUIET_US: i64 = 5_000_000;

/// Where a capture listens, and what it heard there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Listening {
    pub now_us: i64,
    pub started_at_us: i64,
    pub last_packet_us: Option<i64>,
    /// The address the capture is bound to.
    pub on: Ipv4Addr,
    /// The address new connections leave from; `None` while offline.
    pub route: Option<Ipv4Addr>,
}

impl Listening {
    /// The address to capture on instead, when this one has gone quiet and
    /// connections leave from another. While packets still arrive the capture
    /// stays: a VPN can leave the game on the connection it was on.
    pub fn moved_to(&self) -> Option<Ipv4Addr> {
        let heard_us = self
            .last_packet_us
            .map_or(self.started_at_us, |last| last.max(self.started_at_us));
        let quiet = self.now_us - heard_us >= QUIET_US;
        self.route.filter(|route| quiet && *route != self.on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VPN: Ipv4Addr = Ipv4Addr::new(10, 2, 0, 2);
    const HOME: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 50);
    const SECOND: i64 = 1_000_000;

    const DROPPED: Listening = Listening {
        now_us: 100 * SECOND,
        started_at_us: 10 * SECOND,
        last_packet_us: Some(95 * SECOND),
        on: VPN,
        route: Some(HOME),
    };

    #[test]
    fn a_dropped_vpn_moves_the_capture() {
        assert_eq!(DROPPED.moved_to(), Some(HOME));
    }

    #[test]
    fn a_capture_that_still_hears_the_game_stays() {
        let hearing = Listening {
            last_packet_us: Some(96 * SECOND),
            ..DROPPED
        };
        assert_eq!(hearing.moved_to(), None);
    }

    #[test]
    fn quiet_alone_or_being_offline_moves_nothing() {
        let same = Listening {
            route: Some(VPN),
            ..DROPPED
        };
        assert_eq!(same.moved_to(), None);
        let offline = Listening {
            route: None,
            ..DROPPED
        };
        assert_eq!(offline.moved_to(), None);
    }

    #[test]
    fn a_new_capture_gets_time_to_hear_something() {
        let new = Listening {
            started_at_us: 98 * SECOND,
            last_packet_us: None,
            ..DROPPED
        };
        assert_eq!(new.moved_to(), None);
        let waited = Listening {
            now_us: 103 * SECOND,
            ..new
        };
        assert_eq!(waited.moved_to(), Some(HOME));
    }
}

//! Passive network capture for the NTE companion.
//!
//! Everything here only *observes* traffic the operating system already hands
//! to this machine. Nothing in this crate opens, reads or modifies the game
//! process, and nothing injects or alters packets.

pub mod packet;
pub mod pcap;

#[cfg(windows)]
pub mod live;
#[cfg(windows)]
pub mod process;
pub mod window;

use std::io;

pub use packet::{parse_ipv4, Datagram, Direction, ParseError, Transport};

/// Errors raised while opening or reading a live capture.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("packet capture needs administrator rights; restart the app as administrator")]
    NotElevated,
    #[error("could not determine this machine's local IPv4 address: {0}")]
    NoLocalAddress(#[source] io::Error),
    #[error("live capture is only implemented on Windows")]
    Unsupported,
    #[error("capture I/O error: {0}")]
    Io(#[from] io::Error),
}

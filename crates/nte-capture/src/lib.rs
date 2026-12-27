//! Passive network capture for the NTE companion.
//!
//! Everything here only *observes* traffic the operating system already hands
//! to this machine. Nothing in this crate opens, reads or modifies the game
//! process, and nothing injects or alters packets.
//!
//! Two small modules look at the desktop, not the network: [`window`]
//! finds where the game's window is, and [`input`] asks Windows which of a
//! few named keys are down. Neither touches the game's process either.

pub mod input;
pub mod packet;
pub mod pcap;
pub mod screen;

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

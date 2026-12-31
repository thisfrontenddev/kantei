//! Protocol knowledge for NTE's game traffic.
//!
//! The game is built on Unreal Engine, whose network layer writes *bit* streams:
//! a field can start at any bit offset, least-significant bit first. Text that
//! looks like noise in a hex dump becomes readable once the payload is shifted
//! by the right number of bits. This crate provides:
//!
//! - [`bits`]: a bit reader/writer with Unreal's bit order,
//! - [`scan`]: finders for strings at every bit alignment (the main
//!   reverse-engineering aid),
//! - [`known`]: recognizers for messages whose layout is already understood,
//! - [`pulls`]: the decoder for pull-history reply pages,
//! - [`boards`]: the decoder for the board state sent at login,
//! - [`unreal`]: the framing of the game channel, from packet down to remote
//!   call,
//! - [`hits`]: the damage each hit did and what the client says dealt it,
//! - [`attributes`]: the numbers of a unit that changed, its Break bar among
//!   them,
//! - [`combat`]: the messages that say a fight started or ended,
//! - [`monsters`]: the calls that say which spawner runs a stage and what
//!   a unit summons.

pub mod abilities;
pub mod attributes;
pub mod bits;
pub mod boards;
pub mod buffs;
pub mod combat;
pub mod hits;
pub mod instance;
pub mod known;
pub mod monsters;
pub mod pulls;
pub mod scan;
pub mod skills;
pub mod unreal;

use serde::Serialize;

/// Cap on strings kept per packet summary, and on each string's length.
const MAX_SUMMARY_STRINGS: usize = 8;
const MAX_SUMMARY_CHARS: usize = 64;

/// What could be learned about one payload without knowing its full layout.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Annotation {
    /// Human-readable name when the payload matches a known message.
    pub label: Option<String>,
    /// Length-prefixed strings found at any bit alignment, deduplicated.
    pub strings: Vec<String>,
}

/// Annotate a transport payload. `is_udp` selects the game-protocol recognizers.
pub fn annotate(is_udp: bool, payload: &[u8]) -> Annotation {
    let label = if is_udp {
        known::recognize(payload)
            .map(|message| message.label())
            .or_else(|| {
                pulls::decode_pull_page(payload).map(|page| match page {
                    Ok(page) => page.label(),
                    Err(_) => "Pull history reply (unreadable)".to_owned(),
                })
            })
            .or_else(|| {
                boards::decode_board_states(payload).map(|state| match state {
                    Ok(state) => boards::label(&state),
                    Err(_) => "Board state at login (unreadable)".to_owned(),
                })
            })
    } else {
        None
    };

    let mut strings: Vec<String> = Vec::new();
    for found in scan::find_fstrings(payload) {
        if strings.len() == MAX_SUMMARY_STRINGS {
            break;
        }
        let text: String = found.text.chars().take(MAX_SUMMARY_CHARS).collect();
        if !strings.contains(&text) {
            strings.push(text);
        }
    }

    Annotation { label, strings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits::BitWriter;

    #[test]
    fn annotates_strings_and_known_messages() {
        let mut writer = BitWriter::new();
        writer.write_bits(0b101, 3);
        writer.write_fstring("CardPool_NewRole");
        writer.write_fstring("CardPool_NewRole");
        writer.write_fstring("Another_Name");
        let annotation = annotate(true, &writer.into_bytes());
        assert_eq!(annotation.label, None);
        assert_eq!(annotation.strings, ["CardPool_NewRole", "Another_Name"]);

        let mut request = vec![0u8; 45];
        request[35..39].copy_from_slice(&4220u32.to_le_bytes());
        request[40..44].copy_from_slice(&8u32.to_le_bytes());
        assert!(annotate(true, &request).label.is_some());
        assert!(annotate(false, &request).label.is_none());
    }
}

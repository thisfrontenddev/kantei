//! What in the game channel says a fight is on.
//!
//! Two signals, both sent by the game client:
//!
//! - **The fight state call.** When the player's team enters or leaves a
//!   fight, the client tells the server with a call that carries one bit:
//!   1 for entering, 0 for leaving. In two sessions of game version 1.6.x it
//!   bracketed all 8 recorded fights, with every hit report inside a pair.
//!   The call is known by its number, which belongs to this game build: an
//!   update that adds or removes calls on the same class moves it.
//! - **Hit reports.** Each hit the player's team lands is reported to the
//!   server in a call whose arguments name the type `FCharacterForNet`. This
//!   is found by name, so it survives game updates, but it only says a fight
//!   is on while hits land.
//!
//! [`signal`] reads both from a whole client message. Deciding when a fight
//! starts and ends from them is the engine's job.

use crate::scan::find_fstring;
use crate::unreal::{calls, content_blocks, Block, Message, Sender};

/// Number of the fight state call in its class, in game version 1.6.x.
pub const FIGHT_STATE_CALL: u32 = 822;
/// A count of calls that reads numbers on that class correctly: the real
/// count is between 897 and 1007, and every value in that range reads every
/// call seen so far the same way.
const FIGHT_STATE_LIMIT: u32 = 900;
/// Bits of a block holding the fight state call alone: its number (10), the
/// length of its argument (8) and the argument (1).
const FIGHT_STATE_BLOCK_BITS: usize = 19;
/// A type name in the arguments of every hit report.
const HIT_REPORT_TYPE: &str = "FCharacterForNet";
/// No hit report is shorter than this many bits; smaller messages are not searched.
const HIT_REPORT_MIN_BITS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatSignal {
    /// The client told the server it entered (`true`) or left a fight.
    FightState(bool),
    /// The client reported hits it landed.
    HitReport,
}

/// The combat signal a whole message carries, if any. Only messages from the
/// client carry one.
pub fn signal(message: &Message) -> Option<CombatSignal> {
    if message.sender != Sender::Client {
        return None;
    }
    // The game writes each call in a block of its own, and may send several
    // blocks in one message: the fight state call can come first, last or alone.
    let state = content_blocks(message)
        .unwrap_or_default()
        .iter()
        .filter_map(|block| fight_state(message, block))
        .next_back();
    if let Some(entering) = state {
        return Some(CombatSignal::FightState(entering));
    }
    if message.bit_len >= HIT_REPORT_MIN_BITS {
        return find_fstring(&message.data, HIT_REPORT_TYPE).map(|_| CombatSignal::HitReport);
    }
    None
}

/// The fight state a block reports, when the block is that call and nothing else.
fn fight_state(message: &Message, block: &Block) -> Option<bool> {
    if block.part.is_some() || block.bits != FIGHT_STATE_BLOCK_BITS {
        return None;
    }
    let found = calls(message, block, FIGHT_STATE_LIMIT)?;
    let [call] = &found[..] else {
        return None;
    };
    if call.index != FIGHT_STATE_CALL || call.bits != 1 {
        return None;
    }
    message.bit(call.start)
}

/// The data of a client message that reports a fight state, as the game
/// writes it. For tests and sample data.
pub fn synth_fight_state(entering: bool) -> (Vec<u8>, usize) {
    crate::unreal::synth_call_block(900, &[(FIGHT_STATE_CALL, &[u8::from(entering)], 1)])
}

/// The data of a client message shaped like a hit report. For tests and
/// sample data: only the type name is real, the rest is filler.
pub fn synth_hit_report() -> (Vec<u8>, usize) {
    let mut arguments = crate::bits::BitWriter::new();
    arguments.write_bits(0x15, 5);
    arguments.write_fstring(HIT_REPORT_TYPE);
    arguments.write_bytes(&[0x3c; 160]);
    let bits = arguments.bit_len();
    crate::unreal::synth_call_block(256, &[(101, &arguments.into_bytes(), bits)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(sender: Sender, (data, bit_len): (Vec<u8>, usize)) -> Message {
        Message {
            sender,
            channel: 4,
            reliable: true,
            control: false,
            open: false,
            close: false,
            has_exports: false,
            data,
            bit_len,
        }
    }

    #[test]
    fn the_exact_bytes_the_game_sent_read_as_enter_and_leave() {
        // The two fight state messages of the first recorded fight, 19 bits
        // of block after its 10-bit header.
        let entering = message(Sender::Client, (vec![0x9a, 0xd8, 0x2c, 0x10], 29));
        let leaving = message(Sender::Client, (vec![0x9a, 0xd8, 0x2c, 0x00], 29));
        assert_eq!(signal(&entering), Some(CombatSignal::FightState(true)));
        assert_eq!(signal(&leaving), Some(CombatSignal::FightState(false)));
    }

    #[test]
    fn synthetic_messages_read_back() {
        for entering in [true, false] {
            let built = message(Sender::Client, synth_fight_state(entering));
            assert_eq!(built.bit_len, 29);
            assert_eq!(signal(&built), Some(CombatSignal::FightState(entering)));
        }
        let hits = message(Sender::Client, synth_hit_report());
        assert_eq!(signal(&hits), Some(CombatSignal::HitReport));
    }

    #[test]
    fn the_call_is_found_among_other_blocks_of_a_message() {
        // As the game sent it in 4 of 20 cases: other calls' blocks follow in
        // the same message.
        let mut writer = crate::bits::BitWriter::new();
        let mut append = |(data, bits): (Vec<u8>, usize)| {
            for position in 0..bits {
                writer.write_bit((data[position / 8] >> (position % 8)) & 1 == 1);
            }
        };
        append(crate::unreal::synth_call_block(
            900,
            &[(622, &[0x5a; 24], 192 - 26)],
        ));
        append(synth_fight_state(false));
        append(crate::unreal::synth_call_block(
            900,
            &[(881, &[0x33; 48], 381 - 26)],
        ));
        let bit_len = writer.bit_len();
        let packed = message(Sender::Client, (writer.into_bytes(), bit_len));
        assert_eq!(content_blocks(&packed).map(|blocks| blocks.len()), Some(3));
        assert_eq!(signal(&packed), Some(CombatSignal::FightState(false)));
    }

    #[test]
    fn other_messages_carry_no_signal() {
        // From the server, the same bytes mean nothing.
        let from_server = message(Sender::Server, synth_fight_state(true));
        assert_eq!(signal(&from_server), None);
        // Another one-bit call on the same class.
        let other = crate::unreal::synth_call_block(900, &[(813, &[1], 1)]);
        assert_eq!(signal(&message(Sender::Client, other)), None);
        // The right number with a longer argument.
        let longer = crate::unreal::synth_call_block(900, &[(FIGHT_STATE_CALL, &[1], 2)]);
        assert_eq!(signal(&message(Sender::Client, longer)), None);
        // Two calls in one block.
        let two =
            crate::unreal::synth_call_block(900, &[(FIGHT_STATE_CALL, &[1], 1), (512, &[], 0)]);
        assert_eq!(signal(&message(Sender::Client, two)), None);
        // A large message without the type name.
        let plain = crate::unreal::synth_call_block(256, &[(42, &[0x3c; 200], 1600)]);
        assert_eq!(signal(&message(Sender::Client, plain)), None);
        // A message that opens a channel.
        let opening = Message {
            open: true,
            ..message(Sender::Client, synth_fight_state(true))
        };
        assert_eq!(signal(&opening), None);
    }
}

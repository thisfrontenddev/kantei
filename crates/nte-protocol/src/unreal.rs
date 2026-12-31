//! Framing of the game's main channel: how one UDP payload splits into the
//! messages the game and its server exchange.
//!
//! The game uses Unreal Engine's own network layer, unencrypted. Everything is
//! a bit stream (see [`crate::bits`]), in four layers:
//!
//! 1. **Packet.** 6 bits from the connection handshake layer, then a 32-bit
//!    word holding the count of history words (4 bits, minus one), the
//!    sequence number the sender last received (14 bits) and its own sequence
//!    number (14 bits), then that many 32-bit history words. One bit says
//!    whether timing follows: a 10-bit clock, a bit, and (from the server
//!    only, when that bit is set) one byte of frame time. The packet ends
//!    with two 1 bits; zero bits pad the last byte.
//! 2. **Bunch.** A packet carries any number of bunches, each addressed to a
//!    channel. See [`Bunch`] for the header; the data length is written in 13
//!    bits.
//! 3. **Message.** A bunch too large for one packet is split into fragments;
//!    [`Assembler`] joins them back.
//! 4. **Content block and call.** A message on an actor channel holds blocks,
//!    each for the actor or one of its parts, and a block holds remote calls:
//!    a call number, a length, and the call's arguments. The call number is
//!    written in only as many bits as the receiving class's count of calls
//!    and properties needs, and that count is not sent, so [`calls`] takes
//!    it as a parameter and callers find it by which count makes every block
//!    of a channel parse exactly.
//!
//! This layout was worked out from one capture of game version 1.6.x: of
//! 11,076 packets on the game channel, all but the 4 that open the connection
//! parse to their last bit. Call numbers and channel numbers belong to one
//! game build and one session; nothing here names them.

use std::collections::HashMap;

use serde::Serialize;

use crate::bits::BitWriter;

/// Bits written by the connection handshake layer before the packet header.
const HANDLER_BITS: u8 = 6;
/// Within those, the bit that marks a packet of the connection handshake.
const HANDSHAKE_BIT: usize = 5;
const HISTORY_COUNT_BITS: u8 = 4;
const SEQUENCE_BITS: u8 = 14;
const JITTER_BITS: u8 = 10;
/// Exclusive upper bound of a close reason, which sets how many bits it takes.
const CLOSE_REASON_LIMIT: u32 = 15;
/// Exclusive upper bound of a reliable bunch's sequence number.
const BUNCH_SEQUENCE_LIMIT: u32 = 1024;
/// Exclusive upper bound of a bunch's data length in bits.
const BUNCH_BITS_LIMIT: u32 = 8192;
/// Longest channel name accepted when it is sent as text.
const MAX_CHANNEL_NAME: u32 = 64;
/// Largest message [`Assembler`] will put together; a longer one is dropped.
const MAX_MESSAGE_BITS: usize = 16 * 1024 * 1024;

/// Engine-wide number of the channel name `Control`.
pub const CHANNEL_NAME_CONTROL: u32 = 255;
/// Engine-wide number of the channel name `Actor`.
pub const CHANNEL_NAME_ACTOR: u32 = 102;

/// Which end of the connection wrote a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sender {
    Client,
    Server,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    #[error("the packet is too short to hold a header")]
    TooShort,
    #[error("the packet belongs to the connection handshake")]
    Handshake,
    #[error("the packet does not end with its two closing bits")]
    NoTerminator,
    #[error("a bunch header at bit {bit} does not fit the packet")]
    Bunch { bit: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    /// The sender's own packet number, 14 bits, wrapping.
    pub sequence: u16,
    /// The last packet number the sender received from the other end.
    pub acked: u16,
    /// The sender's clock in milliseconds modulo 1024, on a frame's first packet.
    pub jitter_ms: Option<u16>,
    /// The server's frame time, when it reports one.
    pub frame_time: Option<u8>,
}

/// A channel's name, sent when a bunch is reliable or opens the channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelName {
    /// One of the engine's built-in names, by number.
    Hardcoded(u32),
    Text(String),
}

/// Where a fragment sits in its split message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fragment {
    pub first: bool,
    pub last: bool,
}

/// One bunch of a packet. Its data is `data_bits` bits of the packet's
/// payload starting at bit `data_start`.
///
/// The header, in order: control (1 bit), then when control is set open and
/// close (1 bit each) and for a close its reason (up to 4 bits); replication
/// paused (1); reliable (1); the channel number as a packed integer; has
/// exports (1); has must-be-mapped ids (1); partial (1); for a reliable bunch
/// its sequence number (10); for a partial one three bits, of which the first
/// marks the first fragment and the third the last; for a reliable or opening
/// bunch the channel name; the data length (13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bunch {
    pub control: bool,
    pub open: bool,
    pub close: bool,
    pub reliable: bool,
    pub channel: u32,
    /// The data starts with a table of object names the receiver may not know yet.
    pub has_exports: bool,
    pub has_must_map: bool,
    pub fragment: Option<Fragment>,
    /// The reliable sequence number, 10 bits, wrapping.
    pub sequence: Option<u16>,
    pub channel_name: Option<ChannelName>,
    pub data_start: usize,
    pub data_bits: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub header: PacketHeader,
    pub bunches: Vec<Bunch>,
}

/// A bit reader that stops at `end`.
struct Cursor<'a> {
    data: &'a [u8],
    position: usize,
    end: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8], position: usize, end: usize) -> Self {
        Self {
            data,
            position,
            end: end.min(data.len() * 8),
        }
    }

    fn bit(&mut self) -> Option<bool> {
        if self.position >= self.end {
            return None;
        }
        let bit = (self.data[self.position / 8] >> (self.position % 8)) & 1;
        self.position += 1;
        Some(bit == 1)
    }

    fn bits(&mut self, count: u8) -> Option<u32> {
        debug_assert!(count <= 32);
        if self.end - self.position < usize::from(count) {
            return None;
        }
        let mut value = 0;
        for index in 0..count {
            if self.bit()? {
                value |= 1 << index;
            }
        }
        Some(value)
    }

    /// The engine's bounded integer: only as many bits as `limit` needs, and
    /// fewer once the value read so far could not stay below it.
    fn bounded(&mut self, limit: u32) -> Option<u32> {
        let mut value = 0u32;
        let mut mask = 1u32;
        while mask != 0 && value + mask < limit {
            if self.bit()? {
                value |= mask;
            }
            mask = mask.wrapping_shl(1);
        }
        Some(value)
    }

    /// The engine's packed integer: bytes whose lowest bit says another follows.
    fn packed(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for group in 0..5 {
            let byte = self.bits(8)?;
            value |= (byte >> 1).checked_shl(7 * group)?;
            if byte & 1 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn skip(&mut self, bits: usize) -> Option<()> {
        if self.end - self.position < bits {
            return None;
        }
        self.position += bits;
        Some(())
    }
}

/// Position of the last 1 bit of `payload`.
fn last_set_bit(payload: &[u8]) -> Option<usize> {
    let index = payload.iter().rposition(|&byte| byte != 0)?;
    Some(index * 8 + 7 - payload[index].leading_zeros() as usize)
}

fn read_header(cursor: &mut Cursor<'_>, sender: Sender) -> Option<PacketHeader> {
    cursor.skip(usize::from(HANDLER_BITS))?;
    let history_words = cursor.bits(HISTORY_COUNT_BITS)? as usize + 1;
    let acked = cursor.bits(SEQUENCE_BITS)? as u16;
    let sequence = cursor.bits(SEQUENCE_BITS)? as u16;
    cursor.skip(32 * history_words)?;
    let mut header = PacketHeader {
        sequence,
        acked,
        jitter_ms: None,
        frame_time: None,
    };
    if cursor.bit()? {
        header.jitter_ms = Some(cursor.bits(JITTER_BITS)? as u16);
        let has_frame_time = cursor.bit()?;
        if has_frame_time && sender == Sender::Server {
            header.frame_time = Some(cursor.bits(8)? as u8);
        }
    }
    Some(header)
}

fn read_bunch(cursor: &mut Cursor<'_>) -> Option<Bunch> {
    let control = cursor.bit()?;
    let open = control && cursor.bit()?;
    let close = control && cursor.bit()?;
    if close {
        cursor.bounded(CLOSE_REASON_LIMIT)?;
    }
    let _replication_paused = cursor.bit()?;
    let reliable = cursor.bit()?;
    let channel = cursor.packed()?;
    let has_exports = cursor.bit()?;
    let has_must_map = cursor.bit()?;
    let partial = cursor.bit()?;
    let sequence = if reliable {
        Some(cursor.bounded(BUNCH_SEQUENCE_LIMIT)? as u16)
    } else {
        None
    };
    let fragment = if partial {
        let first = cursor.bit()?;
        let _exports_end = cursor.bit()?;
        let last = cursor.bit()?;
        Some(Fragment { first, last })
    } else {
        None
    };
    let channel_name = if reliable || open {
        Some(if cursor.bit()? {
            ChannelName::Hardcoded(cursor.packed()?)
        } else {
            let length = cursor.bits(32)?;
            if length > MAX_CHANNEL_NAME {
                return None;
            }
            let mut text = String::new();
            for _ in 0..length {
                match cursor.bits(8)? as u8 {
                    0 => {}
                    byte => text.push(char::from(byte)),
                }
            }
            let _number = cursor.bits(32)?;
            ChannelName::Text(text)
        })
    } else {
        None
    };
    let data_bits = cursor.bounded(BUNCH_BITS_LIMIT)? as usize;
    let data_start = cursor.position;
    cursor.skip(data_bits)?;
    Some(Bunch {
        control,
        open,
        close,
        reliable,
        channel,
        has_exports,
        has_must_map,
        fragment,
        sequence,
        channel_name,
        data_start,
        data_bits,
    })
}

/// Split one UDP payload of the game channel into its header and bunches.
///
/// Succeeds only when the bunches end exactly at the packet's closing bits,
/// so a payload of some other protocol is rejected, not misread.
pub fn parse_packet(payload: &[u8], sender: Sender) -> Result<Packet, FrameError> {
    let last = last_set_bit(payload).ok_or(FrameError::TooShort)?;
    if payload.len() * 8 <= HANDSHAKE_BIT {
        return Err(FrameError::TooShort);
    }
    if (payload[0] >> HANDSHAKE_BIT) & 1 == 1 {
        return Err(FrameError::Handshake);
    }
    // Two closing 1 bits: the connection's own, then the handshake layer's.
    let end = last.checked_sub(1).ok_or(FrameError::TooShort)?;
    let mut cursor = Cursor::new(payload, 0, end);
    let header = read_header(&mut cursor, sender).ok_or(FrameError::TooShort)?;
    if (payload[end / 8] >> (end % 8)) & 1 == 0 {
        return Err(FrameError::NoTerminator);
    }
    let mut bunches = Vec::new();
    while cursor.position < end {
        let bit = cursor.position;
        bunches.push(read_bunch(&mut cursor).ok_or(FrameError::Bunch { bit })?);
    }
    Ok(Packet { header, bunches })
}

/// A whole message on one channel: a single bunch, or the fragments of a
/// split one joined together. `data` holds `bit_len` bits, first bit lowest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub sender: Sender,
    pub channel: u32,
    pub reliable: bool,
    pub control: bool,
    pub open: bool,
    pub close: bool,
    pub has_exports: bool,
    /// The content starts with the ids of objects the receiver must know
    /// before it reads the content (see [`must_map`]). For a message that
    /// also has exports, the list follows the export table.
    pub has_must_map: bool,
    pub data: Vec<u8>,
    pub bit_len: usize,
}

struct Pending {
    message: Message,
    writer: BitWriter,
}

/// Joins the fragments of split messages, per sender and channel.
///
/// Packets must be offered in the order they were captured. A fragment whose
/// first part was never seen (the capture began mid-message) is dropped.
#[derive(Default)]
pub struct Assembler {
    pending: HashMap<(Sender, u32), Pending>,
}

fn copy_bits(writer: &mut BitWriter, payload: &[u8], start: usize, bits: usize) {
    for position in start..start + bits {
        writer.write_bit((payload[position / 8] >> (position % 8)) & 1 == 1);
    }
}

impl Assembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// The messages completed by this packet, in order.
    pub fn offer(&mut self, payload: &[u8], sender: Sender) -> Result<Vec<Message>, FrameError> {
        let packet = parse_packet(payload, sender)?;
        let mut done = Vec::new();
        for bunch in &packet.bunches {
            let key = (sender, bunch.channel);
            let Some(fragment) = bunch.fragment else {
                let mut writer = BitWriter::new();
                copy_bits(&mut writer, payload, bunch.data_start, bunch.data_bits);
                done.push(Message {
                    data: writer.into_bytes(),
                    ..Self::describe(bunch, sender)
                });
                continue;
            };
            if fragment.first {
                self.pending.insert(
                    key,
                    Pending {
                        message: Self::describe(bunch, sender),
                        writer: BitWriter::new(),
                    },
                );
            }
            let Some(pending) = self.pending.get_mut(&key) else {
                continue;
            };
            // The engine sets the must-map flag on the last fragment of a
            // split message, and the exports flag on the first: the joined
            // message carries both.
            pending.message.has_must_map |= bunch.has_must_map;
            if pending.writer.bit_len() + bunch.data_bits > MAX_MESSAGE_BITS {
                self.pending.remove(&key);
                continue;
            }
            copy_bits(
                &mut pending.writer,
                payload,
                bunch.data_start,
                bunch.data_bits,
            );
            if fragment.last {
                if let Some(Pending { message, writer }) = self.pending.remove(&key) {
                    done.push(Message {
                        bit_len: writer.bit_len(),
                        data: writer.into_bytes(),
                        ..message
                    });
                }
            }
        }
        Ok(done)
    }

    fn describe(bunch: &Bunch, sender: Sender) -> Message {
        Message {
            sender,
            channel: bunch.channel,
            reliable: bunch.reliable,
            control: bunch.control,
            open: bunch.open,
            close: bunch.close,
            has_exports: bunch.has_exports,
            has_must_map: bunch.has_must_map,
            data: Vec::new(),
            bit_len: bunch.data_bits,
        }
    }
}

/// One content block of a message: data for the channel's actor, or for one
/// of its parts when `part` holds that part's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// The block starts with replicated properties, whose layout is not
    /// decoded; only blocks without them can be split into calls.
    pub has_properties: bool,
    pub part: Option<u32>,
    pub start: usize,
    pub bits: usize,
}

/// Split a message into content blocks, or `None` when it is not made of
/// them: control messages, messages that open a channel and messages that
/// start with an export table are laid out differently.
pub fn content_blocks(message: &Message) -> Option<Vec<Block>> {
    if message.has_exports {
        return None;
    }
    content_blocks_from(message, must_map(message, 0)?.1)
}

/// Most ids a must-be-mapped list is believed to hold; the longest seen
/// held 9.
const MAX_MUST_MAP: u16 = 1024;

/// The ids of the objects a message says the receiver must know before it
/// reads the content ("must be mapped"), read from bit `start`, and the bit
/// at which the content starts after them: a 16-bit count, then each id as
/// a packed integer. A message without the list gives no ids and `start`.
///
/// The list names what the content refers to, such as the class of a buff a
/// property block applies, so it tells what a block is about before the
/// block itself is decoded.
pub fn must_map(message: &Message, start: usize) -> Option<(Vec<u32>, usize)> {
    if !message.has_must_map {
        return Some((Vec::new(), start));
    }
    let mut cursor = Cursor::new(&message.data, start, message.bit_len);
    let count = cursor.bits(16)? as u16;
    if count > MAX_MUST_MAP {
        return None;
    }
    let ids = (0..count)
        .map(|_| cursor.packed())
        .collect::<Option<Vec<u32>>>()?;
    Some((ids, cursor.position))
}

/// [`content_blocks`] for the rest of a message from bit `start` on: past
/// the export table it starts with, for one that has it (see
/// [`crate::abilities::blocks_past_exports`]).
pub fn content_blocks_from(message: &Message, start: usize) -> Option<Vec<Block>> {
    if message.control || message.open {
        return None;
    }
    let mut cursor = Cursor::new(&message.data, start, message.bit_len);
    let mut blocks = Vec::new();
    while cursor.position < message.bit_len {
        let has_properties = cursor.bit()?;
        let is_actor = cursor.bit()?;
        let mut part = None;
        if !is_actor {
            part = Some(cursor.packed()?);
            // Only the server says more about the part: whether it has a
            // stable name, and if not its class; a class of 0 deletes it.
            // The client sends the id alone.
            if message.sender == Sender::Server && !cursor.bit()? && cursor.packed()? == 0 {
                continue;
            }
        }
        let bits = cursor.packed()? as usize;
        let start = cursor.position;
        cursor.skip(bits)?;
        blocks.push(Block {
            has_properties,
            part,
            start,
            bits,
        });
    }
    Some(blocks)
}

/// One remote call: its number in the receiving class and where its
/// arguments sit in the message's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call {
    pub index: u32,
    pub start: usize,
    pub bits: usize,
}

/// Largest count of calls and properties [`calls`] accepts for a class.
pub const MAX_CALL_LIMIT: u32 = 1 << 16;

/// Split a block into remote calls. Call numbers are below `limit`, the
/// receiving class's count of calls and properties, which decides how many
/// bits each number takes. `None` when the block does not divide exactly,
/// which is how a wrong `limit` shows.
pub fn calls(message: &Message, block: &Block, limit: u32) -> Option<Vec<Call>> {
    if block.has_properties || !(2..=MAX_CALL_LIMIT).contains(&limit) {
        return None;
    }
    let end = block.start + block.bits;
    let mut cursor = Cursor::new(&message.data, block.start, end);
    let mut found = Vec::new();
    while cursor.position < end {
        let index = cursor.bounded(limit)?;
        let bits = cursor.packed()? as usize;
        let start = cursor.position;
        cursor.skip(bits)?;
        found.push(Call { index, start, bits });
    }
    Some(found)
}

impl Message {
    /// One bit of the message's data, or `None` past its end.
    pub fn bit(&self, position: usize) -> Option<bool> {
        (position < self.bit_len).then(|| (self.data[position / 8] >> (position % 8)) & 1 == 1)
    }
}

/// Write `value` the way [`Cursor::bounded`] reads it back.
fn write_bounded(writer: &mut BitWriter, value: u32, limit: u32) {
    let mut written = 0u32;
    let mut mask = 1u32;
    while mask != 0 && written + mask < limit {
        let bit = value & mask != 0;
        writer.write_bit(bit);
        if bit {
            written |= mask;
        }
        mask = mask.wrapping_shl(1);
    }
}

fn write_packed(writer: &mut BitWriter, mut value: u32) {
    loop {
        let more = value >> 7 != 0;
        writer.write_bits(u64::from((value & 0x7f) << 1 | u32::from(more)), 8);
        value >>= 7;
        if !more {
            break;
        }
    }
}

/// A bunch to put into a synthetic packet.
#[derive(Debug, Clone, Default)]
pub struct SynthBunch {
    pub channel: u32,
    /// Reliable bunches carry this sequence number and the `Actor` channel name.
    pub reliable: Option<u16>,
    pub fragment: Option<Fragment>,
    /// The bunch says the receiver must know some objects first (see
    /// [`must_map`]).
    pub must_map: bool,
    pub data: Vec<u8>,
    pub data_bits: usize,
}

/// Build a packet as the game would write it. For tests and sample data.
pub fn synth_packet(sender: Sender, sequence: u16, acked: u16, bunches: &[SynthBunch]) -> Vec<u8> {
    write_packet(sender, sequence, acked, bunches, false)
}

/// [`synth_packet`], with every bunch marked as starting with an export
/// table.
pub fn synth_exports_packet(
    sender: Sender,
    sequence: u16,
    acked: u16,
    bunches: &[SynthBunch],
) -> Vec<u8> {
    write_packet(sender, sequence, acked, bunches, true)
}

fn write_packet(
    sender: Sender,
    sequence: u16,
    acked: u16,
    bunches: &[SynthBunch],
    exports: bool,
) -> Vec<u8> {
    let mut writer = BitWriter::new();
    writer.write_bits(0b00_0100, HANDLER_BITS);
    writer.write_bits(0, HISTORY_COUNT_BITS);
    writer.write_bits(u64::from(acked), SEQUENCE_BITS);
    writer.write_bits(u64::from(sequence), SEQUENCE_BITS);
    writer.write_u32(u32::MAX);
    writer.write_bit(true);
    writer.write_bits(u64::from(sequence) % 1024, JITTER_BITS);
    writer.write_bit(true);
    if sender == Sender::Server {
        writer.write_bits(50, 8);
    }
    for bunch in bunches {
        writer.write_bit(false);
        writer.write_bit(false);
        writer.write_bit(bunch.reliable.is_some());
        write_packed(&mut writer, bunch.channel);
        writer.write_bit(exports);
        writer.write_bit(bunch.must_map);
        writer.write_bit(bunch.fragment.is_some());
        if let Some(sequence) = bunch.reliable {
            writer.write_bits(u64::from(sequence), 10);
        }
        if let Some(fragment) = bunch.fragment {
            writer.write_bit(fragment.first);
            writer.write_bit(false);
            writer.write_bit(fragment.last);
        }
        if bunch.reliable.is_some() {
            writer.write_bit(true);
            write_packed(&mut writer, CHANNEL_NAME_ACTOR);
        }
        writer.write_bits(bunch.data_bits as u64, 13);
        for position in 0..bunch.data_bits {
            writer.write_bit((bunch.data[position / 8] >> (position % 8)) & 1 == 1);
        }
    }
    writer.write_bit(true);
    writer.write_bit(true);
    writer.into_bytes()
}

/// Build the data of a message holding one block for the channel's actor,
/// made of the given calls: `(number, argument bytes, argument bits)`, with
/// call numbers written for a class of `limit` calls and properties.
/// Returns the bytes and their length in bits.
pub fn synth_call_block(limit: u32, calls: &[(u32, &[u8], usize)]) -> (Vec<u8>, usize) {
    let mut body = BitWriter::new();
    for &(index, data, bits) in calls {
        write_bounded(&mut body, index, limit);
        write_packed(&mut body, bits as u32);
        for position in 0..bits {
            body.write_bit((data[position / 8] >> (position % 8)) & 1 == 1);
        }
    }
    let body_bits = body.bit_len();
    let body = body.into_bytes();
    let mut writer = BitWriter::new();
    writer.write_bit(false);
    writer.write_bit(true);
    write_packed(&mut writer, body_bits as u32);
    for position in 0..body_bits {
        writer.write_bit((body[position / 8] >> (position % 8)) & 1 == 1);
    }
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

/// A client message with one content block of remote calls for a part of
/// the channel's actor. For tests and sample data.
pub fn synth_part_call_block(
    part: u32,
    limit: u32,
    calls: &[(u32, &[u8], usize)],
) -> (Vec<u8>, usize) {
    let mut body = BitWriter::new();
    for &(index, data, bits) in calls {
        write_bounded(&mut body, index, limit);
        write_packed(&mut body, bits as u32);
        for position in 0..bits {
            body.write_bit((data[position / 8] >> (position % 8)) & 1 == 1);
        }
    }
    let body_bits = body.bit_len();
    let body = body.into_bytes();
    let mut writer = BitWriter::new();
    writer.write_bit(false);
    writer.write_bit(false);
    write_packed(&mut writer, part);
    write_packed(&mut writer, body_bits as u32);
    for position in 0..body_bits {
        writer.write_bit((body[position / 8] >> (position % 8)) & 1 == 1);
    }
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bunch(channel: u32, data: &[u8], data_bits: usize) -> SynthBunch {
        SynthBunch {
            channel,
            data: data.to_vec(),
            data_bits,
            ..SynthBunch::default()
        }
    }

    #[test]
    fn a_real_empty_packet_reads_as_a_header_and_no_bunches() {
        // An 11-byte packet the game client sent between two messages.
        let payload = [
            0x04, 0xdc, 0x58, 0x08, 0xe4, 0xff, 0xff, 0xff, 0x7f, 0x45, 0x0e,
        ];
        let packet = parse_packet(&payload, Sender::Client).unwrap();
        assert_eq!(
            packet.header,
            PacketHeader {
                sequence: 0x2408,
                acked: 0x1637,
                jitter_ms: Some(138),
                frame_time: None,
            }
        );
        assert!(packet.bunches.is_empty());
    }

    #[test]
    fn headers_and_bunches_read_back_for_both_senders() {
        for sender in [Sender::Client, Sender::Server] {
            let payload = synth_packet(
                sender,
                9000,
                77,
                &[
                    bunch(8, &[0xab, 0x01], 9),
                    SynthBunch {
                        reliable: Some(665),
                        ..bunch(300, &[0xff, 0xff, 0x07], 19)
                    },
                ],
            );
            let packet = parse_packet(&payload, sender).unwrap();
            assert_eq!(packet.header.sequence, 9000);
            assert_eq!(packet.header.acked, 77);
            assert_eq!(packet.header.jitter_ms, Some(9000 % 1024));
            assert_eq!(
                packet.header.frame_time,
                (sender == Sender::Server).then_some(50)
            );
            let [first, second] = &packet.bunches[..] else {
                panic!("expected two bunches, got {:?}", packet.bunches);
            };
            assert_eq!((first.channel, first.data_bits), (8, 9));
            assert_eq!((first.reliable, first.sequence), (false, None));
            assert_eq!(first.channel_name, None);
            assert_eq!((second.channel, second.data_bits), (300, 19));
            assert_eq!(second.sequence, Some(665));
            assert_eq!(
                second.channel_name,
                Some(ChannelName::Hardcoded(CHANNEL_NAME_ACTOR))
            );
        }
    }

    #[test]
    fn a_packet_read_as_the_other_sender_is_rejected() {
        let payload = synth_packet(Sender::Server, 1, 1, &[bunch(3, &[0x5a; 40], 317)]);
        assert!(parse_packet(&payload, Sender::Server).is_ok());
        assert!(parse_packet(&payload, Sender::Client).is_err());
    }

    #[test]
    fn handshake_packets_and_noise_are_rejected_without_panicking() {
        let mut handshake = synth_packet(Sender::Client, 1, 1, &[]);
        handshake[0] |= 1 << HANDSHAKE_BIT;
        assert_eq!(
            parse_packet(&handshake, Sender::Client),
            Err(FrameError::Handshake)
        );
        assert_eq!(parse_packet(&[], Sender::Client), Err(FrameError::TooShort));
        assert_eq!(
            parse_packet(&[0, 0, 0], Sender::Client),
            Err(FrameError::TooShort)
        );
        // A fixed pseudo-random stream: every length must come back as a
        // result, never a panic.
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let noise: Vec<u8> = (0..2048)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state & 0xff) as u8
            })
            .collect();
        for length in 0..noise.len() {
            for sender in [Sender::Client, Sender::Server] {
                let _ = parse_packet(&noise[..length], sender);
                let _ = Assembler::new().offer(&noise[..length], sender);
            }
        }
    }

    #[test]
    fn the_must_map_list_is_read_and_skipped_before_the_blocks() {
        let (block, block_bits) = synth_call_block(100, &[(7, &[0x05], 3)]);
        let mut writer = BitWriter::new();
        writer.write_bits(2, 16);
        write_packed(&mut writer, 1197);
        write_packed(&mut writer, 300_000);
        let list_bits = writer.bit_len();
        for position in 0..block_bits {
            writer.write_bit((block[position / 8] >> (position % 8)) & 1 == 1);
        }
        let bit_len = writer.bit_len();
        let message = Message {
            sender: Sender::Server,
            channel: 5,
            reliable: true,
            control: false,
            open: false,
            close: false,
            has_exports: false,
            has_must_map: true,
            data: writer.into_bytes(),
            bit_len,
        };
        assert_eq!(
            must_map(&message, 0),
            Some((vec![1197, 300_000], list_bits))
        );
        let blocks = content_blocks(&message).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].start, list_bits + 2 + 8);
        assert_eq!(
            calls(&message, &blocks[0], 100).unwrap()[0],
            Call {
                index: 7,
                start: blocks[0].start + 7 + 8,
                bits: 3,
            }
        );
        // Without the flag the same bits are read as a block, wrongly.
        let without = Message {
            has_must_map: false,
            ..message.clone()
        };
        assert_ne!(content_blocks(&without), Some(blocks));
        // A count past the limit is not a list.
        let mut writer = BitWriter::new();
        writer.write_bits(u64::from(MAX_MUST_MAP) + 1, 16);
        let bit_len = writer.bit_len();
        let long = Message {
            data: writer.into_bytes(),
            bit_len,
            ..message
        };
        assert_eq!(must_map(&long, 0), None);
        assert_eq!(content_blocks(&long), None);
    }

    #[test]
    fn a_split_message_takes_the_must_map_flag_from_any_fragment() {
        // The first fragment carries the exports flag, the last the
        // must-map flag: 1,175 of the 4,393 split server messages of ten
        // captures were laid out so.
        let part = |first, last, must_map, data: &[u8], bits| SynthBunch {
            reliable: Some(1),
            fragment: Some(Fragment { first, last }),
            must_map,
            ..bunch(4, data, bits)
        };
        let mut assembler = Assembler::new();
        let first = synth_packet(
            Sender::Server,
            1,
            0,
            &[part(true, false, false, &[0x11], 8)],
        );
        assert!(assembler.offer(&first, Sender::Server).unwrap().is_empty());
        let last = synth_packet(Sender::Server, 2, 0, &[part(false, true, true, &[0x22], 8)]);
        let done = assembler.offer(&last, Sender::Server).unwrap();
        assert_eq!(done.len(), 1);
        assert!(done[0].has_must_map);
        assert_eq!(done[0].bit_len, 16);
        // A whole bunch with the flag keeps it too.
        let whole = synth_packet(Sender::Server, 3, 0, &[part(true, true, true, &[0x33], 8)]);
        let done = assembler.offer(&whole, Sender::Server).unwrap();
        assert!(done[0].has_must_map);
        let plain = synth_packet(Sender::Server, 4, 0, &[bunch(4, &[0x44], 8)]);
        let done = assembler.offer(&plain, Sender::Server).unwrap();
        assert!(!done[0].has_must_map);
    }

    #[test]
    fn fragments_are_joined_across_packets_and_channels() {
        let part = |first, last, data: &[u8], bits| SynthBunch {
            reliable: Some(1),
            fragment: Some(Fragment { first, last }),
            ..bunch(4, data, bits)
        };
        let mut assembler = Assembler::new();
        let first = synth_packet(
            Sender::Server,
            1,
            0,
            &[part(true, false, &[0x11, 0x22], 16)],
        );
        assert!(assembler.offer(&first, Sender::Server).unwrap().is_empty());
        // Another channel's whole message arrives in between.
        let between = synth_packet(
            Sender::Server,
            2,
            0,
            &[part(false, false, &[0x33], 8), bunch(9, &[0x0f], 4)],
        );
        let done = assembler.offer(&between, Sender::Server).unwrap();
        assert_eq!(done.len(), 1);
        assert_eq!((done[0].channel, done[0].bit_len), (9, 4));
        // A fragment from the client on the same channel number is a
        // different stream, and has no first part: it is dropped.
        let stray = synth_packet(Sender::Client, 1, 0, &[part(false, true, &[0xee], 8)]);
        assert!(assembler.offer(&stray, Sender::Client).unwrap().is_empty());
        let last = synth_packet(Sender::Server, 3, 0, &[part(false, true, &[0x44, 0x01], 9)]);
        let done = assembler.offer(&last, Sender::Server).unwrap();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].channel, 4);
        assert_eq!(done[0].bit_len, 33);
        assert_eq!(done[0].data, vec![0x11, 0x22, 0x33, 0x44, 0x01]);
        assert!(done[0].reliable);
    }

    #[test]
    fn a_block_splits_into_calls_only_at_the_right_limit() {
        let (data, bit_len) = synth_call_block(
            256,
            &[(101, &[0xde, 0xad, 0xbe, 0xef, 0x01], 33), (88, &[], 0)],
        );
        let payload = synth_packet(
            Sender::Client,
            5,
            5,
            &[SynthBunch {
                reliable: Some(2),
                ..bunch(3, &data, bit_len)
            }],
        );
        let messages = Assembler::new().offer(&payload, Sender::Client).unwrap();
        let [message] = &messages[..] else {
            panic!("expected one message");
        };
        let blocks = content_blocks(message).unwrap();
        let [block] = &blocks[..] else {
            panic!("expected one block, got {blocks:?}");
        };
        assert_eq!((block.has_properties, block.part), (false, None));
        let found = calls(message, block, 256).unwrap();
        assert_eq!(
            found.iter().map(|c| (c.index, c.bits)).collect::<Vec<_>>(),
            vec![(101, 33), (88, 0)]
        );
        assert_eq!(calls(message, block, 128), None);
        assert_eq!(calls(message, block, 512), None);
        assert_eq!(calls(message, block, 1), None);
        assert_eq!(calls(message, block, MAX_CALL_LIMIT + 1), None);
    }

    #[test]
    fn call_numbers_near_the_limit_take_one_bit_fewer() {
        // With 900 calls a number needs 10 bits, unless its low 9 bits are
        // 388 or more: then a set 10th bit would pass 900, so it is not sent.
        let (data, bit_len) =
            synth_call_block(900, &[(822, &[0x01], 1), (400, &[], 0), (890, &[], 0)]);
        assert_eq!(bit_len, 2 + 8 + (10 + 8 + 1) + (9 + 8) + (10 + 8));
        let message = Message {
            sender: Sender::Client,
            channel: 4,
            reliable: true,
            control: false,
            open: false,
            close: false,
            has_exports: false,
            has_must_map: false,
            data,
            bit_len,
        };
        let blocks = content_blocks(&message).unwrap();
        let read = |limit| {
            calls(&message, &blocks[0], limit)
                .map(|found| found.iter().map(|c| (c.index, c.bits)).collect::<Vec<_>>())
        };
        let expected = vec![(822, 1), (400, 0), (890, 0)];
        assert_eq!(read(900), Some(expected.clone()));
        // Any count from 891 (above the largest number) to 912 (where 400
        // would get its 10th bit) reads the same.
        assert_eq!(read(891), Some(expected.clone()));
        assert_eq!(read(912), Some(expected.clone()));
        assert_ne!(read(913), Some(expected.clone()));
        assert_ne!(read(1024), Some(expected.clone()));
        assert_ne!(read(890), Some(expected));
        assert_eq!(message.bit(blocks[0].start + 18), Some(true));
        assert_eq!(message.bit(bit_len), None);
    }

    #[test]
    fn a_block_for_a_part_carries_the_parts_id() {
        // has properties = 0, is actor = 0, id 294762, stably named = 1,
        // then a 12-bit body.
        let mut writer = BitWriter::new();
        writer.write_bit(false);
        writer.write_bit(false);
        write_packed(&mut writer, 294_762);
        writer.write_bit(true);
        write_packed(&mut writer, 12);
        writer.write_bits(0xabc, 12);
        let bit_len = writer.bit_len();
        let message = Message {
            sender: Sender::Server,
            channel: 5,
            reliable: false,
            control: false,
            open: false,
            close: false,
            has_exports: false,
            has_must_map: false,
            data: writer.into_bytes(),
            bit_len,
        };
        let blocks = content_blocks(&message).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].part, Some(294_762));
        assert_eq!(blocks[0].bits, 12);
        // The client sends the part's id alone, without the "stably named"
        // bit: every client message of six captures splits exactly this way,
        // and 962 of the 13,208 in one of them only this way.
        let (data, bit_len) = synth_part_call_block(294_762, 100, &[(74, &[0xbc, 0x0a], 12)]);
        let from_client = Message {
            sender: Sender::Client,
            data,
            bit_len,
            ..message.clone()
        };
        let blocks = content_blocks(&from_client).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].part, Some(294_762));
        assert_eq!(
            calls(&from_client, &blocks[0], 100).unwrap(),
            vec![Call {
                index: 74,
                start: blocks[0].start + 15,
                bits: 12
            }]
        );
        // A message that opens a channel is laid out differently.
        let opening = Message {
            open: true,
            ..message
        };
        assert_eq!(content_blocks(&opening), None);
    }
}

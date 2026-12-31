//! The server's updates of a unit's attributes, the enemy's Break bar among
//! them.
//!
//! The server keeps the numbers a unit has (its largest health, its attack,
//! its shield, the bar its Break is counted on) and sends the client each
//! one that changes, by name: all of them when the unit appears, afterwards
//! only what is new. They come in a call of their own, #501 of its class, on
//! another channel than the hits.
//!
//! # Layout
//!
//! ```text
//! 1 bit    1
//! u16      count of units, then for each:
//!   u32      5
//!   2 bits   0
//!   unit     as in a hit answer
//!   name     the component that has the attributes,
//!            "AbilitySystemComponent" or "ShieldComponent"
//!   u32      count of attributes, then for each:
//!     name     the attribute
//!     u32      bytes its value takes: 4 for an f32, 1 for a u8
//!     value
//!     u32      0
//! ```
//!
//! # The Break bar
//!
//! The game's word for Break here is "Unbal", its bar counts down:
//!
//! - `UnbalMax`: the full bar. `UnbalMaxTemp` is the same number with what
//!   lowers it for a time (Daffodill's Discord takes 50 to 45 to 40).
//! - `UnbalCurrent`: what is left. It arrives after each hit that takes
//!   something, in the same packet as the hit's answer or up to a tenth of a
//!   second later, one number for all hits since the last.
//! - `BalancedState`: 1 when the bar is empty and the enemy is Broken, 0
//!   when it is over. In between the bar fills up again, in ten updates a
//!   second, and hits take nothing from it.
//! - `UnbalSpeed`: how much it fills up per second.
//!
//! The call names neither the hits nor their amounts.

use serde::Serialize;

use crate::abilities::blocks_past_exports;
use crate::bits::BitWriter;
use crate::hits::{write_name, write_unit, Name, Reader, Unit};
use crate::unreal::{calls, Message, Sender};

/// The full Break bar.
pub const BREAK_MAX: &str = "UnbalMax";
/// The full Break bar with what lowers it for a time.
pub const BREAK_MAX_NOW: &str = "UnbalMaxTemp";
/// What is left of the Break bar.
pub const BREAK_LEFT: &str = "UnbalCurrent";
/// 1 while the unit is Broken.
pub const BROKEN: &str = "BalancedState";
/// The unit's largest health: with [`BREAK_MAX`] in one update, the server
/// is describing a unit that just appeared.
pub const MAX_HEALTH: &str = "MaxHP";

/// The `u32` that starts each unit's part.
const UNIT_MARK: u32 = 5;
const MAX_UNITS: u16 = 64;
const MAX_ATTRIBUTES: u32 = 64;
const MAX_VALUE_BYTES: u32 = 16;
/// Shorter than any update: a unit with one attribute.
const MIN_BITS: usize = 400;
/// Counts of calls tried for the class, whose number is not sent: the call
/// is #501 and takes 9 bits.
const CALL_LIMITS: std::ops::RangeInclusive<u32> = 502..=512;

/// One attribute's value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum Value {
    Number(f32),
    Byte(u8),
}

/// New values for some attributes of one unit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AttributeUpdate {
    pub unit: Unit,
    /// The part of the unit that has the attributes.
    pub component: String,
    pub values: Vec<(String, Value)>,
}

impl AttributeUpdate {
    /// The new value of a number, when the update has it.
    pub fn number(&self, name: &str) -> Option<f32> {
        self.values.iter().find_map(|(key, value)| match value {
            Value::Number(number) if key == name => Some(*number),
            _ => None,
        })
    }

    /// The new value of a byte, when the update has it.
    pub fn byte(&self, name: &str) -> Option<u8> {
        self.values.iter().find_map(|(key, value)| match value {
            Value::Byte(byte) if key == name => Some(*byte),
            _ => None,
        })
    }
}

/// The attribute updates among a message's calls, in order.
pub fn read(message: &Message) -> Vec<AttributeUpdate> {
    if message.sender != Sender::Server || message.bit_len < MIN_BITS {
        return Vec::new();
    }
    let mut found = Vec::new();
    for block in blocks_past_exports(message).unwrap_or_default() {
        if block.part.is_some() || block.has_properties || block.bits < MIN_BITS {
            continue;
        }
        // As for hits: only the right count of calls gives calls that parse.
        for limit in CALL_LIMITS.rev() {
            let updates: Vec<AttributeUpdate> = calls(message, &block, limit)
                .unwrap_or_default()
                .iter()
                .filter(|call| call.bits >= MIN_BITS)
                .filter_map(|call| parse_update(&message.data, call.start, call.bits))
                .flatten()
                .collect();
            if !updates.is_empty() {
                found.extend(updates);
                break;
            }
        }
    }
    found
}

/// Read an update from the `bits` bits of `data` that start at bit `start`.
/// `None` unless the layout fits those bits exactly.
pub fn parse_update(data: &[u8], start: usize, bits: usize) -> Option<Vec<AttributeUpdate>> {
    let mut reader = Reader::new(data, start, bits)?;
    if !reader.bit()? {
        return None;
    }
    let count = reader.u16()?;
    if count == 0 || count > MAX_UNITS {
        return None;
    }
    let mut updates = Vec::new();
    for _ in 0..count {
        if reader.u32()? != UNIT_MARK {
            return None;
        }
        reader.zero(2)?;
        let unit = reader.unit()?;
        let component = text(&mut reader)?;
        let count = reader.u32()?;
        if count > MAX_ATTRIBUTES {
            return None;
        }
        let mut values = Vec::new();
        for _ in 0..count {
            let name = text(&mut reader)?;
            match reader.u32()? {
                4 => values.push((name, Value::Number(reader.f32()?))),
                1 => values.push((name, Value::Byte(reader.take(8)? as u8))),
                // No such value was seen; its length is enough to pass it.
                bytes if bytes <= MAX_VALUE_BYTES => reader.skip(bytes as usize * 8)?,
                _ => return None,
            }
            reader.zero(32)?;
        }
        updates.push(AttributeUpdate {
            unit,
            component,
            values,
        });
    }
    reader.done().then_some(updates)
}

fn text(reader: &mut Reader) -> Option<String> {
    match reader.name()? {
        Name::Text(text) => Some(text),
        Name::Builtin => None,
    }
}

/// The arguments of an update, as the game writes them. For tests and sample
/// data.
pub fn synth_update(updates: &[AttributeUpdate]) -> (Vec<u8>, usize) {
    let mut writer = BitWriter::new();
    writer.write_bit(true);
    writer.write_bits(updates.len() as u64, 16);
    for update in updates {
        writer.write_u32(UNIT_MARK);
        writer.write_bits(0, 2);
        write_unit(&mut writer, &update.unit);
        write_name(&mut writer, Some(&update.component));
        writer.write_u32(update.values.len() as u32);
        for (name, value) in &update.values {
            write_name(&mut writer, Some(name));
            match value {
                Value::Number(number) => {
                    writer.write_u32(4);
                    writer.write_u32(number.to_bits());
                }
                Value::Byte(byte) => {
                    writer.write_u32(1);
                    writer.write_bits(u64::from(*byte), 8);
                }
            }
            writer.write_u32(0);
        }
    }
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unreal::synth_call_block;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    const BOSS: Unit = Unit::Entity {
        id: [0x34dc_6656, 0x404d_d7fb, 0xa967_8fac, 0x3818_cfcc],
        group: 0,
        member: 0,
        extra: 0,
    };

    // The arguments of three calls the server sent in a recorded fight with
    // the Nestbound Bird: after the second hit, when its bar was emptied,
    // and when it had filled up again.
    const AFTER_A_HIT: &str = "03000a00000080951937cdfe751310ebe3592af333060e0000000000000000000000800b00008020b134b634\
        babca9bc39bab2b6a1b736b837b732373a0000000080000000000d000000556e62616c43757272656e7400000000000400000048218b42\
        00000000";
    const BROKEN_NOW: &str = "03000a00000080951937cdfe751310ebe3592af333060e0000000000000000000000800b00008020b134b634b\
        abca9bc39bab2b6a1b736b837b732373a0000000000010000000e00000042616c616e636564537461746500000000000100000001000000\
        001a000000aadcc4c2d886eae4e4cadce8000000000008000000000000000000000000";
    const OVER: &str = "03000a00000080951937cdfe751310ebe3592af333060e0000000000000000000000800b00008020b134b634babca9b\
        c39bab2b6a1b736b837b732373a0000000000010000000d000000556e62616c43757272656e7400000000000400000000008c42000000001\
        c00000084c2d8c2dcc6cac8a6e8c2e8ca000000000002000000000000000000";

    #[test]
    fn recorded_updates_give_the_break_bar() {
        let read = |hex: &str, bits| {
            let mut updates = parse_update(&bytes(hex), 0, bits).expect("an update");
            assert_eq!(updates.len(), 1);
            let update = updates.remove(0);
            assert_eq!(update.unit, BOSS);
            assert_eq!(update.component, "AbilitySystemComponent");
            (update.number(BREAK_LEFT), update.byte(BROKEN))
        };
        assert_eq!(read(AFTER_A_HIT, 824), (Some(69.565), None));
        assert_eq!(read(BROKEN_NOW, 1073), (Some(0.0), Some(1)));
        assert_eq!(read(OVER, 1073), (Some(70.0), Some(0)));
    }

    #[test]
    fn an_update_must_fit_its_bits_exactly() {
        let data = bytes(AFTER_A_HIT);
        assert_eq!(parse_update(&data, 0, 823), None);
        assert_eq!(parse_update(&data, 1, 823), None);
        assert_eq!(parse_update(&[0u8; 100], 0, 800), None);
    }

    #[test]
    fn updates_are_found_among_the_calls_of_a_message() {
        let update = |unit, component: &str, values: &[(&str, Value)]| AttributeUpdate {
            unit,
            component: component.to_owned(),
            values: values
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
        };
        let updates = vec![
            update(
                BOSS,
                "AbilitySystemComponent",
                &[(BREAK_MAX, Value::Number(70.0)), (BROKEN, Value::Byte(0))],
            ),
            update(BOSS, "ShieldComponent", &[]),
        ];
        let (arguments, bits) = synth_update(&updates);
        let (data, bit_len) = synth_call_block(512, &[(17, &[0xff], 5), (501, &arguments, bits)]);
        let mut message = Message {
            sender: Sender::Server,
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
        assert_eq!(read(&message), updates);
        message.sender = Sender::Client;
        assert!(read(&message).is_empty());
    }
}

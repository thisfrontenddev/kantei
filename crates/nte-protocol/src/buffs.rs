//! Buffs: the gameplay effects active on a character, as the server
//! replicates them.
//!
//! A character's ability component keeps its active effects in a list the
//! engine calls a fast array (`FActiveGameplayEffectsContainer`). The server
//! sends the list's changes in the component's property blocks: each change
//! is a field of the block with its length in bits, and holds a header of
//! four 32-bit numbers (the list's key, the key the change builds on, how
//! many items are deleted and how many changed), the ids of the deleted
//! items, then each changed item: its id, one set bit, and its properties
//! as pairs of a handle and a value until a handle of 0.
//!
//! The handles are the item's properties in the engine's order; the ones
//! read here are:
//!
//! | Handle | Property | Value |
//! | --- | --- | --- |
//! | 1 | the effect's class | the id of its default object, named in an export table |
//! | 3 | duration | seconds, `-1` for one that lasts until removed |
//! | 4 | period | seconds between ticks, 0 for none |
//! | 9 | stack count | an integer |
//! | 15 | start time | the server's clock, seconds |
//!
//! Handle 11 holds the effect's context (who applied it, through which
//! ability), which the game extends with fields of its own that this module
//! does not know. The walk stops there; when more items follow in the same
//! change, the next is found by its shape: an id near the last one, the set
//! bit, handle 1 and a class the caller knows. A new item carries handles 1
//! to 11; a changed one carries only what changed (its stacks, its start
//! time, its context).
//!
//! A deleted item is one the server removed: the buff ended. An item's
//! duration says when it will end if nothing removes it first.
//!
//! What the module does not read: the attributes an effect modifies and by
//! how much (handle 2 and 8), the tags (6 and 7), and the game's own context
//! fields. The list's shape was worked out from one character's open-world
//! fight; the field wrapper around it is the engine's, so a wrong find is
//! unlikely, but a list of another kind with the same wrapper (the
//! character's abilities) is told apart by what its items' classes are,
//! which is the caller's part.

use crate::abilities::blocks_past_exports;
use crate::bits::{BitReader, BitWriter};
use crate::unreal::{Message, Sender};

/// Keys count the list's changes since the channel opened.
const MAX_KEY: i32 = 1 << 24;
/// A change builds on a key at most this far back.
const MAX_KEY_STEP: i32 = 4096;
const MAX_DELETED: i32 = 64;
const MAX_CHANGED: i32 = 64;
/// Bits of a header: four 32-bit numbers.
const HEADER_BITS: usize = 128;
/// The field's payload starts with one bit that says the items carry
/// handles.
const WRAPPER_BITS: usize = 1;
/// An item's id is within this of the one before it in the same change.
const ID_RANGE: i32 = 256;
/// The least bits an item takes: id, the set bit, handle 1 and its class.
const MIN_ITEM_BITS: usize = 32 + 1 + 8 + 8;
const MAX_ARRAY: u16 = 256;
/// Item ids count the items the list ever held.
const MAX_ID: i32 = 1 << 20;
const MAX_TAGS: u64 = 63;

/// One change of a character's list of active effects.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectDelta {
    /// The part of the character the list belongs to: its ability
    /// component.
    pub part: u32,
    pub key: i32,
    pub base: i32,
    /// The items the server removed.
    pub deleted: Vec<i32>,
    /// The items added or changed, as far as they could be read.
    pub items: Vec<EffectItem>,
    /// Items the change held that could not be read: their place was lost
    /// behind fields this module does not know.
    pub unread: u32,
}

/// One active effect, new or changed. A field is `None` when the change
/// did not carry it.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectItem {
    pub id: i32,
    /// The id of the effect class's default object.
    pub class: Option<u32>,
    pub duration: Option<f32>,
    pub period: Option<f32>,
    pub stacks: Option<i32>,
    /// When the effect started, on the server's clock.
    pub started_at: Option<f32>,
}

/// The effect's class a default object's path belongs to:
/// `Buff_Nitsa_Level4_DamageUp` for
/// `…/Buff_Nitsa_Level4_DamageUp.Default__Buff_Nitsa_Level4_DamageUp_C`.
/// `None` for a path that is not a blueprint's default object.
pub fn effect_class(path: &str) -> Option<&str> {
    let object = path.rsplit('.').next()?;
    object.strip_prefix("Default__")?.strip_suffix("_C")
}

/// The changes of active-effect lists in a server message. `is_class` says
/// whether an id is the default object of a class the caller knows from
/// the export tables: it tells a following item from the unknown fields of
/// the one before it.
pub fn read(message: &Message, is_class: impl Fn(u32) -> bool) -> Vec<EffectDelta> {
    if message.sender != Sender::Server {
        return Vec::new();
    }
    let Some(blocks) = blocks_past_exports(message) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for block in blocks {
        // A block that carries only the list's change has no other
        // properties: its header bit for them is clear.
        let Some(part) = block.part else {
            continue;
        };
        for delta in read_block(
            &message.data,
            block.start,
            block.start + block.bits,
            &is_class,
        ) {
            found.push(EffectDelta { part, ..delta });
        }
    }
    found
}

/// The changes in one property block, between bits `start` and `end` of
/// `data`. Their part is 0.
pub fn read_block(
    data: &[u8],
    start: usize,
    end: usize,
    is_class: &impl Fn(u32) -> bool,
) -> Vec<EffectDelta> {
    let mut found = Vec::new();
    let mut position = start + WRAPPER_BITS + 8;
    while position + HEADER_BITS <= end {
        let Some((delta, payload_end)) = read_change(data, position, end, is_class) else {
            position += 1;
            continue;
        };
        found.push(delta);
        position = payload_end + WRAPPER_BITS + 8;
    }
    found
}

/// Read a change whose header starts at `position`, when one does: its
/// field wrapper must agree with it. Gives the change and where its field
/// ends.
fn read_change(
    data: &[u8],
    position: usize,
    end: usize,
    is_class: &impl Fn(u32) -> bool,
) -> Option<(EffectDelta, usize)> {
    let mut reader = BitReader::at(data, position);
    let key = reader.read_i32()?;
    let base = reader.read_i32()?;
    let deletes = reader.read_i32()?;
    let changed = reader.read_i32()?;
    let plausible = (1..=MAX_KEY).contains(&key)
        && (0..key).contains(&base)
        && key - base <= MAX_KEY_STEP
        && (0..=MAX_DELETED).contains(&deletes)
        && (0..=MAX_CHANGED).contains(&changed)
        && deletes + changed >= 1;
    if !plausible {
        return None;
    }
    let least = WRAPPER_BITS + HEADER_BITS + 32 * (deletes + changed) as usize;
    let payload_end = wrapped(data, position, end, least, changed == 0)?;
    let mut deleted = Vec::with_capacity(deletes as usize);
    for _ in 0..deletes {
        deleted.push(reader.read_i32()?);
    }
    let mut items = Vec::new();
    let mut unread = 0;
    let mut at = reader.bit_position();
    for index in 0..changed {
        let mut reader = BitReader::at(data, at);
        let id = reader.read_i32()?;
        // A listed item always carries properties: the bit after its id is
        // set. Anything else is not a change of the list.
        if reader.bit_position() > payload_end
            || !(0..=MAX_ID).contains(&id)
            || !reader.read_bit()?
        {
            return None;
        }
        let (item, item_end) = walk_item(data, reader.bit_position(), payload_end, id);
        let last = index + 1 == changed;
        items.push(item);
        match item_end {
            Some(next) if next <= payload_end => at = next,
            _ if last => break,
            _ => match next_item(data, at + MIN_ITEM_BITS, payload_end, id, is_class) {
                Some(next) => at = next,
                None => {
                    unread = (changed - index - 1) as u32;
                    break;
                }
            },
        }
    }
    Some((
        EffectDelta {
            part: 0,
            key,
            base,
            deleted,
            items,
            unread,
        },
        payload_end,
    ))
}

/// The end of the field whose payload starts one bit before the header at
/// `position`: just before the payload sits its length in bits, packed. The
/// length must be at least `least`, exactly so for a change without items,
/// and must keep the field inside the block.
fn wrapped(data: &[u8], position: usize, end: usize, least: usize, exact: bool) -> Option<usize> {
    let payload = position.checked_sub(WRAPPER_BITS)?;
    if !BitReader::at(data, payload).read_bit()? {
        return None;
    }
    (1..=3usize)
        .filter_map(|bytes| {
            let mut reader = BitReader::at(data, payload.checked_sub(8 * bytes)?);
            let length = packed(&mut reader)? as usize;
            (reader.bit_position() == payload
                && length >= least
                && (!exact || length == least)
                && payload + length <= end)
                .then_some(payload + length)
        })
        .next()
}

/// Walk an item's properties from `start`, just after its set bit. Gives
/// what was read and where the item ends, when the walk reached its end.
fn walk_item(data: &[u8], start: usize, end: usize, id: i32) -> (EffectItem, Option<usize>) {
    let mut item = EffectItem {
        id,
        class: None,
        duration: None,
        period: None,
        stacks: None,
        started_at: None,
    };
    let mut reader = BitReader::at(data, start);
    let walked = (|| -> Option<usize> {
        loop {
            if reader.bit_position() + 8 > end {
                return None;
            }
            match packed(&mut reader)? {
                0 => return Some(reader.bit_position()),
                1 => item.class = Some(packed(&mut reader)?),
                2 => modified_attributes(&mut reader)?,
                3 => item.duration = Some(f32::from_bits(reader.read_u32()?)),
                4 => item.period = Some(f32::from_bits(reader.read_u32()?)),
                5 | 12 => {
                    reader.read_u32()?;
                }
                6 | 7 => tags(&mut reader)?,
                8 => numbers(&mut reader)?,
                9 => item.stacks = Some(reader.read_i32()?),
                10 | 14 => numbers(&mut reader)?,
                13 => prediction_key(&mut reader)?,
                15 => item.started_at = Some(f32::from_bits(reader.read_u32()?)),
                // The context, followed by the game's own fields.
                _ => return None,
            }
        }
    })();
    (item, walked)
}

/// Find the next item from `from` on: an id within [`ID_RANGE`] of `last`,
/// the set bit, handle 1 and either a class the caller knows or a class
/// followed by handle 2 or 3, which a new item always carries.
fn next_item(
    data: &[u8],
    from: usize,
    end: usize,
    last: i32,
    is_class: &impl Fn(u32) -> bool,
) -> Option<usize> {
    let mut position = from;
    while position + MIN_ITEM_BITS <= end {
        let mut reader = BitReader::at(data, position);
        let id = reader.read_i32()?;
        let fits = id >= 0
            && id != last
            && (id - last).abs() <= ID_RANGE
            && reader.read_bit()?
            && reader.read_u8()? == 2;
        if fits {
            if let Some(class) = packed(&mut reader) {
                let next = reader.read_u8();
                if class != 0 && (is_class(class) || matches!(next, Some(4) | Some(6))) {
                    return Some(position);
                }
            }
        }
        position += 1;
    }
    None
}

/// A number in 7-bit groups, each preceded by a bit that says whether
/// another group follows.
fn packed(reader: &mut BitReader) -> Option<u32> {
    let mut value = 0u32;
    for group in 0..5 {
        let byte = u32::from(reader.read_u8()?);
        value |= (byte >> 1).checked_shl(7 * group)?;
        if byte & 1 == 0 {
            return Some(value);
        }
    }
    None
}

/// A name: a built-in one by number, else as text with a number.
fn name(reader: &mut BitReader) -> Option<()> {
    if reader.read_bit()? {
        packed(reader)?;
    } else {
        reader.read_fstring()?;
        reader.read_i32()?;
    }
    Some(())
}

/// An array of items with one 32-bit value each, as the engine writes it:
/// a 16-bit count, then handle-value pairs until a handle of 0.
fn numbers(reader: &mut BitReader) -> Option<()> {
    if reader.read_u16()? > MAX_ARRAY {
        return None;
    }
    loop {
        if packed(reader)? == 0 {
            return Some(());
        }
        reader.read_u32()?;
    }
}

/// The attributes an effect modified: each has a name as text, the name
/// again as a field path with its owner, the attribute set and the amount.
fn modified_attributes(reader: &mut BitReader) -> Option<()> {
    if reader.read_u16()? > MAX_ARRAY {
        return None;
    }
    loop {
        let handle = packed(reader)?;
        if handle == 0 {
            return Some(());
        }
        match (handle - 1) % 4 {
            0 => {
                reader.read_fstring()?;
            }
            1 => {
                let count = reader.read_i32()?;
                if !(0..=8).contains(&count) {
                    return None;
                }
                for _ in 0..count {
                    name(reader)?;
                }
                packed(reader)?;
            }
            2 => {
                packed(reader)?;
            }
            _ => {
                reader.read_u32()?;
            }
        }
    }
}

/// A container of gameplay tags: a bit for an empty one, else a 6-bit
/// count and the tags, each with two bits that say they come as names.
fn tags(reader: &mut BitReader) -> Option<()> {
    if reader.read_bit()? {
        return Some(());
    }
    let count = reader.read_bits(6)?;
    if count > MAX_TAGS {
        return None;
    }
    for _ in 0..count {
        // A tag by index or by a dynamic table is not read.
        if reader.read_bit()? || reader.read_bit()? {
            return None;
        }
        name(reader)?;
    }
    Some(())
}

/// A prediction key: whether it is valid, whether the server made it, and
/// the key when valid.
fn prediction_key(reader: &mut BitReader) -> Option<()> {
    let valid = reader.read_bit()?;
    reader.read_bit()?;
    if valid {
        reader.read_bits(16)?;
    }
    Some(())
}

/// An item of a made-up change, for tests and sample data.
#[derive(Debug, Clone, Default)]
pub struct SynthItem {
    pub id: i32,
    pub class: Option<u32>,
    pub duration: Option<f32>,
    pub stacks: Option<i32>,
    pub started_at: Option<f32>,
    /// Bits of the game's own context fields after handle 11, which the
    /// reader does not know. The item ends with a handle of 0 after them.
    pub context_bits: usize,
}

fn write_packed(writer: &mut BitWriter, mut value: u32) {
    loop {
        let group = (value & 0x7f) as u8;
        value >>= 7;
        writer.write_bits(u64::from((group << 1) | u8::from(value != 0)), 8);
        if value == 0 {
            return;
        }
    }
}

/// The payload of a field that carries one change of the list.
fn synth_payload(key: i32, base: i32, deleted: &[i32], items: &[SynthItem]) -> BitWriter {
    let mut payload = BitWriter::new();
    payload.write_bit(true);
    payload.write_i32(key);
    payload.write_i32(base);
    payload.write_i32(deleted.len() as i32);
    payload.write_i32(items.len() as i32);
    for &id in deleted {
        payload.write_i32(id);
    }
    for item in items {
        payload.write_i32(item.id);
        payload.write_bit(true);
        if let Some(class) = item.class {
            write_packed(&mut payload, 1);
            write_packed(&mut payload, class);
        }
        if let Some(duration) = item.duration {
            write_packed(&mut payload, 3);
            payload.write_u32(duration.to_bits());
            write_packed(&mut payload, 4);
            payload.write_u32(0);
            write_packed(&mut payload, 5);
            payload.write_u32(1f32.to_bits());
            write_packed(&mut payload, 6);
            payload.write_bit(true);
            write_packed(&mut payload, 7);
            payload.write_bit(true);
        }
        if let Some(stacks) = item.stacks {
            write_packed(&mut payload, 9);
            payload.write_i32(stacks);
        }
        if item.context_bits > 0 {
            write_packed(&mut payload, 11);
            // A valid context of the first struct kind, with no fields.
            payload.write_bit(true);
            payload.write_bits(0, 8);
            payload.write_bits(0, 7);
            for bit in 0..item.context_bits {
                payload.write_bit(bit % 3 == 1);
            }
        }
        if let Some(started_at) = item.started_at {
            write_packed(&mut payload, 15);
            payload.write_u32(started_at.to_bits());
        }
        write_packed(&mut payload, 0);
    }
    payload
}

/// The data of a server message with one property block for `part`, whose
/// properties are a float and then a change of the part's list of active
/// effects. Returns the bytes and their length in bits.
pub fn synth_effect_block(
    part: u32,
    key: i32,
    base: i32,
    deleted: &[i32],
    items: &[SynthItem],
) -> (Vec<u8>, usize) {
    let payload = synth_payload(key, base, deleted, items);
    let payload_bits = payload.bit_len();
    let payload = payload.into_bytes();
    let mut body = BitWriter::new();
    // A replicated property with handle 18, then the end of the properties.
    write_packed(&mut body, 18);
    body.write_u32(1234.5f32.to_bits());
    write_packed(&mut body, 0);
    // The field: its index in the class, then the payload with its length.
    body.write_bits(9, 8);
    write_packed(&mut body, payload_bits as u32);
    for position in 0..payload_bits {
        body.write_bit((payload[position / 8] >> (position % 8)) & 1 == 1);
    }
    let body_bits = body.bit_len();
    let body = body.into_bytes();
    let mut writer = BitWriter::new();
    writer.write_bit(true);
    writer.write_bit(false);
    write_packed(&mut writer, part);
    // The part has a stable name: no class follows.
    writer.write_bit(true);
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
    use crate::unreal::Message;

    /// The property block of Nitsa's ability component in which the server
    /// added the cooldown of her Super Skill: `GE_CoolDownBase`, 0.1 s,
    /// item 51, keys 103 on 102. Its context names the character and the
    /// ability, then 107 bits of the game's own.
    const ADDED: &str = "240ae8a1ca020000f0e751b8ae0740010000000080c42bc23300000033000000000000800000008019000080025b1206cdcccc3d08000000000a0000803f0c1d4a040000005804785415b95415b91c4f595415b90000c000008009d2c0c30a051c09";
    const ADDED_BITS: usize = 789;
    /// The block 51 ms later that removed it: keys 105 on 103.
    const REMOVED: &str =
        "240ae8a1ca020000f0e751b8ae0740010000000080c490c03400008033000080000000000000008019000000";
    const REMOVED_BITS: usize = 351;
    const COOLDOWN_CLASS: u32 = 1197;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    fn message(data: Vec<u8>, bit_len: usize) -> Message {
        Message {
            sender: Sender::Server,
            channel: 5,
            reliable: true,
            control: false,
            open: false,
            close: false,
            has_exports: false,
            has_must_map: false,
            data,
            bit_len,
        }
    }

    #[test]
    fn a_recorded_addition_gives_the_class_duration_and_stacks() {
        let deltas = read_block(&bytes(ADDED), 0, ADDED_BITS, &|_| false);
        assert_eq!(deltas.len(), 1);
        let delta = &deltas[0];
        assert_eq!((delta.key, delta.base), (103, 102));
        assert!(delta.deleted.is_empty());
        assert_eq!(delta.unread, 0);
        assert_eq!(
            delta.items,
            [EffectItem {
                id: 51,
                class: Some(COOLDOWN_CLASS),
                duration: Some(0.1),
                period: Some(0.0),
                stacks: Some(1),
                started_at: None,
            }]
        );
    }

    #[test]
    fn a_recorded_removal_names_the_item() {
        let deltas = read_block(&bytes(REMOVED), 0, REMOVED_BITS, &|_| false);
        assert_eq!(deltas.len(), 1);
        assert_eq!((deltas[0].key, deltas[0].base), (105, 103));
        assert_eq!(deltas[0].deleted, [51]);
        assert!(deltas[0].items.is_empty());
    }

    #[test]
    fn a_removal_whose_field_is_a_bit_short_is_not_taken() {
        // The field's length must be exactly the header and the deletion.
        assert!(read_block(&bytes(REMOVED), 0, REMOVED_BITS - 1, &|_| false).is_empty());
    }

    #[test]
    fn a_made_up_block_reads_back_with_its_part() {
        // A changed item first: its end is known. Then two new ones, whose
        // context hides their ends, and a new one without a context.
        let items = [
            SynthItem {
                id: 6,
                stacks: Some(2),
                ..SynthItem::default()
            },
            SynthItem {
                id: 7,
                class: Some(900),
                duration: Some(30.0),
                stacks: Some(5),
                context_bits: 155,
                ..SynthItem::default()
            },
            SynthItem {
                id: 8,
                class: Some(901),
                duration: Some(-1.0),
                stacks: Some(1),
                context_bits: 83,
                ..SynthItem::default()
            },
            SynthItem {
                id: 9,
                class: Some(900),
                duration: Some(2.0),
                started_at: Some(500.5),
                ..SynthItem::default()
            },
        ];
        let (data, bits) = synth_effect_block(381_230, 73, 63, &[5], &items);
        let known = |id: u32| (900..=901).contains(&id);
        let deltas = read(&message(data, bits), known);
        assert_eq!(deltas.len(), 1);
        let delta = &deltas[0];
        assert_eq!(delta.part, 381_230);
        assert_eq!((delta.key, delta.base), (73, 63));
        assert_eq!(delta.deleted, [5]);
        assert_eq!(delta.unread, 0);
        let read: Vec<_> = delta
            .items
            .iter()
            .map(|item| {
                (
                    item.id,
                    item.class,
                    item.duration,
                    item.stacks,
                    item.started_at,
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                (6, None, None, Some(2), None),
                (7, Some(900), Some(30.0), Some(5), None),
                (8, Some(901), Some(-1.0), Some(1), None),
                (9, Some(900), Some(2.0), None, Some(500.5)),
            ]
        );
    }

    #[test]
    fn a_new_item_of_an_unknown_class_is_found_but_a_changed_one_behind_it_is_not() {
        let items = [
            SynthItem {
                id: 7,
                class: Some(900),
                duration: Some(30.0),
                context_bits: 40,
                ..SynthItem::default()
            },
            SynthItem {
                id: 8,
                class: Some(777),
                duration: Some(2.0),
                context_bits: 40,
                ..SynthItem::default()
            },
            SynthItem {
                id: 3,
                stacks: Some(4),
                ..SynthItem::default()
            },
        ];
        let (data, bits) = synth_effect_block(12, 2, 1, &[], &items);
        let deltas = read(&message(data, bits), |id| id == 900);
        assert_eq!(deltas.len(), 1);
        let ids: Vec<i32> = deltas[0].items.iter().map(|item| item.id).collect();
        assert_eq!(ids, [7, 8]);
        assert_eq!(deltas[0].unread, 1);
    }

    #[test]
    fn a_client_message_gives_nothing() {
        let (data, bits) = synth_effect_block(12, 2, 1, &[3], &[]);
        let mut from_client = message(data, bits);
        from_client.sender = Sender::Client;
        assert!(read(&from_client, |_| true).is_empty());
    }

    #[test]
    fn the_class_of_an_effect_comes_from_its_default_object() {
        assert_eq!(
            effect_class(
                "/Game/Buff/Buff_Nitsa_Level4_DamageUp.Default__Buff_Nitsa_Level4_DamageUp_C"
            ),
            Some("Buff_Nitsa_Level4_DamageUp")
        );
        assert_eq!(effect_class("/Game/Buff/Buff_X.Buff_X_C"), None);
        assert_eq!(
            effect_class("Default__GA_Nitsa_Skill_C"),
            Some("GA_Nitsa_Skill")
        );
    }
}

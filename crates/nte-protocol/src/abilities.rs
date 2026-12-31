//! Abilities: which of a character's abilities a skill call is for.
//!
//! A skill call ([`crate::skills`]) starts with a number that stands for one
//! of the character's abilities. The server hands that number out when it
//! gives the character the ability, and says which ability it is in two
//! steps, both on the character's channel:
//!
//! 1. **An export table** at the start of a message names assets the
//!    message refers to, each with a short id for the rest of the session:
//!
//!    ```text
//!    1 bit    0
//!    i32      count of entries, then for each, an object:
//!      packed   the object's id; 0 ends a chain of outers
//!      u8       flags: 1 a path follows, 2 not to be loaded, 4 a checksum follows
//!      object   with flag 1: the object this one is in (its package), the same way
//!      string   with flag 1: the object's name, or the package's path
//!      u32      with flag 4: a checksum
//!    ```
//!
//!    An ability is named by its default object: the package
//!    `/Game/Blueprints/Abilities/Player/Ability_078_Nitsa/GA_Nitsa_UltraSkill`
//!    and in it `Default__GA_Nitsa_UltraSkill_C`.
//!
//! 2. **The character's list of abilities** follows in the same message, among
//!    replicated properties that are not decoded otherwise. Each ability in
//!    it holds
//!
//!    ```text
//!    i32      the ability's handle
//!    u8       4
//!    packed   the id of the ability's default object
//!    ```
//!
//!    and is found by that shape. A skill call's number is the handle
//!    doubled plus one.
//!
//! The server sends a character's whole list when the character appears
//! (at login for the team), and again with each ability it adds during play
//! (`GA_Zankou_UltraSkillForce`, `GA_Nitsa_Super_Skill`). A capture that
//! starts mid-session only has the later ones.
//!
//! Checked on a capture that starts with a login: of the 19 numbers its
//! skill calls use, the 14 whose ability belongs to one character get that
//! character's ability (`GA_Nitsa_Melee` for the calls with `Melee1`,
//! `GA_Nitsa_UltraSkill` for the one without a section name), and none gets
//! a wrong one. The other five are abilities whose default object the
//! server did not name in that capture.

use crate::bits::{BitReader, BitWriter};
use crate::unreal::{content_blocks_from, must_map, Block, Message, Sender};

/// The byte between an ability's handle and its default object in the list.
const SPEC_MARK: u64 = 4;
/// The lists come in messages much longer than this.
const MIN_LIST_BITS: usize = 400;
const MAX_EXPORTS: usize = 256;
const MAX_DEPTH: usize = 8;

/// An asset the server named, with the id it uses for it afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub id: u32,
    /// The package's path, or the package's path, a dot and the object's
    /// name. The name alone when the package was named in an earlier message.
    pub path: String,
}

/// The export table a message starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportTable {
    pub exports: Vec<Export>,
    /// The bit at which the rest of the message starts.
    pub content_start: usize,
}

/// An entry of a character's list of abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbilitySpec {
    pub handle: u32,
    /// The id of the ability's default object, from an export table.
    pub default_object: u32,
}

/// The handle of the ability a skill call's number stands for.
pub fn handle_of(ability_id: u32) -> u32 {
    ability_id >> 1
}

/// The ability a default object's path belongs to: `GA_Nitsa_UltraSkill`
/// for `…/GA_Nitsa_UltraSkill.Default__GA_Nitsa_UltraSkill_C`. `None` for
/// anything that is not an ability's default object.
pub fn ability_class(path: &str) -> Option<&str> {
    let object = path.rsplit('.').next()?;
    let class = object.strip_prefix("Default__")?.strip_suffix("_C")?;
    class.starts_with("GA_").then_some(class)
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

/// Read one object of an export table, adding what it names to `found`.
/// Gives the object's path: empty for "no object", `None` for an object the
/// server named earlier.
fn object(reader: &mut BitReader, found: &mut Vec<Export>, depth: usize) -> Option<Option<String>> {
    if depth > MAX_DEPTH {
        return None;
    }
    let id = packed(reader)?;
    if id == 0 {
        return Some(Some(String::new()));
    }
    let flags = reader.read_u8()?;
    if flags > 7 {
        return None;
    }
    if flags & 1 == 0 {
        return Some(None);
    }
    let outer = object(reader, found, depth + 1)?;
    let name = reader.read_fstring()?;
    if flags & 4 != 0 {
        reader.read_u32()?;
    }
    let path = match outer {
        Some(outer) if !outer.is_empty() => format!("{outer}.{name}"),
        _ => name,
    };
    found.push(Export {
        id,
        path: path.clone(),
    });
    Some(Some(path))
}

/// The export table of a server message that starts with one.
pub fn exports(message: &Message) -> Option<ExportTable> {
    if message.sender != Sender::Server || !message.has_exports {
        return None;
    }
    let mut reader = BitReader::new(&message.data);
    // A set first bit announces a table of another kind.
    if reader.read_bit()? {
        return None;
    }
    let count = usize::try_from(reader.read_i32()?).ok()?;
    if count > MAX_EXPORTS {
        return None;
    }
    let mut found = Vec::new();
    for _ in 0..count {
        object(&mut reader, &mut found, 0)?;
    }
    let content_start = reader.bit_position();
    (content_start <= message.bit_len).then_some(ExportTable {
        exports: found,
        content_start,
    })
}

/// The content blocks of a message, also of one from the server that starts
/// with an export table. The server puts the names a message needs in front
/// of whatever the message carries, so any call can sit behind one.
pub fn blocks_past_exports(message: &Message) -> Option<Vec<Block>> {
    let start = if message.has_exports {
        exports(message)?.content_start
    } else {
        0
    };
    content_blocks_from(message, must_map(message, start)?.1)
}

/// Up to 57 bits of `data` from bit `position` on, the first as the lowest.
fn window(data: &[u8], position: usize) -> u64 {
    let byte = position / 8;
    let mut buffer = [0u8; 8];
    let end = (byte + 8).min(data.len());
    buffer[..end - byte].copy_from_slice(&data[byte..end]);
    u64::from_le_bytes(buffer) >> (position % 8)
}

/// The entries of a character's list of abilities in a server message,
/// looked for from bit `from_bit` on. `is_ability` says whether an id is an
/// ability's default object: the list is found by its shape, so only a
/// known id makes an entry.
pub fn ability_specs(
    message: &Message,
    from_bit: usize,
    is_ability: impl Fn(u32) -> bool,
) -> Vec<AbilitySpec> {
    let mut found: Vec<AbilitySpec> = Vec::new();
    if message.sender != Sender::Server || message.bit_len < MIN_LIST_BITS {
        return found;
    }
    let end = message.bit_len.min(message.data.len() * 8);
    for position in from_bit..end.saturating_sub(47) {
        let bits = window(&message.data, position);
        if (bits >> 32) & 0xff != SPEC_MARK {
            continue;
        }
        let handle = bits as u32;
        let mut reader = BitReader::at(&message.data, position + 40);
        let Some(default_object) = packed(&mut reader) else {
            continue;
        };
        if handle == 0 || reader.bit_position() > end || !is_ability(default_object) {
            continue;
        }
        let spec = AbilitySpec {
            handle,
            default_object,
        };
        if !found.contains(&spec) {
            found.push(spec);
        }
    }
    found
}

fn write_packed(writer: &mut BitWriter, mut value: u32) {
    loop {
        let group = (value & 0x7f) << 1;
        value >>= 7;
        writer.write_bits(u64::from(group | u32::from(value != 0)), 8);
        if value == 0 {
            return;
        }
    }
}

/// A server message that names abilities and lists them for a character:
/// for each, the ids of its package and default object, the package's path
/// and the ability's handle. For tests and sample data.
pub fn synth_ability_list(abilities: &[(u32, u32, &str, u32)]) -> (Vec<u8>, usize) {
    let mut writer = BitWriter::new();
    writer.write_bit(false);
    writer.write_i32(abilities.len() as i32);
    for &(package, default_object, path, _) in abilities {
        let class = path.rsplit('/').next().unwrap_or(path);
        write_packed(&mut writer, default_object);
        writer.write_bits(1, 8);
        write_packed(&mut writer, package);
        writer.write_bits(1, 8);
        write_packed(&mut writer, 0);
        writer.write_fstring(path);
        writer.write_fstring(&format!("Default__{class}_C"));
    }
    for &(_, default_object, _, handle) in abilities {
        // What surrounds an entry is not decoded; its length is not a whole
        // number of bytes.
        for _ in 0..3 {
            writer.write_bits(0x1a2_b3c4_d5e6, 61);
        }
        writer.write_u32(handle);
        writer.write_bits(SPEC_MARK, 8);
        write_packed(&mut writer, default_object);
    }
    for _ in 0..4 {
        writer.write_bits(0x155, 61);
    }
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NITSA: &str = "/Game/Blueprints/Abilities/Player/Ability_078_Nitsa";

    fn message(sender: Sender, has_exports: bool, (data, bit_len): (Vec<u8>, usize)) -> Message {
        Message {
            sender,
            channel: 17,
            reliable: true,
            control: false,
            open: false,
            close: false,
            has_exports,
            has_must_map: false,
            data,
            bit_len,
        }
    }

    fn list() -> (Vec<u8>, usize) {
        // Ids and handles as the server sent them at a login.
        synth_ability_list(&[
            (
                176_215,
                176_213,
                &format!("{NITSA}/GA_Nitsa_Melee"),
                149_748,
            ),
            (
                176_223,
                176_221,
                &format!("{NITSA}/GA_Nitsa_UltraSkill"),
                149_751,
            ),
        ])
    }

    #[test]
    fn an_export_table_names_packages_and_the_objects_in_them() {
        let table = exports(&message(Sender::Server, true, list())).expect("a table");
        let paths: Vec<(u32, &str)> = table
            .exports
            .iter()
            .map(|export| (export.id, export.path.as_str()))
            .collect();
        assert_eq!(
            paths,
            vec![
                (176_215, "/Game/Blueprints/Abilities/Player/Ability_078_Nitsa/GA_Nitsa_Melee"),
                (
                    176_213,
                    "/Game/Blueprints/Abilities/Player/Ability_078_Nitsa/GA_Nitsa_Melee.Default__GA_Nitsa_Melee_C"
                ),
                (
                    176_223,
                    "/Game/Blueprints/Abilities/Player/Ability_078_Nitsa/GA_Nitsa_UltraSkill"
                ),
                (
                    176_221,
                    "/Game/Blueprints/Abilities/Player/Ability_078_Nitsa/GA_Nitsa_UltraSkill.Default__GA_Nitsa_UltraSkill_C"
                ),
            ]
        );
        // Only the server sends one, and only in a message flagged for it.
        assert_eq!(exports(&message(Sender::Client, true, list())), None);
        assert_eq!(exports(&message(Sender::Server, false, list())), None);
    }

    #[test]
    fn only_an_abilitys_default_object_gives_its_class() {
        assert_eq!(
            ability_class(&format!(
                "{NITSA}/GA_Nitsa_UltraSkill.Default__GA_Nitsa_UltraSkill_C"
            )),
            Some("GA_Nitsa_UltraSkill")
        );
        // Named after its package was: the object's name alone.
        assert_eq!(
            ability_class("Default__GA_Zankou_UltraSkillForce_C"),
            Some("GA_Zankou_UltraSkillForce")
        );
        assert_eq!(ability_class(&format!("{NITSA}/GA_Nitsa_UltraSkill")), None);
        assert_eq!(
            ability_class(&format!(
                "{NITSA}/Buff/Buff_Nitsa_Super.Default__Buff_Nitsa_Super_C"
            )),
            None
        );
    }

    #[test]
    fn the_list_gives_each_handle_its_default_object() {
        let message = message(Sender::Server, true, list());
        let table = exports(&message).expect("a table");
        let known = |id: u32| id == 176_213 || id == 176_221;
        assert_eq!(
            ability_specs(&message, table.content_start, known),
            vec![
                AbilitySpec {
                    handle: 149_748,
                    default_object: 176_213
                },
                AbilitySpec {
                    handle: 149_751,
                    default_object: 176_221
                },
            ]
        );
        // Without a known id there is nothing to go by.
        assert!(ability_specs(&message, table.content_start, |_| false).is_empty());
    }

    #[test]
    fn a_skill_calls_number_is_the_handle_doubled_plus_one() {
        // 299,503 is the number of the call Nitsa's ultimate was started with.
        assert_eq!(handle_of(299_503), 149_751);
    }
}

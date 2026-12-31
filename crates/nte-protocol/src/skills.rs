//! Skill use: what the game client tells the server when a character starts
//! an animation or moves on to its next section.
//!
//! Every character of the team has a channel of its own. On it, the client
//! calls one of the character's parts (the one that runs its abilities) each
//! time the character starts something:
//!
//! ```text
//! u32      the ability, by the number the server gave it for the session
//!          (see [`crate::abilities`]): one ability covers several moves
//! 10 bits  the value 2
//! name     the section of the animation: `Melee1`, `Skill2`, `PowerSkill1`,
//!          `FrontEvade`, ...; or none
//! ...      about 600 more bits that are not decoded
//! ```
//!
//! Two calls have this shape. In game version 1.6.x they are numbers
//! [`START_CALL`] (the first section of an animation) and [`CONTINUE_CALL`]
//! (a later one: the next attack of a chain). A name is one bit, then either
//! a built-in name's number or a string and the name's instance number.
//!
//! Two built-in names are used. Number 0 is "none". Number 204 is `Default`
//! in Unreal Engine's list of built-in names (`NAME_Default`): the name of
//! an animation's only section when its author gave it no other. Nitsa's
//! ultimate is started that way, and for a while was not read at all.
//!
//! The section is the game's own name for the move, the same for every
//! character: it says "third basic attack", not which character's. Which
//! character a channel belongs to is not in these calls.
//!
//! The server does say it, in passing: the first time in a session it
//! mentions a character's blueprint (when the character appears) or one of
//! its animations, it sends the asset's path on that character's channel,
//! and the path holds the character's number. [`named_characters`] reads
//! those. Later in the session the server refers to the same assets by id
//! only, so a capture that starts mid-session can lack them.

use serde::Serialize;

use crate::bits::{BitReader, BitWriter};
use crate::scan::find_fstrings;
use crate::unreal::{calls, content_blocks, Message, Sender};

/// Number of the call that starts an animation, in game version 1.6.x.
pub const START_CALL: u32 = 74;
/// Number of the call that moves an animation on to another section.
pub const CONTINUE_CALL: u32 = 84;
/// A count of calls that reads numbers on the part's class correctly: the
/// real count is between 97 and 100, and every value in that range reads
/// every call seen so far the same way.
const CALL_LIMIT: u32 = 100;
/// The ten bits between the ability and the section.
const MARK: u64 = 2;
/// The shortest skill call seen is 585 bits.
const MIN_BITS: usize = 300;
const MAX_SECTION_CHARS: usize = 48;
/// The number of `Default` among the engine's built-in names.
const BUILTIN_DEFAULT: u32 = 204;
/// The section of an animation that has only one.
pub const DEFAULT_SECTION: &str = "Default";

/// One skill call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillUse {
    /// The part of the character that was called; one per character.
    pub part: u32,
    /// The call's number: [`START_CALL`] or [`CONTINUE_CALL`] in 1.6.x.
    pub call: u32,
    /// The ability the call is for, by a number that only means something
    /// within a session: [`crate::abilities::handle_of`] gives its handle.
    pub ability_id: u32,
    /// The section of the animation, when the call names one.
    pub section: Option<String>,
}

/// What kind of asset path named a character on its channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Naming {
    /// The character's blueprint, sent when the character appears.
    Blueprint,
    /// One of the character's animations, sent when it first plays.
    Animation,
}

/// The characters a server message names through asset paths, by their id
/// in the game data (`1036`). Such paths only come in messages that carry
/// an export table.
pub fn named_characters(message: &Message) -> Vec<(String, Naming)> {
    if message.sender != Sender::Server || !message.has_exports {
        return Vec::new();
    }
    find_fstrings(&message.data)
        .iter()
        .filter_map(|found| character_in(&found.text))
        .collect()
}

/// The character an asset path belongs to: `player_076_shinku` under the
/// blueprints, `036_zankou/animation` under the characters.
fn character_in(path: &str) -> Option<(String, Naming)> {
    let lower = path.to_ascii_lowercase();
    let (rest, naming) = match lower.strip_prefix("/game/blueprints/character/player/player_") {
        Some(rest) => (rest, Naming::Blueprint),
        None => {
            let rest = lower.strip_prefix("/game/characters/player/")?;
            if !rest.contains("/animation/") {
                return None;
            }
            (rest, Naming::Animation)
        }
    };
    let number = rest.get(..3)?;
    (number.bytes().all(|digit| digit.is_ascii_digit()) && rest.as_bytes().get(3) == Some(&b'_'))
        .then(|| (format!("1{number}"), naming))
}

/// The skill calls a whole message carries. Only the client sends them.
pub fn read(message: &Message) -> Vec<SkillUse> {
    if message.sender != Sender::Client || message.bit_len < MIN_BITS {
        return Vec::new();
    }
    let mut found = Vec::new();
    for block in content_blocks(message).unwrap_or_default() {
        let Some(part) = block.part else {
            continue;
        };
        if block.has_properties || block.bits < MIN_BITS {
            continue;
        }
        for call in calls(message, &block, CALL_LIMIT).unwrap_or_default() {
            if let Some((ability_id, section)) = parse(&message.data, call.start, call.bits) {
                // Without a section there is nothing but the shape of the
                // first 43 bits to go by, so the call's number has to fit.
                if section.is_none() && ![START_CALL, CONTINUE_CALL].contains(&call.index) {
                    continue;
                }
                found.push(SkillUse {
                    part,
                    call: call.index,
                    ability_id,
                    section,
                });
            }
        }
    }
    found
}

/// Read the decoded start of a skill call from the `bits` bits of `data`
/// that start at bit `start`. `None` when those bits are some other call.
fn parse(data: &[u8], start: usize, bits: usize) -> Option<(u32, Option<String>)> {
    if bits < MIN_BITS || start.checked_add(bits)? > data.len() * 8 {
        return None;
    }
    let mut reader = BitReader::at(data, start);
    let ability_id = reader.read_u32()?;
    if reader.read_bits(10)? != MARK {
        return None;
    }
    if reader.read_bit()? {
        // A built-in name, by a number in 7-bit groups.
        let mut number = 0u32;
        for group in 0..5 {
            let byte = u32::from(reader.read_u8()?);
            number |= (byte >> 1).checked_shl(7 * group)?;
            if byte & 1 == 0 {
                break;
            }
        }
        return match number {
            0 => Some((ability_id, None)),
            BUILTIN_DEFAULT => Some((ability_id, Some(DEFAULT_SECTION.to_owned()))),
            _ => None,
        };
    }
    let section = reader.read_fstring()?;
    let instance = reader.read_i32()?;
    let named = (2..=MAX_SECTION_CHARS).contains(&section.len())
        && section.starts_with(|first: char| first.is_ascii_alphabetic())
        && section
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_');
    (named && instance == 0 && reader.bit_position() <= start + bits)
        .then_some((ability_id, Some(section)))
}

/// The arguments of a skill call with the decoded parts in their places and
/// filler after them. For tests and sample data.
pub fn synth_skill_use(ability_id: u32, section: Option<&str>) -> (Vec<u8>, usize) {
    let mut writer = BitWriter::new();
    writer.write_u32(ability_id);
    writer.write_bits(MARK, 10);
    match section {
        Some(section) => {
            writer.write_bit(false);
            writer.write_fstring(section);
            writer.write_i32(0);
        }
        None => {
            writer.write_bit(true);
            writer.write_bits(0, 8);
        }
    }
    for _ in 0..9 {
        writer.write_bits(0x1f3_9c5a_0000_ff80, 61);
    }
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unreal::synth_part_call_block;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex
            .bytes()
            .filter(u8::is_ascii_hexdigit)
            .map(|digit| (digit as char).to_digit(16).unwrap() as u8)
            .collect();
        digits
            .chunks(2)
            .map(|pair| pair[0] << 4 | pair[1])
            .collect()
    }

    fn message(sender: Sender, (data, bit_len): (Vec<u8>, usize)) -> Message {
        Message {
            sender,
            channel: 8,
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

    // A whole message the client sent in a recorded fight, between two
    // attacks of Zankou's basic chain.
    const BRANCH: &str = "6405b0cc2a500b15ae2309000480000000202417e6368616030000000060fc9b1cb30118edc5f65ffe70303ef349ec1f\
        000000000000000000000000000000000000000000000000000000000000f81f49c5beff030000fe0000000000000000\
        00";

    #[test]
    fn a_recorded_call_reads_as_its_section() {
        let found = read(&message(Sender::Client, (bytes(BRANCH), 771)));
        assert_eq!(
            found,
            vec![SkillUse {
                part: 360_492,
                call: CONTINUE_CALL,
                ability_id: 299_479,
                section: Some("Branch1".to_owned()),
            }]
        );
        // The server sends no such call.
        assert!(read(&message(Sender::Server, (bytes(BRANCH), 771))).is_empty());
    }

    // The call Nitsa's ultimate was started with in a recorded boss fight.
    const NITSA_ULTIMATE: &str = "9521050002cc1410b3c60fd1f436b40af4cf76e87af093bdfb0f0000000000000000000000000000000000000000\
        00000000000000000000fccf1efe1c320000007f625709af8527e08200";

    #[test]
    fn a_call_can_name_its_section_with_a_built_in_name() {
        assert_eq!(
            parse(&bytes(NITSA_ULTIMATE), 0, 593),
            Some((336_277, Some("Default".to_owned())))
        );
        // "None" still reads as no section.
        let (data, bits) = synth_skill_use(9, None);
        assert_eq!(parse(&data, 0, bits), Some((9, None)));
    }

    #[test]
    fn asset_paths_name_the_character_of_a_channel() {
        // Paths as the server sent them, in both spellings it uses.
        for (path, expected) in [
            (
                "/Game/Blueprints/Character/Player/player_076_shinku",
                Some(("1076", Naming::Blueprint)),
            ),
            (
                "/Game/Blueprints/Character/Player/Player_075_Oneiroi",
                Some(("1075", Naming::Blueprint)),
            ),
            (
                "/Game/Characters/Player/036_zankou/animation/Skill/Zankou_Melee_003",
                Some(("1036", Naming::Animation)),
            ),
            // A buff one character puts on another says nothing about whose
            // channel it is on.
            (
                "/Game/Blueprints/Abilities/Player/Ability_075_Oneiroi/Upgrade/Buff_Oneiroi075_Level2_Def",
                None,
            ),
            ("/Game/Characters/Player/036_zankou/mesh/Body", None),
            ("/Game/Blueprints/Character/Monster/mon_23/buff_mon_023_LockHP", None),
        ] {
            let found = character_in(path);
            assert_eq!(
                found.as_ref().map(|(id, naming)| (id.as_str(), *naming)),
                expected,
                "{path}"
            );
        }

        let mut writer = BitWriter::new();
        writer.write_bits(0x2b, 7);
        writer.write_fstring("/Game/Blueprints/Character/Player/player_090_elyms");
        writer.write_bits(0, 40);
        let bit_len = writer.bit_len();
        let mut exported = message(Sender::Server, (writer.into_bytes(), bit_len));
        assert!(named_characters(&exported).is_empty());
        exported.has_exports = true;
        assert_eq!(
            named_characters(&exported),
            vec![("1090".to_owned(), Naming::Blueprint)]
        );
        exported.sender = Sender::Client;
        assert!(named_characters(&exported).is_empty());
    }

    #[test]
    fn synthetic_calls_read_back() {
        let (arguments, bits) = synth_skill_use(77, Some("PowerSkill1"));
        let block = synth_part_call_block(360_432, 100, &[(START_CALL, &arguments, bits)]);
        assert_eq!(
            read(&message(Sender::Client, block)),
            vec![SkillUse {
                part: 360_432,
                call: START_CALL,
                ability_id: 77,
                section: Some("PowerSkill1".to_owned()),
            }]
        );
    }

    #[test]
    fn a_call_without_a_section_counts_only_under_a_known_number() {
        let (arguments, bits) = synth_skill_use(9, None);
        let known = synth_part_call_block(5, 100, &[(START_CALL, &arguments, bits)]);
        assert_eq!(
            read(&message(Sender::Client, known)),
            vec![SkillUse {
                part: 5,
                call: START_CALL,
                ability_id: 9,
                section: None,
            }]
        );
        let other = synth_part_call_block(5, 100, &[(81, &arguments, bits)]);
        assert!(read(&message(Sender::Client, other)).is_empty());
    }

    #[test]
    fn other_calls_on_the_part_are_not_skills() {
        // The mark is missing.
        let mut writer = BitWriter::new();
        writer.write_u32(77);
        writer.write_bits(3, 10);
        writer.write_bit(false);
        writer.write_fstring("Melee1");
        writer.write_i32(0);
        for _ in 0..9 {
            writer.write_bits(0, 61);
        }
        let bits = writer.bit_len();
        let block = synth_part_call_block(5, 100, &[(START_CALL, &writer.into_bytes(), bits)]);
        assert!(read(&message(Sender::Client, block)).is_empty());

        // A name that is not a section: an asset path.
        let (arguments, bits) = synth_skill_use(77, Some("/Game/Buff"));
        let block = synth_part_call_block(5, 100, &[(START_CALL, &arguments, bits)]);
        assert!(read(&message(Sender::Client, block)).is_empty());
    }
}

//! Monsters: what the traffic says about which monster a unit is.
//!
//! A hit names its target by a unit ([`crate::hits::Unit`]), not by what
//! the target is. For a monster the unit is the id of the *spawner* that
//! made it, in the unit's four `u32`, and three numbers that tell that
//! spawner's monsters apart. A monster never gets a channel of its own in
//! the captures read so far, so no message names its blueprint next to
//! its unit. Two calls on the game channel come close, and both are read
//! here. Which monster a spawner makes is then a question for the game
//! data, not for the traffic.
//!
//! Both are found by their shape among the calls of the channel's actor,
//! at whatever call number: numbers move with game updates. In game
//! version 1.6.x they are #118 and #120 (stage entry) and #224 (summon).
//!
//! # Stage entry
//!
//! When an instance starts a stage, the server tells the client which
//! spawner runs it and which row of the game data the stage is:
//!
//! ```text
//! 1 bit    1
//! 4 × u32  the spawner's id: the four numbers of every monster of the stage
//! 2 bits   1, 0
//! string   the stage: EquipmentCloneMonster_001, Abyss_16_12_0
//! u32      0 or 2; meaning unknown
//! 1 or 2 bits, 0
//! ```
//!
//! Recorded on 27 December 2026, four times: `EquipmentCloneMonster_001`
//! and `_002` (rows of `DT_CloneMonsterConfig`, on entering two
//! equipment instances, which name one and the same spawner) with the
//! trailing number 0 and two bits, as call #120; `Abyss_16_12_0` and, about 90 seconds later, `Abyss_16_12_1`
//! (the two halves of a "Beyond the Rails" stage) with 2 and one bit, as
//! call #118. Both halves name the same spawner, so the second entry is
//! what says the monsters are now the second half's. Open-world fights
//! sent none.
//!
//! In the "Sculpture Gallery" run the monsters' `group` was 0, 1 and 2 and
//! their `member` counted from 0 within a group, which fits `group` being
//! the index of an entry of the stage's spawn list and `member` the copy
//! of that entry. One run was seen; that reading is inferred.
//!
//! # Summon
//!
//! When something brings another actor into the fight, the client tells
//! the server which class it is:
//!
//! ```text
//! 1 bit    1
//! unit     the owner
//! 1 bit    1
//! object   the class's default object, written as in an export table
//!          (see [`crate::abilities`]): its id and flags, the package the
//!          same way, the package's path, a checksum, the object's name
//!          `Default__<class>_C`, a checksum
//! 1 bit    whether a number follows
//! i32      with that bit: which of the owner's summons this is; else 0
//! 1 bit    0
//! ```
//!
//! A summon of a monster is the unit of kind 2 with the owner's numbers
//! and that last number as its `part`. Recorded with the Nestbound Bird:
//! `Boss_33_Summon` (the cage of red threads) as parts 0 and 1 in two
//! fights, then `mon_41_Summon01_BP` as parts 2 and 3, both in one
//! message; each part first appeared in the traffic 0.08 to 0.13 s after
//! its call. The owner can be one of
//! the player's characters (Zankou's `SummonedZankou`) or an NPC, whose
//! summons are not hit targets. An NPC's two summons in one session both
//! had no number, so the number is not a count kept for the whole
//! session; what resets it is not known.
//!
//! The call is the client's, so a capture has it only for summons made
//! while it ran.

use crate::bits::{BitReader, BitWriter};
use crate::hits::Unit;
use crate::unreal::{calls, content_blocks, Message, Sender};

/// Counts of calls tried for the class that carries both calls, largest
/// first. The real count is not sent. In game version 1.6.x the stage
/// entries only split with a count of at most 246 and the summons only
/// with one of at least 225.
const MAX_CALL_LIMIT: u32 = 256;
const MIN_CALL_LIMIT: u32 = 200;
/// The shortest stage entry: a three-letter stage and the shorter ending.
const STAGE_MIN_BITS: usize = 131 + 32 + 8 * 4 + 33;
const STAGE_MIN_CHARS: usize = 3;
const STAGE_MAX_CHARS: usize = 64;
/// The largest number a stage entry is accepted with after its stage; 0
/// and 2 were seen.
const STAGE_MAX_NUMBER: u32 = 255;
/// No summon is shorter than this many bits.
const SUMMON_MIN_BITS: usize = 300;
/// Flags of an object that is written with its path.
const OBJECT_HAS_PATH: u8 = 1;
const OBJECT_HAS_CHECKSUM: u8 = 4;
const OBJECT_MAX_FLAGS: u8 = 7;
/// Where every asset path of the game starts.
const ASSET_ROOT: &str = "/Game/";
const MAX_PATH_CHARS: usize = 200;
/// The largest number a summon is accepted with; 3 is the largest seen.
const MAX_PART: i32 = 4096;
/// A character's id is a short string of digits.
const MAX_CHARACTER_DIGITS: usize = 10;

/// A stage of an instance starting: which spawner runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageEntry {
    /// The four numbers every monster of the stage has as its unit's `id`.
    pub spawner: [u32; 4],
    /// The stage's row in the game data, such as
    /// `EquipmentCloneMonster_001` or `Abyss_16_12_0`.
    pub stage: String,
}

/// Something brought into the fight by a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summon {
    /// Who summoned: a monster, an NPC or one of the player's characters.
    pub owner: Unit,
    /// The summon's class, as its package's path:
    /// `/Game/Blueprints/Character/Monster/boss_33/Boss_33_Summon`.
    pub class: String,
    /// Which of the owner's summons this is, from 0.
    pub part: i32,
}

impl Summon {
    /// The unit hits name the summon by, when a monster or an NPC is the
    /// owner: the owner's numbers and the summon's.
    pub fn unit(&self) -> Option<Unit> {
        match &self.owner {
            Unit::Entity {
                id,
                group,
                member,
                extra,
            } => Some(Unit::Part {
                id: *id,
                group: *group,
                member: *member,
                extra: *extra,
                part: self.part,
            }),
            Unit::Character { .. } | Unit::Part { .. } => None,
        }
    }

    /// The class's own name, without its folders: `Boss_33_Summon`.
    pub fn class_name(&self) -> &str {
        class_name(&self.class)
    }
}

fn class_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Reads fields from a bounded run of bits.
struct Reader<'a> {
    bits: BitReader<'a>,
    end: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8], start: usize, bits: usize) -> Option<Self> {
        let end = start.checked_add(bits)?;
        (end <= data.len() * 8).then(|| Self {
            bits: BitReader::at(data, start),
            end,
        })
    }

    fn left(&self) -> usize {
        self.end.saturating_sub(self.bits.bit_position())
    }

    fn take(&mut self, count: u8) -> Option<u64> {
        if usize::from(count) > self.left() {
            return None;
        }
        self.bits.read_bits(count)
    }

    fn bit(&mut self) -> Option<bool> {
        self.take(1).map(|bit| bit == 1)
    }

    /// One bit that must have this value.
    fn expect(&mut self, value: bool) -> Option<()> {
        (self.bit()? == value).then_some(())
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(8).map(|value| value as u8)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(32).map(|value| value as u32)
    }

    fn i32(&mut self) -> Option<i32> {
        self.u32().map(|value| value as i32)
    }

    /// A length-prefixed string that must end inside the bounds.
    fn fstring(&mut self) -> Option<String> {
        let text = self.bits.read_fstring()?;
        (self.bits.bit_position() <= self.end).then_some(text)
    }

    /// A number in 7-bit groups, each preceded by a bit that says whether
    /// another group follows.
    fn packed(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for group in 0..5 {
            let byte = u32::from(self.u8()?);
            value |= (byte >> 1).checked_shl(7 * group)?;
            if byte & 1 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn words(&mut self) -> Option<[u32; 4]> {
        Some([self.u32()?, self.u32()?, self.u32()?, self.u32()?])
    }

    /// A unit, as hit answers write one.
    fn unit(&mut self) -> Option<Unit> {
        match self.take(3)? {
            0 => Some(Unit::Entity {
                id: self.words()?,
                group: self.i32()?,
                member: self.i32()?,
                extra: self.i32()?,
            }),
            1 => {
                // A name written as a string, with the number 0.
                self.expect(false)?;
                let id = self.fstring()?;
                let digits = (1..=MAX_CHARACTER_DIGITS).contains(&id.len())
                    && id.bytes().all(|byte| byte.is_ascii_digit());
                (digits && self.i32()? == 0).then_some(Unit::Character { id })
            }
            2 => Some(Unit::Part {
                id: self.words()?,
                group: self.i32()?,
                member: self.i32()?,
                extra: self.i32()?,
                part: self.i32()?,
            }),
            _ => None,
        }
    }
}

/// The calls of the channel's actor in a message, each once, for every
/// count of calls its class may have.
fn actor_calls(message: &Message, min_bits: usize) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = Vec::new();
    if message.bit_len < min_bits {
        return found;
    }
    for block in content_blocks(message).unwrap_or_default() {
        if block.part.is_some() || block.has_properties || block.bits < min_bits {
            continue;
        }
        for limit in (MIN_CALL_LIMIT..=MAX_CALL_LIMIT).rev() {
            for call in calls(message, &block, limit).unwrap_or_default() {
                let span = (call.start, call.bits);
                if call.bits >= min_bits && !found.contains(&span) {
                    found.push(span);
                }
            }
        }
    }
    found
}

fn stage_name(text: &str) -> bool {
    (STAGE_MIN_CHARS..=STAGE_MAX_CHARS).contains(&text.len())
        && text.as_bytes()[0].is_ascii_alphabetic()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Read a stage entry from the `bits` bits of `data` that start at bit
/// `start`. `None` unless the layout fits those bits exactly.
pub fn parse_stage_entry(data: &[u8], start: usize, bits: usize) -> Option<StageEntry> {
    let mut reader = Reader::new(data, start, bits)?;
    reader.expect(true)?;
    let spawner = reader.words()?;
    reader.expect(true)?;
    reader.expect(false)?;
    let stage = reader.fstring()?;
    let number = reader.u32()?;
    // One call ends with one more bit, the other with two.
    let rest = reader.left();
    if !(1..=2).contains(&rest) || reader.take(rest as u8)? != 0 {
        return None;
    }
    (spawner != [0; 4] && stage_name(&stage) && number <= STAGE_MAX_NUMBER)
        .then_some(StageEntry { spawner, stage })
}

/// The stage entry a whole message from the server carries, if any.
pub fn stage_entry(message: &Message) -> Option<StageEntry> {
    if message.sender != Sender::Server {
        return None;
    }
    actor_calls(message, STAGE_MIN_BITS)
        .into_iter()
        .find_map(|(start, bits)| parse_stage_entry(&message.data, start, bits))
}

fn asset_path(text: &str) -> bool {
    text.len() <= MAX_PATH_CHARS
        && text.starts_with(ASSET_ROOT)
        && !text.ends_with('/')
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'/' | b'-'))
}

/// A class's default object written with its package: the package's path.
fn default_object(reader: &mut Reader) -> Option<String> {
    let flags = |reader: &mut Reader| -> Option<u8> {
        // An id of 0 is "no object".
        if reader.packed()? == 0 {
            return None;
        }
        let flags = reader.u8()?;
        (flags <= OBJECT_MAX_FLAGS && flags & OBJECT_HAS_PATH != 0).then_some(flags)
    };
    let object = flags(reader)?;
    let package = flags(reader)?;
    // A package is in nothing.
    if reader.packed()? != 0 {
        return None;
    }
    let path = reader.fstring()?;
    if package & OBJECT_HAS_CHECKSUM != 0 {
        reader.u32()?;
    }
    let name = reader.fstring()?;
    if object & OBJECT_HAS_CHECKSUM != 0 {
        reader.u32()?;
    }
    (asset_path(&path) && name == format!("Default__{}_C", class_name(&path))).then_some(path)
}

/// Read a summon from the `bits` bits of `data` that start at bit `start`.
/// `None` unless the layout fits those bits exactly.
pub fn parse_summon(data: &[u8], start: usize, bits: usize) -> Option<Summon> {
    if bits < SUMMON_MIN_BITS {
        return None;
    }
    let mut reader = Reader::new(data, start, bits)?;
    reader.expect(true)?;
    let owner = reader.unit()?;
    reader.expect(true)?;
    let class = default_object(&mut reader)?;
    let part = if reader.bit()? {
        let part = reader.i32()?;
        // 0 is written as "no number".
        if !(1..=MAX_PART).contains(&part) {
            return None;
        }
        part
    } else {
        0
    };
    reader.expect(false)?;
    (reader.left() == 0).then_some(Summon { owner, class, part })
}

/// The summons a whole message from the client carries.
pub fn summons(message: &Message) -> Vec<Summon> {
    if message.sender != Sender::Client {
        return Vec::new();
    }
    actor_calls(message, SUMMON_MIN_BITS)
        .into_iter()
        .filter_map(|(start, bits)| parse_summon(&message.data, start, bits))
        .collect()
}

/// The first summon a whole message from the client carries, if any.
pub fn summon(message: &Message) -> Option<Summon> {
    summons(message).into_iter().next()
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

fn write_unit(writer: &mut BitWriter, unit: &Unit) {
    let numbers = |writer: &mut BitWriter, id: &[u32; 4], rest: &[i32]| {
        for word in id {
            writer.write_u32(*word);
        }
        for number in rest {
            writer.write_i32(*number);
        }
    };
    match unit {
        Unit::Entity {
            id,
            group,
            member,
            extra,
        } => {
            writer.write_bits(0, 3);
            numbers(writer, id, &[*group, *member, *extra]);
        }
        Unit::Character { id } => {
            writer.write_bits(1, 3);
            writer.write_bit(false);
            writer.write_fstring(id);
            writer.write_i32(0);
        }
        Unit::Part {
            id,
            group,
            member,
            extra,
            part,
        } => {
            writer.write_bits(2, 3);
            numbers(writer, id, &[*group, *member, *extra, *part]);
        }
    }
}

/// The arguments of a stage entry, as the game writes them: with the
/// number 0 and two more bits, or with 2 and one more bit (`halves`, the
/// form "Beyond the Rails" uses). For tests and sample data.
pub fn synth_stage_entry(entry: &StageEntry, halves: bool) -> (Vec<u8>, usize) {
    let mut writer = BitWriter::new();
    writer.write_bit(true);
    for word in entry.spawner {
        writer.write_u32(word);
    }
    writer.write_bit(true);
    writer.write_bit(false);
    writer.write_fstring(&entry.stage);
    writer.write_u32(if halves { 2 } else { 0 });
    writer.write_bits(0, if halves { 1 } else { 2 });
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

/// The arguments of a summon, as the game writes them. For tests and
/// sample data.
pub fn synth_summon(summon: &Summon) -> (Vec<u8>, usize) {
    let mut writer = BitWriter::new();
    writer.write_bit(true);
    write_unit(&mut writer, &summon.owner);
    writer.write_bit(true);
    // The object and its package, each with a path and a checksum; the
    // client gives both the id 1.
    for _ in 0..2 {
        write_packed(&mut writer, 1);
        writer.write_bits(u64::from(OBJECT_HAS_PATH | OBJECT_HAS_CHECKSUM), 8);
    }
    write_packed(&mut writer, 0);
    writer.write_fstring(&summon.class);
    writer.write_u32(0);
    writer.write_fstring(&format!("Default__{}_C", summon.class_name()));
    writer.write_u32(0x83bd_7ec1);
    if summon.part != 0 {
        writer.write_bit(true);
        writer.write_i32(summon.part);
    } else {
        writer.write_bit(false);
    }
    writer.write_bit(false);
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unreal::synth_call_block;

    const GALLERY: [u32; 4] = [0x9e42_3cd7, 0x4821_9fdf, 0x1e25_398f, 0xea31_d0da];
    const BIRD: [u32; 4] = [0x34dc_6656, 0x404d_d7fb, 0xa967_8fac, 0x3818_cfcc];
    const CAGE: &str = "/Game/Blueprints/Character/Monster/boss_33/Boss_33_Summon";

    /// The server's message as recorded on entering "Sculpture Gallery":
    /// 446 bits, one block for the channel's actor with call #120.
    const GALLERY_ENTRY: &str = "6619e0570c5ef308797e7f86203de694786843c7a8a70100005014579706d756e64637c4f6e656d6f4e636475726f7050313030000000000";
    /// The arguments of the client's call as recorded when the Nestbound
    /// Bird wrapped itself in its cage for the first time: 1,071 bits.
    const CAGE_SUMMON: &str = "6165c64db37fdd04c4fa7896cafc8c8103000000000000000000000050a040a00040070000e0e528acadec4588adae0c4e2ecd8d6eee65082d4c2e6c8cae4ceea5e9cd6d8eae4cee45ec6d6eee6b66e645e86d6eee6b66e66baaaeadedcd0d000000004003000080a8cc2cac8e8deeeb4be86d6eee6b66e66baaaeadedcded6b0820d8af7710";
    /// The same call for the second of the two it summoned at once in the
    /// second fight, `mon_41_Summon01_BP` with the number 3: 1,159 bits.
    const SECOND_SUMMON: &str = "6165c64db37fdd04c4fa7896cafc8c8103000000000000000000000050a040a000a0070000e0e528acadec4588adae0c4e2ecd8d6eee65082d4c2e6c8cae4ceea5e9cd6d8eae4ceea5edcded8b26e6a5edcded8b26e66baaaeadedcd0d26e64b080a00000000c003000080a8cc2cac8e8deeebabedcded8b26e66baaaeadedcd0d26e64b08ea6b0820d8af77f000000000";
    /// Zankou's own summon, with a character as the owner: 1,080 bits.
    const ZANKOU_SUMMON: &str = "a3000000200666c60600000000a04081400180120000c0cb51585bd98b105b5d199c5c9a1bdddc4b90581a5b1a5d5ad9dc0b145b585e99dc4b90581a5b1a5dde17cc8ccd975698dbda5bdd4bd018dd9bdccb545d5bdb9b5b19995698dbda5b1d000000008006000000519959581d1bddd7d7545d5bdb9b5b19995698dbda5bddd7100017a50b2a";

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len() / 2)
            .map(|index| u8::from_str_radix(&hex[2 * index..2 * index + 2], 16).unwrap())
            .collect()
    }

    fn message(sender: Sender, (data, bit_len): (Vec<u8>, usize)) -> Message {
        Message {
            sender,
            channel: 3,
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

    fn bird() -> Unit {
        Unit::Entity {
            id: BIRD,
            group: 0,
            member: 0,
            extra: 0,
        }
    }

    #[test]
    fn a_recorded_stage_entry_names_its_spawner_and_stage() {
        let recorded = message(Sender::Server, (bytes(GALLERY_ENTRY), 446));
        assert_eq!(
            stage_entry(&recorded),
            Some(StageEntry {
                spawner: GALLERY,
                stage: "EquipmentCloneMonster_001".to_owned(),
            })
        );
        // The client says no such thing, and a message cut short is none.
        assert_eq!(
            stage_entry(&message(Sender::Client, (bytes(GALLERY_ENTRY), 446))),
            None
        );
        assert_eq!(
            stage_entry(&message(Sender::Server, (bytes(GALLERY_ENTRY), 445))),
            None
        );
    }

    #[test]
    fn both_forms_of_a_stage_entry_are_read_at_their_call_numbers() {
        // "Beyond the Rails" sends its halves as call #118, with the
        // number 2 and one bit; the class had at most 246 calls then.
        for (index, halves, stage) in [
            (118, true, "Abyss_16_12_0"),
            (118, true, "Abyss_16_12_1"),
            (120, false, "EquipmentCloneMonster_002"),
        ] {
            let entry = StageEntry {
                spawner: [0x924e_f021, 0x4f33_9589, 0xaabc_0b8c, 0xe76f_e10e],
                stage: stage.to_owned(),
            };
            let (arguments, bits) = synth_stage_entry(&entry, halves);
            assert_eq!(
                bits,
                131 + 32 + 8 * (stage.len() + 1) + if halves { 33 } else { 34 }
            );
            assert_eq!(parse_stage_entry(&arguments, 0, bits), Some(entry.clone()));
            for limit in [225, 240, 246] {
                let block = synth_call_block(limit, &[(index, &arguments, bits)]);
                assert_eq!(
                    stage_entry(&message(Sender::Server, block)),
                    Some(entry.clone()),
                    "{stage} with {limit} calls"
                );
            }
        }
    }

    #[test]
    fn what_is_not_a_stage_entry_is_refused() {
        let entry = StageEntry {
            spawner: GALLERY,
            stage: "EquipmentCloneMonster_001".to_owned(),
        };
        let (arguments, bits) = synth_stage_entry(&entry, false);
        assert!(parse_stage_entry(&arguments, 0, bits).is_some());
        // One bit more or less, a first bit of 0, a spawner of zeros, a
        // stage that is not a row's name, a number that is not small.
        let mut longer = arguments.clone();
        longer.push(0);
        assert_eq!(parse_stage_entry(&longer, 0, bits + 1), None);
        assert_eq!(parse_stage_entry(&arguments, 0, bits - 2), None);
        let mut unset = arguments.clone();
        unset[0] &= !1;
        assert_eq!(parse_stage_entry(&unset, 0, bits), None);
        for (spawner, stage) in [
            ([0; 4], "EquipmentCloneMonster_001"),
            (GALLERY, "Equipment Clone"),
            (GALLERY, "9lives"),
            (GALLERY, "ab"),
        ] {
            let other = StageEntry {
                spawner,
                stage: stage.to_owned(),
            };
            let (arguments, bits) = synth_stage_entry(&other, false);
            assert_eq!(parse_stage_entry(&arguments, 0, bits), None, "{stage}");
        }
        let mut numbered = arguments;
        // The number's second byte.
        let at = (131 + 32 + 8 * 26 + 8) / 8;
        numbered[at] |= 0x80;
        assert_eq!(parse_stage_entry(&numbered, 0, bits), None);
    }

    #[test]
    fn a_recorded_summon_names_its_owner_class_and_part() {
        let cage = parse_summon(&bytes(CAGE_SUMMON), 0, 1071).expect("the call is a summon");
        assert_eq!(
            cage,
            Summon {
                owner: bird(),
                class: CAGE.to_owned(),
                part: 0,
            }
        );
        assert_eq!(cage.class_name(), "Boss_33_Summon");
        // Hits name the cage by the bird's numbers and the part.
        assert_eq!(
            cage.unit(),
            Some(Unit::Part {
                id: BIRD,
                group: 0,
                member: 0,
                extra: 0,
                part: 0,
            })
        );

        let second = parse_summon(&bytes(SECOND_SUMMON), 0, 1159).expect("the call is a summon");
        assert_eq!(second.owner, bird());
        assert_eq!(
            second.class,
            "/Game/Blueprints/Character/Monster/mon_41/mon_41_Summon01_BP"
        );
        assert_eq!(second.part, 3);

        // A character's summon is no hit target.
        let own = parse_summon(&bytes(ZANKOU_SUMMON), 0, 1080).expect("the call is a summon");
        assert_eq!(
            own.owner,
            Unit::Character {
                id: "1036".to_owned()
            }
        );
        assert_eq!(own.class_name(), "SummonedZankou");
        assert_eq!((own.part, own.unit()), (0, None));

        // Not one bit more or less.
        assert_eq!(parse_summon(&bytes(CAGE_SUMMON), 0, 1070), None);
        let mut longer = bytes(CAGE_SUMMON);
        longer.push(0);
        assert_eq!(parse_summon(&longer, 0, 1072), None);
    }

    #[test]
    fn every_summon_of_a_client_message_is_read() {
        let first = Summon {
            owner: bird(),
            class: "/Game/Blueprints/Character/Monster/mon_41/mon_41_Summon01_BP".to_owned(),
            part: 2,
        };
        let second = Summon {
            part: 3,
            ..first.clone()
        };
        let (one, one_bits) = synth_summon(&first);
        let (two, two_bits) = synth_summon(&second);
        assert_eq!(parse_summon(&one, 0, one_bits), Some(first.clone()));
        // The call is #224; the class had at least 225 calls.
        for limit in [225, 240, 256] {
            let block = synth_call_block(limit, &[(224, &one, one_bits), (224, &two, two_bits)]);
            let sent = message(Sender::Client, block.clone());
            assert_eq!(summons(&sent), [first.clone(), second.clone()]);
            assert_eq!(summon(&sent), Some(first.clone()));
            // The server sends no summons.
            assert!(summons(&message(Sender::Server, block)).is_empty());
        }
        // The recorded arguments read the same inside a message.
        let recorded = bytes(CAGE_SUMMON);
        let block = synth_call_block(240, &[(224, &recorded, 1071)]);
        assert_eq!(
            summon(&message(Sender::Client, block)).map(|summon| summon.part),
            Some(0)
        );
    }

    #[test]
    fn what_is_not_a_summon_is_refused() {
        let cage = Summon {
            owner: bird(),
            class: CAGE.to_owned(),
            part: 1,
        };
        let (arguments, bits) = synth_summon(&cage);
        assert_eq!(parse_summon(&arguments, 0, bits), Some(cage.clone()));
        // A class outside the game's assets, or a path that ends in a
        // folder, is something else.
        for class in ["/Script/Engine/Actor", "/Game/Blueprints/Character/"] {
            let other = Summon {
                class: class.to_owned(),
                ..cage.clone()
            };
            let (arguments, bits) = synth_summon(&other);
            assert_eq!(parse_summon(&arguments, 0, bits), None, "{class}");
        }
        // The object's name must be the class's default object: one
        // letter of it changed.
        let mut renamed = arguments.clone();
        // The call ends with a checksum, the number and two bits; the
        // name's last letters come before those and its terminator.
        let at = (bits - 2 - 32 - 32 - 8 * 3) / 8;
        renamed[at] ^= 0x04;
        assert_eq!(parse_summon(&renamed, 0, bits), None);
        // A first bit of 0.
        let mut unset = arguments;
        unset[0] &= !1;
        assert_eq!(parse_summon(&unset, 0, bits), None);
    }
}

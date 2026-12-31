//! Which instance the player is in.
//!
//! The game calls its instanced challenges ("Anomalous Realm" on screen)
//! *clones*. The server keeps the player's save data as named entries and
//! sends an entry whenever it changes, and all of them at login. Each entry
//! is written the same way:
//!
//! ```text
//! name    the entry's name, as a name: a 0 bit, a string, a 32-bit number (0)
//! size    32 bits: bytes of the value that follows
//! value
//! ```
//!
//! The entry named `CurCloneSaveData` holds the instance the player is in:
//!
//! ```text
//! id      a name: either a 0 bit, a string and a 32-bit number,
//!         or a 1 bit and a byte of 0, which is the name "None"
//! level   32 bits, signed: -1 with "None"
//! 2 more bytes, not understood
//! ```
//!
//! The engine stores a name that ends in `_` and a number without leading
//! zeros as the text before it and that number plus one. So `Abyss_16` is
//! sent as the string `Abyss` with the number 17, and `DLC_equipment_001`
//! whole, with the number 0.
//!
//! It was seen with an id when the player entered an instance, and with
//! "None" when they left and in the login data. Recorded on 27 December
//! 2026: `DLC_equipment_001` (twice) and `DLC_equipment_002` with level 6,
//! and `Abyss_16`, a "Beyond the Rails" stage, with level 12.
//!
//! The entry is found by its name, at any bit position of a server message,
//! so it does not depend on call numbers, which move with game updates.
//!
//! # Marked parts of the open world
//!
//! Not every place with its own fight is a clone. A world boss's arena is
//! part of the open world's map, and entering it leaves `CurCloneSaveData`
//! at "None". The server marks it with another entry, `CurrentGameplayID`,
//! whose value is one name: a row of the game's `DT_GameplayEntrance`
//! table (`WorldBoss_Boss33`) on entering, "None" on leaving.
//!
//! ```text
//! id      a name, as above; then zero bits up to a whole byte
//! ```
//!
//! Recorded on 27 December 2026 for the Nestbound Bird, eight times in and
//! seven out. It was set about 3 s before the fight's first hit and cleared
//! about 5 s after the player took the exit; it is not in the login data,
//! and the clones seen did not set it.
//!
//! `level` is believed to be the difficulty chosen: the `DLC_equipment`
//! runs had enemies of level 60, and the game's text names those instances'
//! rewards "(Difficulty 1)" to "(Difficulty 6)". What 12 means for a
//! "Beyond the Rails" stage is not known. Not confirmed.

use crate::bits::BitReader;
use crate::scan::find_fstring;
use crate::unreal::{Message, Sender};

/// Name of the save data entry that holds the current instance.
pub const INSTANCE_ENTRY: &str = "CurCloneSaveData";
/// The shortest message seen with the entry has 471 bits; smaller ones are
/// not searched.
const MIN_BITS: usize = 256;
/// Bytes of the value besides the id: the level and two more.
const VALUE_REST_BYTES: i32 = 6;
/// The largest number a name is accepted with. Ids seen end in numbers
/// below 100.
const MAX_NAME_NUMBER: i32 = 100_000;
/// Bytes of the id when it is "None": a flag bit and a zero byte round down
/// to one byte.
const NONE_ID_BYTES: i32 = 1;

/// Name of the save data entry that holds the marked part of the open world
/// the player is in.
pub const GAMEPLAY_ENTRY: &str = "CurrentGameplayID";
/// Bytes of that entry's value when it is "None": a flag bit and a zero byte.
const NONE_GAMEPLAY_BYTES: i32 = 2;

/// What the server said about the marked part of the open world the player
/// is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameplayUpdate {
    /// The player is in this one, by its row in `DT_GameplayEntrance`.
    In { id: String },
    /// The player is in none.
    Out,
}

/// A name written as a string and a number: `Abyss` with 17 is `Abyss_16`.
fn written_name(text: String, number: i32) -> Option<String> {
    let plausible = !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && (0..=MAX_NAME_NUMBER).contains(&number);
    plausible.then(|| {
        if number > 0 {
            format!("{text}_{}", number - 1)
        } else {
            text
        }
    })
}

/// The update to the marked part of the open world a whole message from
/// the server carries, if any.
pub fn gameplay_update(message: &Message) -> Option<GameplayUpdate> {
    if message.sender != Sender::Server || message.control || message.bit_len < MIN_BITS {
        return None;
    }
    let at = find_fstring(&message.data, GAMEPLAY_ENTRY)?;
    if at == 0 || message.bit(at - 1) != Some(false) {
        return None;
    }
    let mut reader = BitReader::at(&message.data, at);
    if reader.read_fstring()? != GAMEPLAY_ENTRY || reader.read_i32()? != 0 {
        return None;
    }
    let size = reader.read_i32()?;
    if reader.read_bit()? {
        (reader.read_u8()? == 0 && size == NONE_GAMEPLAY_BYTES).then_some(GameplayUpdate::Out)
    } else {
        let text = reader.read_fstring()?;
        let number = reader.read_i32()?;
        // A flag bit, the string (a 32-bit length, the characters, a
        // terminator) and the number, rounded up to whole bytes.
        let bytes = i32::try_from(text.len()).ok()? + 4 + 1 + 4 + 1;
        let id = written_name(text, number)?;
        (size == bytes).then_some(GameplayUpdate::In { id })
    }
}

/// The data of a server message holding that entry, as the game writes it,
/// after `lead_bits` zero bits. For tests and sample data.
pub fn synth_gameplay_update(update: &GameplayUpdate, lead_bits: u8) -> (Vec<u8>, usize) {
    let mut writer = crate::bits::BitWriter::new();
    writer.write_bytes(&[0xa5; 18]);
    writer.write_bits(0, lead_bits);
    writer.write_bit(false);
    writer.write_fstring(GAMEPLAY_ENTRY);
    writer.write_i32(0);
    match update {
        GameplayUpdate::In { id } => {
            writer.write_i32(id.len() as i32 + 10);
            writer.write_bit(false);
            writer.write_fstring(id);
            writer.write_i32(0);
        }
        GameplayUpdate::Out => {
            writer.write_i32(NONE_GAMEPLAY_BYTES);
            writer.write_bit(true);
            writer.write_bits(0, 8);
        }
    }
    // Up to a whole byte, then the 32 zero bits that end the call.
    writer.write_bits(0, 7);
    writer.write_i32(0);
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

/// What the server said about the instance the player is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceUpdate {
    /// The player is in this instance.
    In {
        /// The game's internal id, such as `DLC_equipment_001`.
        id: String,
        /// Believed to be the difficulty chosen.
        level: i32,
    },
    /// The player is in no instance.
    Out,
}

/// The instance update a whole message from the server carries, if any.
pub fn update(message: &Message) -> Option<InstanceUpdate> {
    if message.sender != Sender::Server || message.control || message.bit_len < MIN_BITS {
        return None;
    }
    let at = find_fstring(&message.data, INSTANCE_ENTRY)?;
    // A name written as a string has a 0 bit in front of it.
    if at == 0 || message.bit(at - 1) != Some(false) {
        return None;
    }
    let mut reader = BitReader::at(&message.data, at);
    if reader.read_fstring()? != INSTANCE_ENTRY || reader.read_i32()? != 0 {
        return None;
    }
    let size = reader.read_i32()?;
    if reader.read_bit()? {
        // A name from the engine's built-in list, by index: only "None" (0)
        // is expected here.
        let none = reader.read_u8()? == 0;
        let _level = reader.read_i32()?;
        (none && size == NONE_ID_BYTES + VALUE_REST_BYTES).then_some(InstanceUpdate::Out)
    } else {
        let text = reader.read_fstring()?;
        let number = reader.read_i32()?;
        let level = reader.read_i32()?;
        // The string as written: a 32-bit length, the characters, a terminator.
        let id_bytes = i32::try_from(text.len()).ok()? + 4 + 1 + 4;
        let plausible = !text.is_empty()
            && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && (0..=MAX_NAME_NUMBER).contains(&number)
            && size == id_bytes + VALUE_REST_BYTES;
        // A number above 0 stands for a `_<number - 1>` ending.
        let id = if number > 0 {
            format!("{text}_{}", number - 1)
        } else {
            text
        };
        plausible.then_some(InstanceUpdate::In { id, level })
    }
}

/// The data of a server message holding the entry, as the game writes it.
/// `lead_bits` zero bits come first, to put the entry at any bit position.
/// For tests and sample data.
pub fn synth_update(update: &InstanceUpdate, lead_bits: u8) -> (Vec<u8>, usize) {
    let mut writer = crate::bits::BitWriter::new();
    // What comes before the entry in a real message: a block header, the
    // call's number and other arguments. Filler here.
    writer.write_bytes(&[0xa5; 18]);
    writer.write_bits(0, lead_bits);
    writer.write_bit(false);
    writer.write_fstring(INSTANCE_ENTRY);
    writer.write_i32(0);
    match update {
        InstanceUpdate::In { id, level } => {
            writer.write_i32(id.len() as i32 + 9 + VALUE_REST_BYTES);
            writer.write_bit(false);
            writer.write_fstring(id);
            writer.write_i32(0);
            writer.write_i32(*level);
        }
        InstanceUpdate::Out => {
            writer.write_i32(NONE_ID_BYTES + VALUE_REST_BYTES);
            writer.write_bit(true);
            writer.write_bits(0, 8);
            writer.write_i32(-1);
        }
    }
    // The two bytes after the level, as recorded, and the padding that
    // followed them.
    writer.write_bytes(&[0x22, 0x40, 0, 0, 0]);
    let bits = writer.bit_len();
    (writer.into_bytes(), bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits::BitWriter;

    fn message(sender: Sender, data: Vec<u8>, bit_len: usize) -> Message {
        Message {
            sender,
            channel: 4,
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

    /// The entry as two sessions recorded it, from its name on. What came
    /// before the name is left out: it may identify the account.
    fn recorded(value_size: i32, value: &[u8], lead_bits: u8) -> Message {
        let mut writer = BitWriter::new();
        writer.write_bytes(&[0x5a; 18]);
        writer.write_bits(0x2b, lead_bits);
        writer.write_bit(false);
        writer.write_fstring(INSTANCE_ENTRY);
        writer.write_i32(0);
        writer.write_i32(value_size);
        writer.write_bytes(value);
        let bits = writer.bit_len();
        message(Sender::Server, writer.into_bytes(), bits)
    }

    /// Bytes of the value on entering `DLC_equipment_001`: a 0 bit, the id
    /// as a string, its number, then `06 00 00 00 22 40 00 00 00` and 7 bits.
    fn recorded_enter() -> Vec<u8> {
        let mut writer = BitWriter::new();
        writer.write_bit(false);
        writer.write_fstring("DLC_equipment_001");
        writer.write_i32(0);
        writer.write_bytes(&[0x06, 0, 0, 0, 0x22, 0x40, 0, 0, 0]);
        writer.write_bits(0, 7);
        writer.into_bytes()
    }

    /// The `CurrentGameplayID` entry as recorded at the Nestbound Bird's
    /// arena, from the 0 bit before its name on.
    const GAMEPLAY_ENTER: (&str, usize) = (
        "2400000086eae4e4cadce88ec2dacae0d8c2f29288000000000034000000440000005cbdc9b19109bdcdcd7d09bdcdcdcdcc0000000000000000000000",
        481,
    );
    const GAMEPLAY_LEAVE: (&str, usize) = (
        "2400000086eae4e4cadce88ec2dacae0d8c2f2928800000000000400000002000000000000",
        289,
    );

    fn recorded_gameplay((hex, bits): (&str, usize), lead_bits: u8) -> Message {
        let recorded: Vec<u8> = (0..hex.len() / 2)
            .map(|at| u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap())
            .collect();
        let mut writer = BitWriter::new();
        writer.write_bytes(&[0x5a; 18]);
        writer.write_bits(0x2b, lead_bits);
        for position in 0..bits {
            writer.write_bit((recorded[position / 8] >> (position % 8)) & 1 == 1);
        }
        let bits = writer.bit_len();
        message(Sender::Server, writer.into_bytes(), bits)
    }

    #[test]
    fn the_marked_part_of_the_open_world_reads_from_recorded_bytes() {
        for lead_bits in 0..8 {
            assert_eq!(
                gameplay_update(&recorded_gameplay(GAMEPLAY_ENTER, lead_bits)),
                Some(GameplayUpdate::In {
                    id: "WorldBoss_Boss33".to_owned()
                })
            );
            assert_eq!(
                gameplay_update(&recorded_gameplay(GAMEPLAY_LEAVE, lead_bits)),
                Some(GameplayUpdate::Out)
            );
        }
        // It says nothing about clones, and a clone entry nothing about it.
        assert_eq!(update(&recorded_gameplay(GAMEPLAY_ENTER, 3)), None);
        // Only the server says where the player is.
        let mut from_client = recorded_gameplay(GAMEPLAY_ENTER, 3);
        from_client.sender = Sender::Client;
        assert_eq!(gameplay_update(&from_client), None);
    }

    #[test]
    fn synthetic_gameplay_updates_read_back() {
        for update in [
            GameplayUpdate::In {
                id: "WorldBoss_Boss08".to_owned(),
            },
            GameplayUpdate::Out,
        ] {
            let (data, bits) = synth_gameplay_update(&update, 5);
            assert_eq!(
                gameplay_update(&message(Sender::Server, data, bits)),
                Some(update)
            );
        }
    }

    /// Bytes of the value on leaving, exactly as recorded.
    const RECORDED_LEAVE: [u8; 11] = [0x01, 0xfe, 0xff, 0xff, 0xff, 0x41, 0, 0, 0, 0, 0];

    #[test]
    fn reads_the_recorded_enter_and_leave() {
        assert_eq!(
            update(&recorded(32, &recorded_enter(), 7)),
            Some(InstanceUpdate::In {
                id: "DLC_equipment_001".to_owned(),
                level: 6
            })
        );
        assert_eq!(
            update(&recorded(7, &RECORDED_LEAVE, 7)),
            Some(InstanceUpdate::Out)
        );
    }

    #[test]
    fn reads_an_id_that_ends_in_a_number() {
        // "Beyond the Rails", stage 16, as recorded: the string "Abyss", the
        // number 17, then `0c 00 00 00 28 40`.
        let mut writer = BitWriter::new();
        writer.write_bit(false);
        writer.write_fstring("Abyss");
        writer.write_i32(17);
        writer.write_bytes(&[0x0c, 0, 0, 0, 0x28, 0x40, 0, 0, 0, 0]);
        assert_eq!(
            update(&recorded(20, &writer.into_bytes(), 7)),
            Some(InstanceUpdate::In {
                id: "Abyss_16".to_owned(),
                level: 12
            })
        );
        // A number no name has.
        let mut writer = BitWriter::new();
        writer.write_bit(false);
        writer.write_fstring("Abyss");
        writer.write_i32(-3);
        writer.write_bytes(&[0x0c, 0, 0, 0, 0x28, 0x40, 0, 0, 0, 0]);
        assert_eq!(update(&recorded(20, &writer.into_bytes(), 7)), None);
    }

    #[test]
    fn finds_the_entry_at_any_bit_position() {
        let entered = InstanceUpdate::In {
            id: "Trailclone_exp".to_owned(),
            level: 3,
        };
        for lead in 0..8 {
            let (data, bits) = synth_update(&entered, lead);
            assert_eq!(
                update(&message(Sender::Server, data, bits)),
                Some(entered.clone())
            );
            let (data, bits) = synth_update(&InstanceUpdate::Out, lead);
            assert_eq!(
                update(&message(Sender::Server, data, bits)),
                Some(InstanceUpdate::Out)
            );
        }
    }

    #[test]
    fn reads_it_inside_a_long_message() {
        // The login data: many entries, this one among them.
        let mut writer = BitWriter::new();
        writer.write_bytes(&[0x33; 900]);
        writer.write_bits(1, 3);
        writer.write_bit(false);
        writer.write_fstring("LastTrackedMainQuestID");
        writer.write_i32(0);
        writer.write_i32(8);
        writer.write_bytes(&[0; 9]);
        writer.write_bit(false);
        writer.write_fstring(INSTANCE_ENTRY);
        writer.write_i32(0);
        writer.write_i32(7);
        writer.write_bytes(&RECORDED_LEAVE);
        writer.write_bytes(&[0x77; 400]);
        let bits = writer.bit_len();
        assert_eq!(
            update(&message(Sender::Server, writer.into_bytes(), bits)),
            Some(InstanceUpdate::Out)
        );
    }

    #[test]
    fn ignores_what_is_not_the_entry() {
        let entered = InstanceUpdate::In {
            id: "DLC_equipment_001".to_owned(),
            level: 6,
        };
        let (data, bits) = synth_update(&entered, 3);
        // From the client, or on the control channel.
        assert_eq!(update(&message(Sender::Client, data.clone(), bits)), None);
        let mut control = message(Sender::Server, data.clone(), bits);
        control.control = true;
        assert_eq!(update(&control), None);
        // Cut short inside the value.
        assert_eq!(
            update(&message(Sender::Server, data[..60].to_vec(), 480)),
            None
        );
        // A size that does not fit the value.
        assert_eq!(update(&recorded(31, &recorded_enter(), 2)), None);
        assert_eq!(update(&recorded(9, &RECORDED_LEAVE, 2)), None);
        // An id with characters no id has.
        let mut writer = BitWriter::new();
        writer.write_bit(false);
        writer.write_fstring("not an id!");
        writer.write_i32(0);
        writer.write_bytes(&[6, 0, 0, 0, 0x22, 0x40, 0, 0, 0]);
        assert_eq!(update(&recorded(25, &writer.into_bytes(), 0)), None);
        // The name alone, as a call's argument might hold it.
        let mut writer = BitWriter::new();
        writer.write_bytes(&[0; 40]);
        writer.write_bit(true);
        writer.write_fstring(INSTANCE_ENTRY);
        writer.write_bytes(&[0; 40]);
        let bits = writer.bit_len();
        assert_eq!(
            update(&message(Sender::Server, writer.into_bytes(), bits)),
            None
        );
        // Other traffic.
        assert_eq!(
            update(&message(Sender::Server, vec![0x42; 300], 2400)),
            None
        );
    }
}

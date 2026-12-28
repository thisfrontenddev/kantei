//! Find text inside payloads at every bit alignment.
//!
//! This is deliberately layout-agnostic: it does not need to know which message
//! a packet carries. Struct, table and asset names leak through as strings, and
//! they are the fastest way to learn what a packet is about.

use serde::Serialize;
use ts_rs::TS;

use crate::bits::shifted_into;

/// Shortest string worth reporting. Shorter matches are mostly coincidences.
const MIN_CHARS: usize = 4;
/// Longest string considered plausible inside a single packet.
const MAX_CHARS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FoundString {
    /// Absolute bit offset of the first byte of the match (the length prefix
    /// for length-prefixed strings).
    pub bit_offset: usize,
    pub text: String,
    /// `true` when the string was UTF-16 on the wire.
    pub wide: bool,
}

impl FoundString {
    pub fn byte_offset(&self) -> usize {
        self.bit_offset / 8
    }

    pub fn bit_shift(&self) -> u8 {
        (self.bit_offset % 8) as u8
    }
}

fn is_printable(byte: u8) -> bool {
    (0x20..=0x7e).contains(&byte)
}

fn decode_wide(bytes: &[u8]) -> Option<String> {
    let units = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    let text: String = char::decode_utf16(units).collect::<Result<_, _>>().ok()?;
    (!text.chars().any(char::is_control)).then_some(text)
}

/// Scan one byte-aligned view for length-prefixed strings.
fn scan_view(view: &[u8], shift: u8, out: &mut Vec<FoundString>) {
    let mut index = 0;
    while index + 4 < view.len() {
        let length = i32::from_le_bytes([
            view[index],
            view[index + 1],
            view[index + 2],
            view[index + 3],
        ]);
        let chars = length.unsigned_abs() as usize; // includes the terminator
        if !(MIN_CHARS + 1..=MAX_CHARS + 1).contains(&chars) {
            index += 1;
            continue;
        }
        let body = index + 4;
        let found = if length > 0 {
            let end = body + chars;
            (end <= view.len()
                && view[end - 1] == 0
                && view[body..end - 1].iter().copied().all(is_printable))
            .then(|| {
                let text = view[body..end - 1].iter().map(|&b| char::from(b)).collect();
                (end, text, false)
            })
        } else {
            let end = body + chars * 2;
            (end <= view.len() && view[end - 2..end] == [0, 0])
                .then(|| decode_wide(&view[body..end - 2]))
                .flatten()
                .map(|text| (end, text, true))
        };
        match found {
            Some((end, text, wide)) => {
                out.push(FoundString {
                    bit_offset: index * 8 + usize::from(shift),
                    text,
                    wide,
                });
                index = end;
            }
            None => index += 1,
        }
    }
}

/// Find Unreal `FString`s (an `i32` length, the characters, a terminator) at any
/// of the eight bit alignments. Results are ordered by position.
pub fn find_fstrings(payload: &[u8]) -> Vec<FoundString> {
    let mut found = Vec::new();
    if payload.len() < 4 + MIN_CHARS + 1 {
        return found;
    }
    let mut view = Vec::with_capacity(payload.len());
    for shift in 0..8 {
        shifted_into(payload, shift, &mut view);
        scan_view(&view, shift, &mut found);
    }
    found.sort_by_key(|f| f.bit_offset);
    found
}

/// Bit offset of an `FString` holding exactly `text` (ASCII), at whichever
/// bit alignment has one first. Cheaper than [`find_fstrings`] when the
/// string looked for is known, as with a struct name that anchors a message.
pub fn find_fstring(payload: &[u8], text: &str) -> Option<usize> {
    // The string as serialized: length including the terminator, text, NUL.
    let mut needle = Vec::with_capacity(text.len() + 5);
    needle.extend_from_slice(&(text.len() as i32 + 1).to_le_bytes());
    needle.extend_from_slice(text.as_bytes());
    needle.push(0);
    if payload.len() < needle.len() {
        return None;
    }
    let mut view = Vec::with_capacity(payload.len());
    (0u8..8).find_map(|shift| {
        shifted_into(payload, shift, &mut view);
        view.windows(needle.len())
            .position(|window| window == needle)
            .map(|byte| byte * 8 + usize::from(shift))
    })
}

/// Find runs of at least `min_chars` printable ASCII characters at any bit
/// alignment, without requiring a length prefix. Noisier than
/// [`find_fstrings`]; intended for inspecting a single packet.
pub fn find_ascii_runs(payload: &[u8], min_chars: usize) -> Vec<FoundString> {
    let min_chars = min_chars.max(MIN_CHARS);
    let mut found = Vec::new();
    let mut view = Vec::with_capacity(payload.len());
    for shift in 0..8u8 {
        shifted_into(payload, shift, &mut view);
        let mut start = None;
        for index in 0..=view.len() {
            let printable = view.get(index).copied().is_some_and(is_printable);
            match (printable, start) {
                (true, None) => start = Some(index),
                (false, Some(from)) => {
                    if index - from >= min_chars {
                        found.push(FoundString {
                            bit_offset: from * 8 + usize::from(shift),
                            text: view[from..index].iter().map(|&b| char::from(b)).collect(),
                            wide: false,
                        });
                    }
                    start = None;
                }
                _ => {}
            }
        }
    }
    found.sort_by_key(|f| f.bit_offset);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits::BitWriter;

    #[test]
    fn finds_string_seen_on_the_wire() {
        // "CardPool_NewRole" at a 2-bit shift, as captured by nte-exporter,
        // plus the final partial byte the capture omits.
        let mut payload = vec![0xffu8; 7];
        payload.extend_from_slice(&[
            0x44, 0x00, 0x00, 0x00, 0x0c, 0x85, 0xc9, 0x91, 0x41, 0xbd, 0xbd, 0xb1, 0x7d, 0x39,
            0x95, 0xdd, 0x49, 0xbd, 0xb1, 0x95, 0x01, 0x00,
        ]);
        let found = find_fstrings(&payload);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "CardPool_NewRole");
        assert_eq!(found[0].byte_offset(), 7);
        assert_eq!(found[0].bit_shift(), 2);
        assert!(!found[0].wide);
    }

    #[test]
    fn finds_strings_at_every_shift() {
        for shift in 0..8u8 {
            let mut writer = BitWriter::new();
            writer.write_bits(0, shift);
            writer.write_fstring("FGashaponLotteryRecordData");
            writer.write_u32(0xffff_ffff);
            writer.write_fstring("限定キャラ");
            writer.write_bits(0, 8);
            let found = find_fstrings(&writer.into_bytes());
            let texts: Vec<&str> = found.iter().map(|f| f.text.as_str()).collect();
            assert_eq!(
                texts,
                ["FGashaponLotteryRecordData", "限定キャラ"],
                "shift {shift}"
            );
            assert_eq!(found[0].bit_offset, usize::from(shift));
            assert!(found[1].wide);
        }
    }

    #[test]
    fn ignores_noise_and_short_strings() {
        let mut state = 0x1234_5678_9abc_def0u64;
        let noise: Vec<u8> = (0..4096)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                (state >> 56) as u8
            })
            .collect();
        assert!(find_fstrings(&noise).is_empty());

        let mut writer = BitWriter::new();
        writer.write_fstring("abc");
        writer.write_bits(0, 8);
        assert!(find_fstrings(&writer.into_bytes()).is_empty());
        assert!(find_fstrings(&[]).is_empty());
    }

    #[test]
    fn finds_unprefixed_ascii_runs() {
        let mut writer = BitWriter::new();
        writer.write_bits(0b1, 1);
        writer.write_bytes(&[0x01, 0x02]);
        writer.write_bytes(b"/Game/Data/Skill");
        writer.write_bytes(&[0x00, 0x00]);
        let found = find_ascii_runs(&writer.into_bytes(), 6);
        assert!(found
            .iter()
            .any(|f| f.text == "/Game/Data/Skill" && f.bit_offset == 17));
    }
}

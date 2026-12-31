//! Decoder for pull-history reply pages.
//!
//! Provenance: worked out from a capture made with this app on 2026-12-27
//! (80 consecutive pages of the limited character board). Every page parsed,
//! and the byte length each page declares matched what the parser consumed.
//! The decoded first page was then compared with the in-game history by the
//! player and matched, row for row.
//!
//! A reply is one UDP payload. Somewhere inside it, at an arbitrary bit
//! offset, sits this block:
//!
//! ```text
//! FString  "FMonopolyLotteryRecordData"      struct name; the anchor we search for
//! i32      0
//! i32      byte length of everything below
//! i32      record count (5 on every page seen)
//! record * count:
//!     i32       roll       -1 and 0..=6 seen; meaning not confirmed
//!     FString   reward     "id" or "id,quantity"
//!     i32       0          always zero so far
//!     i32       n
//!     FString   * n        every item granted by this entry
//!     FString   pool       e.g. "CardPool_Character"
//!     i64       .NET ticks (100 ns since 0001-01-01)
//!     FString   banner     e.g. "Lottery_Nixia"
//! ```
//!
//! The reply also echoes the request's cursor and board selector at fixed
//! distances before the struct name. Records arrive newest first.
//!
//! Not confirmed: what `roll` means, and which time zone the ticks are in.

use crate::bits::{BitReader, BitWriter};
use crate::scan::find_fstring;

/// Name of the record struct; its presence identifies a reply page.
pub const RECORD_STRUCT: &str = "FMonopolyLotteryRecordData";

/// Sanity limits; a real page holds 5 records of 1-2 items.
const MAX_RECORDS: usize = 64;
const MAX_ITEMS: usize = 32;

/// Cursor units per page, as in the request.
const CURSOR_PER_PAGE: u32 = 4;

// Header fields, as bit distances *before* the struct name.
const CURSOR_BEFORE_ANCHOR: usize = 115;
const SELECTOR_BEFORE_ANCHOR: usize = 43;
// Constant bytes that surround those fields on every reply seen. They are
// checked so that a different message reusing the struct is not misread.
const BEFORE_CURSOR: [u8; 5] = [0x18, 0x10, 0x00, 0x00, 0x00];
const BEFORE_SELECTOR: [u8; 5] = [0x7c, 0x10, 0x00, 0x00, 0x00];

/// 100 ns ticks between 0001-01-01 and the Unix epoch.
const TICKS_AT_UNIX_EPOCH: i64 = 621_355_968_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRecord {
    /// First field of the record. Seen: -1 and 0 to 6. Probably the dice roll
    /// that produced this entry; not confirmed.
    pub roll: i32,
    /// Reward as sent: an id, optionally followed by `,quantity`.
    pub reward: String,
    /// Every item id granted by this entry (the reward plus any bonus).
    pub items: Vec<String>,
    pub pool: String,
    pub banner: String,
    /// .NET ticks as sent by the server.
    pub ticks: i64,
}

impl PullRecord {
    /// The reward id without its quantity.
    pub fn reward_id(&self) -> &str {
        self.reward.split(',').next().unwrap_or(&self.reward)
    }

    /// Quantity given with the reward; 1 when none is stated.
    pub fn quantity(&self) -> u32 {
        self.reward
            .split_once(',')
            .and_then(|(_, count)| count.trim().parse().ok())
            .unwrap_or(1)
    }

    /// Whether the reward id is all digits, which is how characters appear.
    pub fn is_character(&self) -> bool {
        let id = self.reward_id();
        !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
    }

    /// Items granted in addition to the reward itself.
    pub fn bonus_items(&self) -> impl Iterator<Item = &str> {
        let reward = self.reward_id();
        let mut skipped = false;
        self.items.iter().map(String::as_str).filter(move |item| {
            if !skipped && *item == reward {
                skipped = true;
                return false;
            }
            true
        })
    }

    /// The timestamp as microseconds since the Unix epoch, in whatever time
    /// zone the server wrote it.
    pub fn unix_micros(&self) -> i64 {
        (self.ticks - TICKS_AT_UNIX_EPOCH) / 10
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullPage {
    /// 1-based page number echoed from the request, when the header is the
    /// one we know.
    pub page: Option<u32>,
    /// Board selector echoed from the request (8 = limited character).
    pub selector: Option<u32>,
    pub records: Vec<PullRecord>,
}

impl PullPage {
    pub fn label(&self) -> String {
        let records = self.records.len();
        match self.page {
            Some(page) => format!("Pull history reply (page {page}, {records} records)"),
            None => format!("Pull history reply ({records} records)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PullDecodeError {
    #[error("the page ends before its records do")]
    Truncated,
    #[error("the page claims {0} records, more than a page can hold")]
    TooManyRecords(i32),
    #[error("a record claims {0} items, more than a record can hold")]
    TooManyItems(i32),
    #[error("the page declares {declared} bytes but its records take {consumed}")]
    LengthMismatch { declared: i32, consumed: usize },
}

impl PullDecodeError {
    /// The kind of failure, without its numbers: the same for every page
    /// that fails the same way.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Truncated => "truncated",
            Self::TooManyRecords(_) => "too_many_records",
            Self::TooManyItems(_) => "too_many_items",
            Self::LengthMismatch { .. } => "length_mismatch",
        }
    }
}

/// Bit offset of the struct-name string, if the payload contains it.
fn find_anchor(payload: &[u8]) -> Option<usize> {
    find_fstring(payload, RECORD_STRUCT)
}

fn bytes_at(payload: &[u8], bit: usize, count: usize) -> Option<Vec<u8>> {
    BitReader::at(payload, bit).read_bytes(count)
}

/// Page number and selector, when the bytes around them are the known ones.
fn read_header(payload: &[u8], anchor: usize) -> Option<(u32, u32)> {
    let cursor_at = anchor.checked_sub(CURSOR_BEFORE_ANCHOR)?;
    let selector_at = anchor.checked_sub(SELECTOR_BEFORE_ANCHOR)?;
    if bytes_at(payload, cursor_at.checked_sub(40)?, 5)? != BEFORE_CURSOR
        || bytes_at(payload, selector_at.checked_sub(40)?, 5)? != BEFORE_SELECTOR
    {
        return None;
    }
    let cursor = BitReader::at(payload, cursor_at).read_u32()?;
    let selector = BitReader::at(payload, selector_at).read_u32()?;
    (cursor % CURSOR_PER_PAGE == 0).then_some((cursor / CURSOR_PER_PAGE, selector))
}

fn read_records(reader: &mut BitReader<'_>) -> Result<Vec<PullRecord>, PullDecodeError> {
    use PullDecodeError::{TooManyItems, TooManyRecords, Truncated};

    let count = reader.read_i32().ok_or(Truncated)?;
    let wanted = usize::try_from(count)
        .ok()
        .filter(|&count| count <= MAX_RECORDS)
        .ok_or(TooManyRecords(count))?;

    let mut records = Vec::with_capacity(wanted);
    for _ in 0..wanted {
        let roll = reader.read_i32().ok_or(Truncated)?;
        let reward = reader.read_fstring().ok_or(Truncated)?;
        let _always_zero = reader.read_i32().ok_or(Truncated)?;
        let item_count = reader.read_i32().ok_or(Truncated)?;
        let items = usize::try_from(item_count)
            .ok()
            .filter(|&count| count <= MAX_ITEMS)
            .ok_or(TooManyItems(item_count))?;
        let items = (0..items)
            .map(|_| reader.read_fstring().ok_or(Truncated))
            .collect::<Result<Vec<_>, _>>()?;
        let pool = reader.read_fstring().ok_or(Truncated)?;
        let ticks = reader.read_u64().ok_or(Truncated)? as i64;
        let banner = reader.read_fstring().ok_or(Truncated)?;
        records.push(PullRecord {
            roll,
            reward,
            items,
            pool,
            banner,
            ticks,
        });
    }
    Ok(records)
}

/// Decode a UDP payload as a pull-history reply page.
///
/// `None` means the payload is not such a page; `Some(Err(_))` means it
/// carries the record struct but does not follow the layout we know.
pub fn decode_pull_page(payload: &[u8]) -> Option<Result<PullPage, PullDecodeError>> {
    let anchor = find_anchor(payload)?;
    let header = read_header(payload, anchor);

    let mut reader = BitReader::at(payload, anchor);
    reader.read_fstring()?;
    let decode = |reader: &mut BitReader<'_>| {
        let _always_zero = reader.read_i32().ok_or(PullDecodeError::Truncated)?;
        let declared = reader.read_i32().ok_or(PullDecodeError::Truncated)?;
        let start = reader.bit_position();
        let records = read_records(reader)?;
        let consumed = (reader.bit_position() - start) / 8;
        if usize::try_from(declared).ok() != Some(consumed) {
            return Err(PullDecodeError::LengthMismatch { declared, consumed });
        }
        Ok(records)
    };

    Some(decode(&mut reader).map(|records| PullPage {
        page: header.map(|(page, _)| page),
        selector: header.map(|(_, selector)| selector),
        records,
    }))
}

/// Build a payload that [`decode_pull_page`] reads back as `page`.
///
/// For samples and tests. The record block follows the real layout bit for
/// bit; the bytes in front of the header are filler, not a real packet header.
pub fn synth_pull_page(page: &PullPage, lead_bits: u8) -> Vec<u8> {
    let mut body = BitWriter::new();
    body.write_i32(page.records.len() as i32);
    for record in &page.records {
        body.write_i32(record.roll);
        body.write_fstring(&record.reward);
        body.write_i32(0);
        body.write_i32(record.items.len() as i32);
        for item in &record.items {
            body.write_fstring(item);
        }
        body.write_fstring(&record.pool);
        body.write_bits(record.ticks as u64, 64);
        body.write_fstring(&record.banner);
    }
    let body = body.into_bytes();

    let mut out = BitWriter::new();
    out.write_bits(0, lead_bits);
    out.write_bytes(&BEFORE_CURSOR);
    out.write_u32(page.page.unwrap_or(0) * CURSOR_PER_PAGE);
    out.write_bytes(&BEFORE_SELECTOR);
    out.write_u32(page.selector.unwrap_or(0));
    // Bits seen between the selector and the struct name on every reply.
    out.write_bits(0b000_1001_0000, 11);
    out.write_fstring(RECORD_STRUCT);
    out.write_i32(0);
    out.write_i32(body.len() as i32);
    out.write_bytes(&body);
    // A few trailing bits, as a real packet has more data after the block.
    out.write_bits(0b10110, 5);
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(roll: i32, reward: &str, items: &[&str], banner: &str, ticks: i64) -> PullRecord {
        PullRecord {
            roll,
            reward: reward.to_owned(),
            items: items.iter().map(|&item| item.to_owned()).collect(),
            pool: "CardPool_Character".to_owned(),
            banner: banner.to_owned(),
            ticks,
        }
    }

    fn sample_page() -> PullPage {
        // Shapes taken from the first real page; ids and times are made up.
        const TICKS: i64 = 639_000_000_000_000_000;
        PullPage {
            page: Some(7),
            selector: Some(8),
            records: vec![
                record(2, "item_a", &["item_a"], "Lottery_Test", TICKS),
                record(
                    -1,
                    "Dice_ticket_01,30",
                    &["Dice_ticket_01"],
                    "Lottery_Test",
                    TICKS,
                ),
                record(
                    6,
                    "item_b",
                    &["Dice_ticket_01", "item_b"],
                    "Lottery_Test",
                    TICKS,
                ),
                record(
                    4,
                    "1078",
                    &["Dice_ticket_01", "1078"],
                    "Lottery_Test",
                    TICKS,
                ),
                record(0, "item_a", &["item_a"], "Lottery_Other", TICKS - 10),
            ],
        }
    }

    #[test]
    fn round_trips_at_every_bit_offset() {
        let page = sample_page();
        for lead in [0u8, 1, 3, 7, 8, 13, 64] {
            let payload = synth_pull_page(&page, lead);
            assert_eq!(
                decode_pull_page(&payload),
                Some(Ok(page.clone())),
                "lead {lead}"
            );
        }
    }

    #[test]
    fn anchor_keeps_the_distances_seen_on_the_wire() {
        // On the wire the struct name starts at bit 371 and the cursor at bit
        // 256, behind 40 constant bits: 155 bits from header start to name.
        let payload = synth_pull_page(&sample_page(), 64);
        assert_eq!(find_anchor(&payload), Some(64 + 155));
        assert_eq!(
            find_anchor(&synth_pull_page(&sample_page(), 3)),
            Some(3 + 155)
        );
    }

    #[test]
    fn unknown_header_still_yields_records() {
        let page = sample_page();
        let mut payload = synth_pull_page(&page, 0);
        payload[0] ^= 0xff;
        let decoded = decode_pull_page(&payload).unwrap().unwrap();
        assert_eq!(decoded.page, None);
        assert_eq!(decoded.selector, None);
        assert_eq!(decoded.records, page.records);
        assert_eq!(decoded.label(), "Pull history reply (5 records)");
    }

    #[test]
    fn record_helpers() {
        let page = sample_page();
        let ticket = &page.records[1];
        assert_eq!(ticket.reward_id(), "Dice_ticket_01");
        assert_eq!(ticket.quantity(), 30);
        assert!(!ticket.is_character());
        assert_eq!(ticket.bonus_items().count(), 0);

        let character = &page.records[3];
        assert_eq!(character.reward_id(), "1078");
        assert_eq!(character.quantity(), 1);
        assert!(character.is_character());
        assert_eq!(
            character.bonus_items().collect::<Vec<_>>(),
            ["Dice_ticket_01"]
        );
        assert_eq!(page.label(), "Pull history reply (page 7, 5 records)");
    }

    #[test]
    fn ticks_convert_to_unix_time() {
        // 2026-12-24T16:15:39.105Z, the newest record of the first capture.
        let unix_ms: i64 = 1_798_128_939_105;
        let ticks = TICKS_AT_UNIX_EPOCH + unix_ms * 10_000;
        let record = record(1, "x", &["x"], "b", ticks);
        assert_eq!(record.unix_micros(), unix_ms * 1_000);
    }

    #[test]
    fn rejects_other_payloads() {
        assert_eq!(decode_pull_page(&[]), None);
        assert_eq!(decode_pull_page(&[0u8; 600]), None);
        let mut writer = BitWriter::new();
        writer.write_fstring("FGashaponLotteryRecordData");
        writer.write_bytes(&[0; 64]);
        assert_eq!(decode_pull_page(&writer.into_bytes()), None);
    }

    #[test]
    fn reports_pages_that_break_the_layout() {
        let payload = synth_pull_page(&sample_page(), 5);

        let cut = &payload[..payload.len() - 40];
        assert_eq!(decode_pull_page(cut), Some(Err(PullDecodeError::Truncated)));

        // Corrupt the declared byte length (the i32 after the name and a zero).
        // With 5 lead bits the anchor is byte-aligned, so bytes can be indexed.
        let anchor = find_anchor(&payload).unwrap();
        assert_eq!(anchor % 8, 0);
        let length_bit = anchor + (4 + RECORD_STRUCT.len() + 1 + 4) * 8;
        let mut wrong = payload.clone();
        wrong[length_bit / 8 + 1] ^= 0x10;
        assert!(matches!(
            decode_pull_page(&wrong),
            Some(Err(PullDecodeError::LengthMismatch { .. }))
        ));

        // A record count no page could hold.
        let mut writer = BitWriter::new();
        writer.write_fstring(RECORD_STRUCT);
        writer.write_i32(0);
        writer.write_i32(4);
        writer.write_i32(100_000);
        assert_eq!(
            decode_pull_page(&writer.into_bytes()),
            Some(Err(PullDecodeError::TooManyRecords(100_000)))
        );
    }
}

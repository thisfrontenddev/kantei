//! Decoder for the board state the server sends when the game logs in.
//!
//! Provenance: one capture made with this app on 2026-12-27. The block was
//! sent twice in the login data, identical both times, and the byte length it
//! declares matched what the parser consumed. It is sent at login only, so a
//! capture started after the game holds none.
//!
//! Somewhere inside one UDP payload, at an arbitrary bit offset:
//!
//! ```text
//! FString  "FMonopolyMapData"        struct name; the anchor we search for
//! i32      0
//! i32      byte length of everything below
//! i32      board count (2 seen: limited boards, permanent board)
//! board * count:
//!     FString   board      the board this kind is filed under
//!     FString   map type   "EMonopolyMapType::EMMT_Base_Map"
//!     FString   map id     "38", "41"; meaning unknown
//!     FString   "None"
//!     FString   map type   again
//!     FString   side path  "EMonopolySidePathType::EMSPT_None"
//!     FString   pool       "CardPool_Character", "CardPool_NewRole"
//!     FString   "None"
//!     i32       rolls since the latest S-rank character
//!     i32       rolls ever made on this kind of board
//!     i32       rolls since the latest Points Gift
//!     i32       the rolls ever made, again
//!     u8        flag       0 and 1 seen; meaning unknown
//!     i32       unknown    281 and 36 seen
//!     FString   "None"
//! ```
//!
//! How sure the meanings are. For the limited boards the first and third
//! numbers were 2 and 6, exactly what the stored history counts. The second
//! was 3046, the sum of the per-board roll counts the same login data lists
//! (`FMonopolyLotteryGiftData`), nine of which match the history board by
//! board. In both boards the third number equals the second modulo 10, the
//! Points Gift interval. The permanent board's numbers could not be checked:
//! its history was never captured. That is one login; a second one, taken
//! after a known number of rolls, would settle it.

use crate::bits::{BitReader, BitWriter};
use crate::scan::find_fstring;

/// Name of the struct; its presence identifies the block.
pub const BOARD_STRUCT: &str = "FMonopolyMapData";

/// The real block is over 400 bytes.
const MIN_PAYLOAD: usize = 64;
/// Sanity limit; two boards were seen.
const MAX_BOARDS: usize = 16;
/// What closes each list of fields.
const END_MARK: &str = "None";

/// What the server holds about one kind of board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardState {
    /// The board this kind is filed under: `Lottery_Permanent` for the
    /// permanent board, the oldest limited board for the limited ones.
    pub board: String,
    pub map_type: String,
    /// Short text after the map type ("38", "41"). Meaning unknown.
    pub map_id: String,
    pub side_path: String,
    /// The kind of board, named as in history records.
    pub pool: String,
    pub rolls_since_top: u32,
    pub total_rolls: u32,
    pub gift_progress: u32,
    /// The fourth number; equal to `total_rolls` wherever it was seen.
    pub total_rolls_again: u32,
    /// Meaning unknown.
    pub flag: u8,
    /// Meaning unknown.
    pub unknown: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BoardDecodeError {
    #[error("the board state ends before its boards do")]
    Truncated,
    #[error("the board state claims {0} boards, more than it can hold")]
    TooManyBoards(i32),
    #[error("a board does not follow the layout seen so far")]
    UnexpectedLayout,
    #[error("the board state declares {declared} bytes but its boards take {consumed}")]
    LengthMismatch { declared: i32, consumed: usize },
}

impl BoardDecodeError {
    /// The kind of failure, without its numbers: the same for every board
    /// state that fails the same way.
    pub fn name(&self) -> &'static str {
        match self {
            Truncated => "truncated",
            TooManyBoards(_) => "too_many_boards",
            UnexpectedLayout => "unexpected_layout",
            LengthMismatch { .. } => "length_mismatch",
        }
    }
}

use BoardDecodeError::{LengthMismatch, TooManyBoards, Truncated, UnexpectedLayout};

fn text(reader: &mut BitReader<'_>) -> Result<String, BoardDecodeError> {
    reader.read_fstring().ok_or(Truncated)
}

fn end_mark(reader: &mut BitReader<'_>) -> Result<(), BoardDecodeError> {
    if text(reader)? == END_MARK {
        Ok(())
    } else {
        Err(UnexpectedLayout)
    }
}

/// A counter: never negative.
fn count(reader: &mut BitReader<'_>) -> Result<u32, BoardDecodeError> {
    u32::try_from(reader.read_i32().ok_or(Truncated)?).map_err(|_| UnexpectedLayout)
}

fn read_board(reader: &mut BitReader<'_>) -> Result<BoardState, BoardDecodeError> {
    let board = text(reader)?;
    let map_type = text(reader)?;
    let map_id = text(reader)?;
    end_mark(reader)?;
    let _map_type_again = text(reader)?;
    let side_path = text(reader)?;
    let pool = text(reader)?;
    end_mark(reader)?;
    let rolls_since_top = count(reader)?;
    let total_rolls = count(reader)?;
    let gift_progress = count(reader)?;
    let total_rolls_again = count(reader)?;
    let flag = reader.read_u8().ok_or(Truncated)?;
    let unknown = reader.read_i32().ok_or(Truncated)?;
    end_mark(reader)?;
    if board.is_empty() || pool.is_empty() {
        return Err(UnexpectedLayout);
    }
    Ok(BoardState {
        board,
        map_type,
        map_id,
        side_path,
        pool,
        rolls_since_top,
        total_rolls,
        gift_progress,
        total_rolls_again,
        flag,
        unknown,
    })
}

fn read_block(reader: &mut BitReader<'_>) -> Result<Vec<BoardState>, BoardDecodeError> {
    let _always_zero = reader.read_i32().ok_or(Truncated)?;
    let declared = reader.read_i32().ok_or(Truncated)?;
    let start = reader.bit_position();
    let claimed = reader.read_i32().ok_or(Truncated)?;
    let wanted = usize::try_from(claimed)
        .ok()
        .filter(|&boards| boards <= MAX_BOARDS)
        .ok_or(TooManyBoards(claimed))?;
    let boards = (0..wanted)
        .map(|_| read_board(reader))
        .collect::<Result<Vec<_>, _>>()?;
    let consumed = (reader.bit_position() - start) / 8;
    if usize::try_from(declared).ok() != Some(consumed) {
        return Err(LengthMismatch { declared, consumed });
    }
    Ok(boards)
}

/// Decode a UDP payload as the board state sent at login.
///
/// `None` means the payload does not carry it; `Some(Err(_))` means it names
/// the struct but does not follow the layout we know.
pub fn decode_board_states(payload: &[u8]) -> Option<Result<Vec<BoardState>, BoardDecodeError>> {
    if payload.len() < MIN_PAYLOAD {
        return None;
    }
    let anchor = find_fstring(payload, BOARD_STRUCT)?;
    let mut reader = BitReader::at(payload, anchor);
    reader.read_fstring()?;
    Some(read_block(&mut reader))
}

/// How a packet carrying the board state is named in the packet list.
pub fn label(boards: &[BoardState]) -> String {
    let count = boards.len();
    format!(
        "Board state at login ({count} board{})",
        if count == 1 { "" } else { "s" }
    )
}

/// Build a payload that [`decode_board_states`] reads back as `boards`.
///
/// For samples and tests. The block follows the real layout bit for bit; the
/// bits around it are filler.
pub fn synth_board_states(boards: &[BoardState], lead_bits: u8) -> Vec<u8> {
    let mut body = BitWriter::new();
    body.write_i32(boards.len() as i32);
    for board in boards {
        body.write_fstring(&board.board);
        body.write_fstring(&board.map_type);
        body.write_fstring(&board.map_id);
        body.write_fstring(END_MARK);
        body.write_fstring(&board.map_type);
        body.write_fstring(&board.side_path);
        body.write_fstring(&board.pool);
        body.write_fstring(END_MARK);
        body.write_u32(board.rolls_since_top);
        body.write_u32(board.total_rolls);
        body.write_u32(board.gift_progress);
        body.write_u32(board.total_rolls_again);
        body.write_bits(u64::from(board.flag), 8);
        body.write_i32(board.unknown);
        body.write_fstring(END_MARK);
    }
    let body = body.into_bytes();

    let mut out = BitWriter::new();
    out.write_bits(0, lead_bits);
    out.write_fstring(BOARD_STRUCT);
    out.write_i32(0);
    out.write_i32(body.len() as i32);
    out.write_bytes(&body);
    // More login data follows the block in a real packet.
    out.write_bits(0b01001, 5);
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The block as the server sent it on 2026-12-27, moved onto the byte
    /// grid (in the packet it began 206 bits in).
    const REAL_BLOCK: &[&str] = &[
        "11000000464d6f6e6f706f6c794d6170446174610000000000a3010000020000000f0000004c6f74746572795f4e616e",
        "616c690020000000454d6f6e6f706f6c794d6170547970653a3a454d4d545f426173655f4d6170000300000033380005",
        "0000004e6f6e650020000000454d6f6e6f706f6c794d6170547970653a3a454d4d545f426173655f4d61700022000000",
        "454d6f6e6f706f6c795369646550617468547970653a3a454d5350545f4e6f6e65001300000043617264506f6f6c5f43",
        "686172616374657200050000004e6f6e650002000000e60b000006000000e60b00000019010000050000004e6f6e6500",
        "120000004c6f74746572795f5065726d616e656e740020000000454d6f6e6f706f6c794d6170547970653a3a454d4d54",
        "5f426173655f4d61700003000000343100050000004e6f6e650020000000454d6f6e6f706f6c794d6170547970653a3a",
        "454d4d545f426173655f4d61700022000000454d6f6e6f706f6c795369646550617468547970653a3a454d5350545f4e",
        "6f6e65001100000043617264506f6f6c5f4e6577526f6c6500050000004e6f6e65002800000011020000090000001102",
        "00000124000000050000004e6f6e6500",
    ];

    fn real_block() -> Vec<u8> {
        let hex: String = REAL_BLOCK.concat();
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    /// The block somewhere inside a packet, `lead_bits` off the byte grid.
    fn packet_with(block: &[u8], lead_bits: u8) -> Vec<u8> {
        let mut out = BitWriter::new();
        out.write_bytes(&[0x40, 0xff, 0xc1, 0x3b]);
        out.write_bits(0b10_1101, lead_bits);
        out.write_bytes(block);
        out.write_bits(0x12, 9);
        out.write_fstring("FMonopolyCachedChaseData");
        out.into_bytes()
    }

    fn board(pool: &str, rolls_since_top: u32, total_rolls: u32) -> BoardState {
        BoardState {
            board: "Lottery_Sample".to_owned(),
            map_type: "EMonopolyMapType::EMMT_Base_Map".to_owned(),
            map_id: "38".to_owned(),
            side_path: "EMonopolySidePathType::EMSPT_None".to_owned(),
            pool: pool.to_owned(),
            rolls_since_top,
            total_rolls,
            gift_progress: total_rolls % 10,
            total_rolls_again: total_rolls,
            flag: 1,
            unknown: -7,
        }
    }

    #[test]
    fn reads_the_block_the_server_sent() {
        for lead_bits in 0..8 {
            let boards = decode_board_states(&packet_with(&real_block(), lead_bits))
                .expect("the block is there")
                .expect("and follows the layout");
            let numbers: Vec<_> = boards
                .iter()
                .map(|b| {
                    (
                        b.board.as_str(),
                        b.pool.as_str(),
                        b.map_id.as_str(),
                        [
                            b.rolls_since_top,
                            b.total_rolls,
                            b.gift_progress,
                            b.total_rolls_again,
                        ],
                        b.flag,
                        b.unknown,
                    )
                })
                .collect();
            assert_eq!(
                numbers,
                [
                    (
                        "Lottery_Nanali",
                        "CardPool_Character",
                        "38",
                        [2, 3046, 6, 3046],
                        0,
                        281
                    ),
                    (
                        "Lottery_Permanent",
                        "CardPool_NewRole",
                        "41",
                        [40, 529, 9, 529],
                        1,
                        36
                    ),
                ]
            );
            assert_eq!(label(&boards), "Board state at login (2 boards)");
        }
    }

    #[test]
    fn synthetic_blocks_read_back() {
        let boards = vec![
            board("CardPool_Character", 12, 345),
            board("CardPool_NewRole", 0, 0),
        ];
        for lead_bits in 0..8 {
            let payload = synth_board_states(&boards, lead_bits);
            assert_eq!(decode_board_states(&payload), Some(Ok(boards.clone())));
        }
        // A payload too small to hold a board is not looked at.
        assert_eq!(decode_board_states(&synth_board_states(&[], 3)), None);
    }

    #[test]
    fn other_payloads_are_not_board_state() {
        assert_eq!(decode_board_states(&[0u8; 400]), None);
        assert_eq!(decode_board_states(&[]), None);
        let mut other = BitWriter::new();
        other.write_bits(0, 3);
        other.write_fstring("FMonopolyLotteryRecordData");
        other.write_bytes(&[0u8; 80]);
        assert_eq!(decode_board_states(&other.into_bytes()), None);
    }

    #[test]
    fn damaged_blocks_are_reported_not_guessed() {
        let whole = real_block();

        // Cut off inside the second board.
        let cut = packet_with(&whole[..whole.len() - 30], 0);
        let cut = &cut[..4 + whole.len() - 30];
        assert_eq!(decode_board_states(cut), Some(Err(Truncated)));

        // A declared length that does not fit what follows.
        let mut wrong_length = whole.clone();
        wrong_length[25] ^= 0x01;
        assert!(matches!(
            decode_board_states(&packet_with(&wrong_length, 5)),
            Some(Err(LengthMismatch {
                declared: 418,
                consumed: 419
            }))
        ));

        // A closing "None" that is something else.
        let mut wrong_mark = whole.clone();
        let at = whole.len() - 5;
        assert_eq!(&whole[at..at + 4], b"None");
        wrong_mark[at] = b'X';
        assert_eq!(
            decode_board_states(&packet_with(&wrong_mark, 2)),
            Some(Err(UnexpectedLayout))
        );

        // A count no packet could hold.
        let mut too_many = whole.clone();
        too_many[29..33].copy_from_slice(&500i32.to_le_bytes());
        assert_eq!(
            decode_board_states(&packet_with(&too_many, 0)),
            Some(Err(TooManyBoards(500)))
        );

        // A negative counter.
        let mut negative = synth_board_states(&[board("CardPool_Character", 1, 20)], 0);
        let needle = 20u32.to_le_bytes();
        let at = negative
            .windows(4)
            .position(|window| window == needle)
            .unwrap();
        negative[at..at + 4].copy_from_slice(&(-1i32).to_le_bytes());
        assert_eq!(decode_board_states(&negative), Some(Err(UnexpectedLayout)));
    }
}

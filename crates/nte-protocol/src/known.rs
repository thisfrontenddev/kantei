//! Recognizers for messages whose layout is (at least partly) understood.
//!
//! Provenance matters here, because a wrong recognizer silently mislabels data.
//! Every layout below is annotated with where it came from and whether it has
//! been confirmed against a capture made with this app.
//!
//! The two history requests come from the open-source `nte-exporter` project
//! (github.com/Golumpa/nte-exporter, read 2026-12). The character-board one
//! matched all 80 requests in our capture of 2026-12-27; the Mystery Box one
//! is still an **unverified candidate**.
//!
//! The page-count exchange is our own finding from that capture: right
//! before the first history page the client sends a 35-byte request naming
//! the board, and the server answers with the number of history pages (the
//! game shows it as "page 1 / 475"). The reply was seen alone in a 46-byte
//! packet and at the front of an 80-byte one shared with another message. A
//! second capture, paged to the end, confirmed the number is pages and not
//! entries. Integers in these messages sit two bits off the byte grid,
//! which is why page numbers, counts and selectors all read as multiples of
//! four when taken as whole bytes.

/// Which pull-history board a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullBoard {
    Permanent,
    LimitedCharacter,
    Other(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownMessage {
    /// Client asks for one page of character-banner pull history.
    PullHistoryRequest { board: PullBoard, page: u32 },
    /// Client asks for one page of Mystery Box history.
    MysteryBoxHistoryRequest { page: u32 },
    /// Client asks how many history pages a kind of board has. Sent when
    /// the history screen opens.
    PullCountRequest { selector: u32 },
    /// Server answers with the number of history pages (five entries each).
    PullCountReply { selector: u32, pages: u32 },
}

impl KnownMessage {
    pub fn label(&self) -> String {
        match self {
            Self::PullHistoryRequest { board, page } => {
                let board = match board {
                    PullBoard::Permanent => "permanent".to_owned(),
                    PullBoard::LimitedCharacter => "limited character".to_owned(),
                    PullBoard::Other(selector) => format!("selector {selector}"),
                };
                format!("Pull history request ({board}, page {page})")
            }
            Self::MysteryBoxHistoryRequest { page } => {
                format!("Mystery Box history request (page {page})")
            }
            Self::PullCountRequest { selector } => {
                format!("Pull history page count request (selector {selector})")
            }
            Self::PullCountReply { selector, pages } => {
                format!("Pull history page count: {pages} pages (selector {selector})")
            }
        }
    }
}

fn le32(payload: &[u8], at: usize) -> Option<u32> {
    let bytes = payload.get(at..at + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

// Character-banner history request. Source: nte-exporter `constants.py`. Unverified.
const PULL_REQUEST_LEN: usize = 45;
const PULL_REQUEST_CURSOR_AT: usize = 31;
const PULL_REQUEST_BANNER_AT: usize = 35;
const PULL_REQUEST_BANNER: u32 = 4220;
const PULL_REQUEST_SELECTOR_AT: usize = 40;
const SELECTOR_PERMANENT: u32 = 4;
const SELECTOR_LIMITED_CHARACTER: u32 = 8;

// Mystery Box history request. Source: nte-exporter `constants.py`. Unverified.
const BOX_REQUEST_LEN: usize = 54;
const BOX_REQUEST_CONSTANT_AT: usize = 26;
const BOX_REQUEST_CONSTANT: u32 = 2060;
const BOX_REQUEST_CURSOR_AT: usize = 31;
const BOX_REQUEST_KIND_AT: usize = 35;
const BOX_REQUEST_KIND: u32 = 2110;

// Page-count exchange. Source: our captures of 2026-12-27.
/// Bytes in front of every integer argument in these messages.
const INT_ARGUMENT: [u8; 5] = [0x18, 0x10, 0x00, 0x00, 0x00];
const ARGUMENTS_END: u8 = 0x0c;
/// Value in front of the arguments: 6 with one argument, 10 with two.
const ONE_ARGUMENT: u32 = 6;
const TWO_ARGUMENTS: u32 = 10;
const COUNT_REQUEST_LEN: usize = 35;
const COUNT_REQUEST_SIZE_AT: usize = 21;
const COUNT_REQUEST_SELECTOR_AT: usize = 30;
const COUNT_REPLY_LEN: usize = 46;
/// The reply can share its packet with messages that follow it. Past this
/// size a packet is something else that happens to carry the same bytes.
const COUNT_REPLY_MAX_LEN: usize = 160;
const COUNT_REPLY_SIZE_AT: usize = 23;
const COUNT_REPLY_PAGES_AT: usize = 32;
const COUNT_REPLY_SELECTOR_AT: usize = 41;

fn int_argument_before(payload: &[u8], at: usize) -> bool {
    at >= INT_ARGUMENT.len() && payload.get(at - INT_ARGUMENT.len()..at) == Some(&INT_ARGUMENT[..])
}

fn put(payload: &mut [u8], at: usize, bytes: &[u8]) {
    payload[at..at + bytes.len()].copy_from_slice(bytes);
}

/// Build a payload that [`recognize`] accepts as a page-count request.
/// For samples and tests only; the surrounding bytes are zero, not realistic.
pub fn synth_pull_count_request(selector: u32) -> Vec<u8> {
    let mut payload = vec![0u8; COUNT_REQUEST_LEN];
    put(
        &mut payload,
        COUNT_REQUEST_SIZE_AT,
        &ONE_ARGUMENT.to_le_bytes(),
    );
    put(&mut payload, COUNT_REQUEST_SELECTOR_AT - 5, &INT_ARGUMENT);
    put(
        &mut payload,
        COUNT_REQUEST_SELECTOR_AT,
        &selector.to_le_bytes(),
    );
    payload[COUNT_REQUEST_LEN - 1] = ARGUMENTS_END;
    payload
}

/// Build a payload that [`recognize`] accepts as a page-count reply.
/// For samples and tests only; the surrounding bytes are zero, not realistic.
pub fn synth_pull_count_reply(selector: u32, pages: u32) -> Vec<u8> {
    let mut payload = vec![0u8; COUNT_REPLY_LEN];
    put(
        &mut payload,
        COUNT_REPLY_SIZE_AT,
        &TWO_ARGUMENTS.to_le_bytes(),
    );
    put(&mut payload, COUNT_REPLY_PAGES_AT - 5, &INT_ARGUMENT);
    put(
        &mut payload,
        COUNT_REPLY_PAGES_AT,
        &(pages * 4).to_le_bytes(),
    );
    put(&mut payload, COUNT_REPLY_SELECTOR_AT - 5, &INT_ARGUMENT);
    put(
        &mut payload,
        COUNT_REPLY_SELECTOR_AT,
        &selector.to_le_bytes(),
    );
    payload[COUNT_REPLY_LEN - 1] = ARGUMENTS_END;
    payload
}

/// Match a UDP payload against the known message layouts.
pub fn recognize(payload: &[u8]) -> Option<KnownMessage> {
    match payload.len() {
        PULL_REQUEST_LEN if le32(payload, PULL_REQUEST_BANNER_AT)? == PULL_REQUEST_BANNER => {
            let board = match le32(payload, PULL_REQUEST_SELECTOR_AT)? {
                SELECTOR_PERMANENT => PullBoard::Permanent,
                SELECTOR_LIMITED_CHARACTER => PullBoard::LimitedCharacter,
                other => PullBoard::Other(other),
            };
            Some(KnownMessage::PullHistoryRequest {
                board,
                page: le32(payload, PULL_REQUEST_CURSOR_AT)? / 4,
            })
        }
        BOX_REQUEST_LEN
            if le32(payload, BOX_REQUEST_CONSTANT_AT)? == BOX_REQUEST_CONSTANT
                && le32(payload, BOX_REQUEST_KIND_AT)? == BOX_REQUEST_KIND =>
        {
            Some(KnownMessage::MysteryBoxHistoryRequest {
                page: le32(payload, BOX_REQUEST_CURSOR_AT)? / 2,
            })
        }
        COUNT_REQUEST_LEN
            if le32(payload, COUNT_REQUEST_SIZE_AT)? == ONE_ARGUMENT
                && int_argument_before(payload, COUNT_REQUEST_SELECTOR_AT)
                && payload[COUNT_REQUEST_LEN - 1] == ARGUMENTS_END =>
        {
            Some(KnownMessage::PullCountRequest {
                selector: le32(payload, COUNT_REQUEST_SELECTOR_AT)?,
            })
        }
        // Alone in its packet the reply ends the packet; with other messages
        // behind it, the fourteen fixed bytes are what identifies it.
        COUNT_REPLY_LEN..=COUNT_REPLY_MAX_LEN
            if le32(payload, COUNT_REPLY_SIZE_AT)? == TWO_ARGUMENTS
                && int_argument_before(payload, COUNT_REPLY_PAGES_AT)
                && int_argument_before(payload, COUNT_REPLY_SELECTOR_AT)
                && (payload.len() > COUNT_REPLY_LEN
                    || payload[COUNT_REPLY_LEN - 1] == ARGUMENTS_END) =>
        {
            let scaled = le32(payload, COUNT_REPLY_PAGES_AT)?;
            (scaled % 4 == 0).then_some(KnownMessage::PullCountReply {
                selector: le32(payload, COUNT_REPLY_SELECTOR_AT)?,
                pages: scaled / 4,
            })
        }
        _ => None,
    }
}

/// Build a payload that [`recognize`] accepts as a pull-history request.
/// For samples and tests only; the surrounding bytes are zero, not realistic.
pub fn synth_pull_history_request(selector: u32, page: u32) -> Vec<u8> {
    let mut payload = vec![0u8; PULL_REQUEST_LEN];
    payload[PULL_REQUEST_CURSOR_AT..PULL_REQUEST_CURSOR_AT + 4]
        .copy_from_slice(&(page * 4).to_le_bytes());
    payload[PULL_REQUEST_BANNER_AT..PULL_REQUEST_BANNER_AT + 4]
        .copy_from_slice(&PULL_REQUEST_BANNER.to_le_bytes());
    payload[PULL_REQUEST_SELECTOR_AT..PULL_REQUEST_SELECTOR_AT + 4]
        .copy_from_slice(&selector.to_le_bytes());
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_pull_history_requests() {
        assert_eq!(
            recognize(&synth_pull_history_request(SELECTOR_LIMITED_CHARACTER, 3)),
            Some(KnownMessage::PullHistoryRequest {
                board: PullBoard::LimitedCharacter,
                page: 3
            })
        );
        assert_eq!(
            recognize(&synth_pull_history_request(SELECTOR_PERMANENT, 0)),
            Some(KnownMessage::PullHistoryRequest {
                board: PullBoard::Permanent,
                page: 0
            })
        );
        assert!(matches!(
            recognize(&synth_pull_history_request(99, 1)),
            Some(KnownMessage::PullHistoryRequest {
                board: PullBoard::Other(99),
                ..
            })
        ));
    }

    #[test]
    fn recognizes_mystery_box_requests() {
        let mut payload = vec![0u8; BOX_REQUEST_LEN];
        payload[26..30].copy_from_slice(&2060u32.to_le_bytes());
        payload[31..35].copy_from_slice(&10u32.to_le_bytes());
        payload[35..39].copy_from_slice(&2110u32.to_le_bytes());
        assert_eq!(
            recognize(&payload),
            Some(KnownMessage::MysteryBoxHistoryRequest { page: 5 })
        );
    }

    #[test]
    fn recognizes_the_page_count_exchange() {
        // The two real packets of 2026-12-27, with their first nine bytes
        // (packet sequence numbers) zeroed.
        let mut request = vec![0u8; 9];
        request.extend_from_slice(&[
            0x2a, 0x13, 0x01, 0x22, 0x64, 0x96, 0x04, 0x06, 0x08, 0x18, 0xcb, 0xdd, 0x06, 0x00,
            0x00, 0x00, 0x18, 0x10, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x0c,
        ]);
        assert_eq!(
            recognize(&request),
            Some(KnownMessage::PullCountRequest { selector: 8 })
        );
        let mut reply = vec![0u8; 9];
        reply.extend_from_slice(&[
            0x56, 0xca, 0x10, 0x01, 0xc3, 0x67, 0x16, 0x07, 0x86, 0x0a, 0x50, 0xd5, 0x26, 0xf0,
            0x0a, 0x00, 0x00, 0x00, 0x18, 0x10, 0x00, 0x00, 0x00, 0x6c, 0x07, 0x00, 0x00, 0x18,
            0x10, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x0c,
        ]);
        let count = KnownMessage::PullCountReply {
            selector: 8,
            pages: 475,
        };
        assert_eq!(recognize(&reply), Some(count));
        assert_eq!(
            count.label(),
            "Pull history page count: 475 pages (selector 8)"
        );

        // The second capture's reply shared its 80-byte packet with another
        // message; the count sits at the same place.
        let mut shared = vec![0u8; 9];
        shared.extend_from_slice(&[
            0xc9, 0xcb, 0x10, 0x01, 0x64, 0x67, 0x16, 0x07, 0x86, 0x0a, 0x50, 0xd5, 0x26, 0xf0,
            0x0a, 0x00, 0x00, 0x00, 0x18, 0x10, 0x00, 0x00, 0x00, 0x6c, 0x07, 0x00, 0x00, 0x18,
            0x10, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x40, 0x02, 0xf3, 0xe0, 0x61, 0x01,
            0x2a, 0x40, 0x99, 0xe5, 0x0d, 0x35, 0xbb, 0x16, 0x41, 0x30, 0x20, 0x55, 0x00, 0x28,
            0xe9, 0x63, 0xdf, 0x08, 0x32, 0x20, 0xed, 0x3b, 0xc6, 0xe0, 0x63, 0xdf, 0x08, 0x00,
            0x03,
        ]);
        assert_eq!(shared.len(), 80);
        assert_eq!(recognize(&shared), Some(count));
        let mut too_long = synth_pull_count_reply(8, 475);
        too_long.resize(COUNT_REPLY_MAX_LEN + 1, 0);
        assert_eq!(recognize(&too_long), None);

        assert_eq!(recognize(&synth_pull_count_request(8)), recognize(&request));
        assert_eq!(recognize(&synth_pull_count_reply(8, 475)), Some(count));
        // Same size, different shape: not a count.
        let mut other = synth_pull_count_reply(8, 475);
        other[COUNT_REPLY_SIZE_AT] = 0x16;
        assert_eq!(recognize(&other), None);
        let mut odd = synth_pull_count_reply(8, 475);
        odd[COUNT_REPLY_PAGES_AT] |= 1;
        assert_eq!(recognize(&odd), None);
        assert_eq!(recognize(&[0u8; 35]), None);
        assert_eq!(recognize(&[0u8; 46]), None);
    }

    #[test]
    fn rejects_wrong_sizes_and_constants() {
        assert_eq!(recognize(&[0u8; 45]), None);
        assert_eq!(recognize(&[0u8; 54]), None);
        let mut longer = synth_pull_history_request(SELECTOR_PERMANENT, 1);
        longer.push(0);
        assert_eq!(recognize(&longer), None);
        assert_eq!(recognize(&[]), None);
    }

    #[test]
    fn labels_are_readable() {
        let label = recognize(&synth_pull_history_request(SELECTOR_PERMANENT, 2))
            .unwrap()
            .label();
        assert_eq!(label, "Pull history request (permanent, page 2)");
    }
}

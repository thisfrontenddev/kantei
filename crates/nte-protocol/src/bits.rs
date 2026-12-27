//! Bit-level reading and writing in Unreal Engine's order: least-significant
//! bit first, multi-byte integers little-endian.

/// Maximum characters accepted for a serialized string.
pub const MAX_STRING_CHARS: usize = 4096;

/// Return `data` as it reads when every byte starts `shift` bits later.
/// Only whole bytes are produced, so the result is one byte shorter for a
/// non-zero shift.
pub fn shifted(data: &[u8], shift: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    shifted_into(data, shift, &mut out);
    out
}

/// Like [`shifted`], reusing `out`'s allocation.
pub fn shifted_into(data: &[u8], shift: u8, out: &mut Vec<u8>) {
    debug_assert!(shift < 8);
    out.clear();
    if shift == 0 {
        out.extend_from_slice(data);
        return;
    }
    out.extend(
        data.windows(2)
            .map(|pair| (pair[0] >> shift) | (pair[1] << (8 - shift))),
    );
}

#[derive(Debug, Clone)]
pub struct BitReader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    /// Start reading at an absolute bit offset.
    pub fn at(data: &'a [u8], bit_offset: usize) -> Self {
        Self {
            data,
            position: bit_offset,
        }
    }

    pub fn bit_position(&self) -> usize {
        self.position
    }

    pub fn remaining_bits(&self) -> usize {
        (self.data.len() * 8).saturating_sub(self.position)
    }

    pub fn read_bit(&mut self) -> Option<bool> {
        let byte = *self.data.get(self.position / 8)?;
        let bit = (byte >> (self.position % 8)) & 1;
        self.position += 1;
        Some(bit == 1)
    }

    /// Read up to 64 bits; the first bit read becomes the lowest bit of the result.
    pub fn read_bits(&mut self, count: u8) -> Option<u64> {
        debug_assert!(count <= 64);
        if self.remaining_bits() < usize::from(count) {
            return None;
        }
        let mut value = 0u64;
        for index in 0..count {
            if self.read_bit()? {
                value |= 1 << index;
            }
        }
        Some(value)
    }

    pub fn read_u8(&mut self) -> Option<u8> {
        self.read_bits(8).map(|v| v as u8)
    }

    pub fn read_u16(&mut self) -> Option<u16> {
        self.read_bits(16).map(|v| v as u16)
    }

    pub fn read_u32(&mut self) -> Option<u32> {
        self.read_bits(32).map(|v| v as u32)
    }

    pub fn read_i32(&mut self) -> Option<i32> {
        self.read_u32().map(|v| v as i32)
    }

    pub fn read_u64(&mut self) -> Option<u64> {
        self.read_bits(64)
    }

    pub fn read_bytes(&mut self, count: usize) -> Option<Vec<u8>> {
        if self.remaining_bits() < count.checked_mul(8)? {
            return None;
        }
        (0..count).map(|_| self.read_u8()).collect()
    }

    /// Read an Unreal `FString`: an `i32` length that includes the terminator,
    /// positive for 8-bit characters and negative for UTF-16.
    pub fn read_fstring(&mut self) -> Option<String> {
        let length = self.read_i32()?;
        if length == 0 {
            return Some(String::new());
        }
        let chars = usize::try_from(length.unsigned_abs()).ok()?;
        if chars > MAX_STRING_CHARS {
            return None;
        }
        if length > 0 {
            let mut bytes = self.read_bytes(chars)?;
            if bytes.pop() != Some(0) {
                return None;
            }
            Some(bytes.iter().map(|&b| char::from(b)).collect())
        } else {
            let mut units = (0..chars)
                .map(|_| self.read_u16())
                .collect::<Option<Vec<u16>>>()?;
            if units.pop() != Some(0) {
                return None;
            }
            String::from_utf16(&units).ok()
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct BitWriter {
    data: Vec<u8>,
    bits: usize,
}

impl BitWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bit_len(&self) -> usize {
        self.bits
    }

    pub fn write_bit(&mut self, bit: bool) {
        if self.bits % 8 == 0 {
            self.data.push(0);
        }
        if bit {
            let last = self.data.len() - 1;
            self.data[last] |= 1 << (self.bits % 8);
        }
        self.bits += 1;
    }

    /// Write the lowest `count` bits of `value`, lowest bit first.
    pub fn write_bits(&mut self, value: u64, count: u8) {
        debug_assert!(count <= 64);
        for index in 0..count {
            self.write_bit((value >> index) & 1 == 1);
        }
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_bits(u64::from(byte), 8);
        }
    }

    pub fn write_u32(&mut self, value: u32) {
        self.write_bits(u64::from(value), 32);
    }

    pub fn write_i32(&mut self, value: i32) {
        self.write_u32(value as u32);
    }

    /// Write an Unreal `FString` (8-bit when the text is ASCII, UTF-16 otherwise).
    pub fn write_fstring(&mut self, text: &str) {
        if text.is_empty() {
            self.write_i32(0);
        } else if text.is_ascii() {
            self.write_i32(text.len() as i32 + 1);
            self.write_bytes(text.as_bytes());
            self.write_bits(0, 8);
        } else {
            let units: Vec<u16> = text.encode_utf16().collect();
            self.write_i32(-(units.len() as i32 + 1));
            for unit in units {
                self.write_bits(u64::from(unit), 16);
            }
            self.write_bits(0, 16);
        }
    }

    /// The written bytes; unused high bits of the last byte are zero.
    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes observed on the wire by the community `nte-exporter` project for the
    /// standard character banner: the string "CardPool_NewRole" starting 2 bits
    /// into a byte.
    pub(crate) const CARD_POOL_NEW_ROLE: [u8; 21] = [
        0x44, 0x00, 0x00, 0x00, 0x0c, 0x85, 0xc9, 0x91, 0x41, 0xbd, 0xbd, 0xb1, 0x7d, 0x39, 0x95,
        0xdd, 0x49, 0xbd, 0xb1, 0x95, 0x01,
    ];

    #[test]
    fn writer_reproduces_bytes_seen_on_the_wire() {
        let mut writer = BitWriter::new();
        writer.write_bits(0, 2);
        writer.write_fstring("CardPool_NewRole");
        let bytes = writer.into_bytes();
        assert_eq!(&bytes[..21], &CARD_POOL_NEW_ROLE);
    }

    #[test]
    fn reader_decodes_bytes_seen_on_the_wire() {
        let mut padded = CARD_POOL_NEW_ROLE.to_vec();
        padded.push(0);
        let mut reader = BitReader::at(&padded, 2);
        assert_eq!(reader.read_fstring().as_deref(), Some("CardPool_NewRole"));
    }

    #[test]
    fn shifted_view_exposes_text() {
        let view = shifted(&CARD_POOL_NEW_ROLE, 2);
        assert_eq!(&view[..4], &17i32.to_le_bytes());
        assert_eq!(&view[4..20], b"CardPool_NewRole");
        assert_eq!(shifted(&[0xab, 0xcd], 0), [0xab, 0xcd]);
        assert!(shifted(&[0xab], 3).is_empty());
    }

    #[test]
    fn integers_round_trip_at_odd_offsets() {
        let mut writer = BitWriter::new();
        writer.write_bit(true);
        writer.write_u32(0xdead_beef);
        writer.write_bits(0x1f, 5);
        writer.write_i32(-42);
        writer.write_bytes(&[1, 2, 3]);
        assert_eq!(writer.bit_len(), 1 + 32 + 5 + 32 + 24);

        let bytes = writer.into_bytes();
        let mut reader = BitReader::new(&bytes);
        assert_eq!(reader.read_bit(), Some(true));
        assert_eq!(reader.read_u32(), Some(0xdead_beef));
        assert_eq!(reader.read_bits(5), Some(0x1f));
        assert_eq!(reader.read_i32(), Some(-42));
        assert_eq!(reader.read_bytes(3), Some(vec![1, 2, 3]));
        assert_eq!(reader.bit_position(), 94);
        assert_eq!(reader.read_u32(), None);
    }

    #[test]
    fn fstring_variants_round_trip() {
        let mut writer = BitWriter::new();
        writer.write_bits(0, 5);
        writer.write_fstring("");
        writer.write_fstring("plain");
        writer.write_fstring("ナナリー");
        let bytes = writer.into_bytes();

        let mut reader = BitReader::at(&bytes, 5);
        assert_eq!(reader.read_fstring().as_deref(), Some(""));
        assert_eq!(reader.read_fstring().as_deref(), Some("plain"));
        assert_eq!(reader.read_fstring().as_deref(), Some("ナナリー"));
    }

    #[test]
    fn fstring_rejects_garbage() {
        // Huge length.
        assert_eq!(
            BitReader::new(&[0xff, 0xff, 0xff, 0x7f, 0, 0]).read_fstring(),
            None
        );
        // Missing terminator.
        assert_eq!(
            BitReader::new(&[2, 0, 0, 0, b'a', b'b']).read_fstring(),
            None
        );
        // Truncated body.
        assert_eq!(BitReader::new(&[9, 0, 0, 0, b'a']).read_fstring(), None);
    }
}

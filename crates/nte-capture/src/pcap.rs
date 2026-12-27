//! Minimal reader and writer for the classic libpcap file format.
//!
//! Captures are written as `LINKTYPE_RAW` (packets start at the IP header) with
//! microsecond timestamps, which Wireshark and tcpdump open directly.

use std::io::{self, Read, Write};

pub const LINKTYPE_ETHERNET: u32 = 1;
pub const LINKTYPE_RAW: u32 = 101;

const MAGIC_MICROS: u32 = 0xa1b2_c3d4;
const MAGIC_NANOS: u32 = 0xa1b2_3c4d;
const MAGIC_PCAPNG: u32 = 0x0a0d_0d0a;
const SNAPLEN: u32 = 65_535;
/// Upper bound on a single record, to reject corrupt files instead of allocating wildly.
const MAX_RECORD: u32 = 256 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PcapError {
    #[error(
        "this is a pcapng file; re-save it as classic pcap (Wireshark: File > Save As > pcap)"
    )]
    PcapNg,
    #[error("not a pcap file (magic {0:#010x})")]
    BadMagic(u32),
    #[error("unsupported link type {0}; expected raw IP (101) or Ethernet (1)")]
    UnsupportedLinkType(u32),
    #[error("corrupt pcap record of {0} bytes")]
    CorruptRecord(u32),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct PcapWriter<W: Write> {
    out: W,
}

impl<W: Write> PcapWriter<W> {
    /// Write the file header for a raw-IP capture.
    pub fn new(mut out: W) -> io::Result<Self> {
        out.write_all(&MAGIC_MICROS.to_le_bytes())?;
        out.write_all(&2u16.to_le_bytes())?; // version major
        out.write_all(&4u16.to_le_bytes())?; // version minor
        out.write_all(&0i32.to_le_bytes())?; // thiszone
        out.write_all(&0u32.to_le_bytes())?; // sigfigs
        out.write_all(&SNAPLEN.to_le_bytes())?;
        out.write_all(&LINKTYPE_RAW.to_le_bytes())?;
        Ok(Self { out })
    }

    /// Append one packet. `ts_us` is microseconds since the Unix epoch.
    pub fn write_packet(&mut self, ts_us: i64, frame: &[u8]) -> io::Result<()> {
        let ts = ts_us.max(0) as u64;
        let captured = frame.len().min(SNAPLEN as usize);
        self.out
            .write_all(&((ts / 1_000_000) as u32).to_le_bytes())?;
        self.out
            .write_all(&((ts % 1_000_000) as u32).to_le_bytes())?;
        self.out.write_all(&(captured as u32).to_le_bytes())?;
        self.out.write_all(&(frame.len() as u32).to_le_bytes())?;
        self.out.write_all(&frame[..captured])
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }

    pub fn into_inner(self) -> W {
        self.out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcapRecord {
    /// Microseconds since the Unix epoch.
    pub ts_us: i64,
    pub data: Vec<u8>,
}

impl PcapRecord {
    /// The bytes starting at the IP header, or `None` for non-IPv4 Ethernet frames.
    pub fn ip_frame(&self, linktype: u32) -> Option<&[u8]> {
        match linktype {
            LINKTYPE_RAW => Some(&self.data),
            LINKTYPE_ETHERNET => {
                let mut offset = 12;
                let mut ethertype = u16::from_be_bytes([*self.data.get(12)?, *self.data.get(13)?]);
                // Skip one or two 802.1Q / 802.1ad VLAN tags.
                while ethertype == 0x8100 || ethertype == 0x88a8 {
                    offset += 4;
                    ethertype =
                        u16::from_be_bytes([*self.data.get(offset)?, *self.data.get(offset + 1)?]);
                }
                (ethertype == 0x0800).then(|| &self.data[offset + 2..])
            }
            _ => None,
        }
    }
}

pub struct PcapReader<R: Read> {
    input: R,
    big_endian: bool,
    nanos: bool,
    linktype: u32,
}

impl<R: Read> PcapReader<R> {
    pub fn new(mut input: R) -> Result<Self, PcapError> {
        let mut header = [0u8; 24];
        input.read_exact(&mut header)?;
        let magic_le = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let (big_endian, nanos) = match magic_le {
            MAGIC_MICROS => (false, false),
            MAGIC_NANOS => (false, true),
            m if m.swap_bytes() == MAGIC_MICROS => (true, false),
            m if m.swap_bytes() == MAGIC_NANOS => (true, true),
            MAGIC_PCAPNG => return Err(PcapError::PcapNg),
            other => return Err(PcapError::BadMagic(other)),
        };
        let mut reader = Self {
            input,
            big_endian,
            nanos,
            linktype: 0,
        };
        reader.linktype = reader.u32_at(&header, 20);
        if !matches!(reader.linktype, LINKTYPE_RAW | LINKTYPE_ETHERNET) {
            return Err(PcapError::UnsupportedLinkType(reader.linktype));
        }
        Ok(reader)
    }

    pub fn linktype(&self) -> u32 {
        self.linktype
    }

    fn u32_at(&self, bytes: &[u8], at: usize) -> u32 {
        let raw = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        if self.big_endian {
            u32::from_be_bytes(raw)
        } else {
            u32::from_le_bytes(raw)
        }
    }

    /// Read the next record, or `None` at a clean end of file. A file that was
    /// cut off mid-record (for example by a crash) also ends cleanly.
    pub fn next_record(&mut self) -> Result<Option<PcapRecord>, PcapError> {
        let mut header = [0u8; 16];
        match self.input.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let seconds = i64::from(self.u32_at(&header, 0));
        let fraction = i64::from(self.u32_at(&header, 4));
        let captured = self.u32_at(&header, 8);
        if captured > MAX_RECORD {
            return Err(PcapError::CorruptRecord(captured));
        }
        let mut data = vec![0u8; captured as usize];
        match self.input.read_exact(&mut data) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let micros = if self.nanos {
            fraction / 1_000
        } else {
            fraction
        };
        Ok(Some(PcapRecord {
            ts_us: seconds * 1_000_000 + micros,
            data,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_then_read() {
        let mut writer = PcapWriter::new(Vec::new()).unwrap();
        writer
            .write_packet(1_798_372_800_123_456, &[1, 2, 3])
            .unwrap();
        writer.write_packet(1_798_372_801_000_001, &[]).unwrap();
        let bytes = writer.into_inner();

        let mut reader = PcapReader::new(bytes.as_slice()).unwrap();
        assert_eq!(reader.linktype(), LINKTYPE_RAW);
        let first = reader.next_record().unwrap().unwrap();
        assert_eq!(first.ts_us, 1_798_372_800_123_456);
        assert_eq!(first.data, [1, 2, 3]);
        assert_eq!(first.ip_frame(LINKTYPE_RAW), Some(&[1u8, 2, 3][..]));
        let second = reader.next_record().unwrap().unwrap();
        assert_eq!(second.ts_us, 1_798_372_801_000_001);
        assert!(second.data.is_empty());
        assert!(reader.next_record().unwrap().is_none());
    }

    #[test]
    fn truncated_tail_ends_cleanly() {
        let mut writer = PcapWriter::new(Vec::new()).unwrap();
        writer.write_packet(1, &[9; 32]).unwrap();
        writer.write_packet(2, &[9; 32]).unwrap();
        let mut bytes = writer.into_inner();
        bytes.truncate(bytes.len() - 10);

        let mut reader = PcapReader::new(bytes.as_slice()).unwrap();
        assert!(reader.next_record().unwrap().is_some());
        assert!(reader.next_record().unwrap().is_none());
    }

    #[test]
    fn reads_big_endian_nanosecond_files() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC_NANOS.to_be_bytes());
        bytes.extend_from_slice(&[0, 2, 0, 4]);
        bytes.extend_from_slice(&[0; 8]);
        bytes.extend_from_slice(&SNAPLEN.to_be_bytes());
        bytes.extend_from_slice(&LINKTYPE_ETHERNET.to_be_bytes());
        bytes.extend_from_slice(&5u32.to_be_bytes());
        bytes.extend_from_slice(&7_000u32.to_be_bytes()); // 7000 ns = 7 us
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&[0xaa, 0xbb]);

        let mut reader = PcapReader::new(bytes.as_slice()).unwrap();
        assert_eq!(reader.linktype(), LINKTYPE_ETHERNET);
        let record = reader.next_record().unwrap().unwrap();
        assert_eq!(record.ts_us, 5_000_007);
        assert_eq!(record.data, [0xaa, 0xbb]);
    }

    #[test]
    fn ethernet_frames_are_unwrapped() {
        let mut plain = vec![0u8; 12];
        plain.extend_from_slice(&[0x08, 0x00, 0x45, 0x00]);
        let record = PcapRecord {
            ts_us: 0,
            data: plain,
        };
        assert_eq!(
            record.ip_frame(LINKTYPE_ETHERNET),
            Some(&[0x45u8, 0x00][..])
        );

        let mut vlan = vec![0u8; 12];
        vlan.extend_from_slice(&[0x81, 0x00, 0x00, 0x05, 0x08, 0x00, 0x45]);
        let record = PcapRecord {
            ts_us: 0,
            data: vlan,
        };
        assert_eq!(record.ip_frame(LINKTYPE_ETHERNET), Some(&[0x45u8][..]));

        let mut arp = vec![0u8; 12];
        arp.extend_from_slice(&[0x08, 0x06, 0x00]);
        let record = PcapRecord {
            ts_us: 0,
            data: arp,
        };
        assert_eq!(record.ip_frame(LINKTYPE_ETHERNET), None);
    }

    #[test]
    fn rejects_foreign_files() {
        let pcapng = [
            0x0a, 0x0d, 0x0d, 0x0a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert!(matches!(
            PcapReader::new(&pcapng[..]),
            Err(PcapError::PcapNg)
        ));
        assert!(matches!(
            PcapReader::new(&[0x42u8; 24][..]),
            Err(PcapError::BadMagic(_))
        ));
    }
}

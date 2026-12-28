//! IPv4 / UDP / TCP header parsing and (for tests and samples) building.

use std::net::{Ipv4Addr, SocketAddrV4};

use serde::Serialize;
use ts_rs::TS;

const IPPROTO_TCP: u8 = 6;
const IPPROTO_UDP: u8 = 17;
const IPV4_MIN_HEADER: usize = 20;
const UDP_HEADER: usize = 8;
const TCP_MIN_HEADER: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Udp,
    Tcp,
}

/// Direction relative to this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Client to server.
    Outbound,
    /// Server to client.
    Inbound,
}

/// A parsed transport-layer datagram borrowing its payload from the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Datagram<'a> {
    pub transport: Transport,
    pub src: SocketAddrV4,
    pub dst: SocketAddrV4,
    pub payload: &'a [u8],
    /// TCP flag byte (FIN/SYN/RST/PSH/ACK/URG), `None` for UDP.
    pub tcp_flags: Option<u8>,
}

impl Datagram<'_> {
    /// Direction as seen from `local`. Anything not sent by `local` counts as inbound.
    pub fn direction(&self, local: Ipv4Addr) -> Direction {
        if *self.src.ip() == local {
            Direction::Outbound
        } else {
            Direction::Inbound
        }
    }

    /// `(local, remote)` endpoints for the given direction.
    pub fn endpoints(&self, direction: Direction) -> (SocketAddrV4, SocketAddrV4) {
        match direction {
            Direction::Outbound => (self.src, self.dst),
            Direction::Inbound => (self.dst, self.src),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("frame is shorter than its headers claim")]
    Truncated,
    #[error("not an IPv4 packet")]
    NotIpv4,
    #[error("malformed header")]
    BadHeader,
    #[error("IP fragment (reassembly is not supported)")]
    Fragment,
    #[error("unsupported IP protocol {0}")]
    UnsupportedProtocol(u8),
}

fn be16(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

/// Parse a frame that starts at the IPv4 header.
pub fn parse_ipv4(frame: &[u8]) -> Result<Datagram<'_>, ParseError> {
    if frame.len() < IPV4_MIN_HEADER {
        return Err(ParseError::Truncated);
    }
    if frame[0] >> 4 != 4 {
        return Err(ParseError::NotIpv4);
    }
    let header_len = usize::from(frame[0] & 0x0f) * 4;
    if header_len < IPV4_MIN_HEADER {
        return Err(ParseError::BadHeader);
    }
    if frame.len() < header_len {
        return Err(ParseError::Truncated);
    }
    // More-fragments flag or a non-zero fragment offset.
    if be16(frame, 6) & 0x3fff != 0 {
        return Err(ParseError::Fragment);
    }

    // Segmentation offload can leave total length as 0 on outbound captures;
    // fall back to the captured length whenever the field is implausible.
    let total_len = usize::from(be16(frame, 2));
    let end = if (header_len..=frame.len()).contains(&total_len) {
        total_len
    } else {
        frame.len()
    };

    let src_ip = Ipv4Addr::new(frame[12], frame[13], frame[14], frame[15]);
    let dst_ip = Ipv4Addr::new(frame[16], frame[17], frame[18], frame[19]);
    let segment = &frame[header_len..end];

    match frame[9] {
        IPPROTO_UDP => {
            if segment.len() < UDP_HEADER {
                return Err(ParseError::Truncated);
            }
            let udp_len = usize::from(be16(segment, 4));
            let payload_end = if (UDP_HEADER..=segment.len()).contains(&udp_len) {
                udp_len
            } else {
                segment.len()
            };
            Ok(Datagram {
                transport: Transport::Udp,
                src: SocketAddrV4::new(src_ip, be16(segment, 0)),
                dst: SocketAddrV4::new(dst_ip, be16(segment, 2)),
                payload: &segment[UDP_HEADER..payload_end],
                tcp_flags: None,
            })
        }
        IPPROTO_TCP => {
            if segment.len() < TCP_MIN_HEADER {
                return Err(ParseError::Truncated);
            }
            let data_offset = usize::from(segment[12] >> 4) * 4;
            if data_offset < TCP_MIN_HEADER {
                return Err(ParseError::BadHeader);
            }
            if data_offset > segment.len() {
                return Err(ParseError::Truncated);
            }
            Ok(Datagram {
                transport: Transport::Tcp,
                src: SocketAddrV4::new(src_ip, be16(segment, 0)),
                dst: SocketAddrV4::new(dst_ip, be16(segment, 2)),
                payload: &segment[data_offset..],
                tcp_flags: Some(segment[13]),
            })
        }
        other => Err(ParseError::UnsupportedProtocol(other)),
    }
}

fn ipv4_checksum(header: &[u8]) -> u16 {
    let mut sum: u32 = header
        .chunks(2)
        .map(|pair| u32::from(u16::from_be_bytes([pair[0], *pair.get(1).unwrap_or(&0)])))
        .sum();
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

fn ipv4_header(protocol: u8, src: Ipv4Addr, dst: Ipv4Addr, segment_len: usize) -> [u8; 20] {
    let total = u16::try_from(IPV4_MIN_HEADER + segment_len).expect("packet exceeds 64 KiB");
    let mut header = [0u8; 20];
    header[0] = 0x45;
    header[2..4].copy_from_slice(&total.to_be_bytes());
    header[6] = 0x40; // don't fragment
    header[8] = 64; // TTL
    header[9] = protocol;
    header[12..16].copy_from_slice(&src.octets());
    header[16..20].copy_from_slice(&dst.octets());
    let checksum = ipv4_checksum(&header);
    header[10..12].copy_from_slice(&checksum.to_be_bytes());
    header
}

/// Build an IPv4 + UDP frame. The UDP checksum is left at 0 ("not computed"),
/// which is valid for IPv4.
pub fn build_udp_ipv4(src: SocketAddrV4, dst: SocketAddrV4, payload: &[u8]) -> Vec<u8> {
    let udp_len = UDP_HEADER + payload.len();
    let mut frame = Vec::with_capacity(IPV4_MIN_HEADER + udp_len);
    frame.extend_from_slice(&ipv4_header(IPPROTO_UDP, *src.ip(), *dst.ip(), udp_len));
    frame.extend_from_slice(&src.port().to_be_bytes());
    frame.extend_from_slice(&dst.port().to_be_bytes());
    frame.extend_from_slice(&(udp_len as u16).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(payload);
    frame
}

/// Build an IPv4 + TCP frame with a minimal header. Sequence numbers and the
/// TCP checksum are zero; this exists for samples and tests only.
pub fn build_tcp_ipv4(src: SocketAddrV4, dst: SocketAddrV4, flags: u8, payload: &[u8]) -> Vec<u8> {
    let tcp_len = TCP_MIN_HEADER + payload.len();
    let mut frame = Vec::with_capacity(IPV4_MIN_HEADER + tcp_len);
    frame.extend_from_slice(&ipv4_header(IPPROTO_TCP, *src.ip(), *dst.ip(), tcp_len));
    let mut tcp = [0u8; TCP_MIN_HEADER];
    tcp[0..2].copy_from_slice(&src.port().to_be_bytes());
    tcp[2..4].copy_from_slice(&dst.port().to_be_bytes());
    tcp[12] = 5 << 4;
    tcp[13] = flags;
    tcp[14..16].copy_from_slice(&0xffffu16.to_be_bytes());
    frame.extend_from_slice(&tcp);
    frame.extend_from_slice(payload);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(a: [u8; 4], port: u16) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::from(a), port)
    }

    #[test]
    fn udp_round_trip() {
        let src = addr([192, 168, 1, 50], 51820);
        let dst = addr([203, 0, 113, 10], 20001);
        let frame = build_udp_ipv4(src, dst, b"hello");
        let parsed = parse_ipv4(&frame).unwrap();
        assert_eq!(parsed.transport, Transport::Udp);
        assert_eq!(parsed.src, src);
        assert_eq!(parsed.dst, dst);
        assert_eq!(parsed.payload, b"hello");
        assert_eq!(parsed.tcp_flags, None);
        assert_eq!(parsed.direction(*src.ip()), Direction::Outbound);
        assert_eq!(parsed.direction(*dst.ip()), Direction::Inbound);
        assert_eq!(parsed.endpoints(Direction::Inbound), (dst, src));
    }

    #[test]
    fn tcp_round_trip() {
        let src = addr([10, 0, 0, 2], 50000);
        let dst = addr([203, 0, 113, 20], 443);
        let frame = build_tcp_ipv4(src, dst, 0x18, b"payload");
        let parsed = parse_ipv4(&frame).unwrap();
        assert_eq!(parsed.transport, Transport::Tcp);
        assert_eq!(parsed.payload, b"payload");
        assert_eq!(parsed.tcp_flags, Some(0x18));
    }

    #[test]
    fn header_checksum_verifies() {
        let frame = build_udp_ipv4(addr([1, 2, 3, 4], 1), addr([5, 6, 7, 8], 2), &[]);
        // A header that includes its own checksum sums to zero.
        assert_eq!(ipv4_checksum(&frame[..20]), 0);
    }

    #[test]
    fn trailing_padding_is_not_payload() {
        let mut frame = build_udp_ipv4(addr([1, 2, 3, 4], 1), addr([5, 6, 7, 8], 2), b"abc");
        frame.extend_from_slice(&[0xee; 6]); // Ethernet minimum-size padding
        assert_eq!(parse_ipv4(&frame).unwrap().payload, b"abc");
    }

    #[test]
    fn zero_total_length_falls_back_to_frame_length() {
        let mut frame = build_udp_ipv4(addr([1, 2, 3, 4], 1), addr([5, 6, 7, 8], 2), b"abc");
        frame[2] = 0;
        frame[3] = 0;
        assert_eq!(parse_ipv4(&frame).unwrap().payload, b"abc");
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(parse_ipv4(&[0x45; 10]), Err(ParseError::Truncated));

        let mut v6 = build_udp_ipv4(addr([1, 2, 3, 4], 1), addr([5, 6, 7, 8], 2), b"abc");
        v6[0] = 0x60;
        assert_eq!(parse_ipv4(&v6), Err(ParseError::NotIpv4));

        let mut fragment = build_udp_ipv4(addr([1, 2, 3, 4], 1), addr([5, 6, 7, 8], 2), b"abc");
        fragment[6] = 0x20; // more fragments
        assert_eq!(parse_ipv4(&fragment), Err(ParseError::Fragment));

        let mut icmp = build_udp_ipv4(addr([1, 2, 3, 4], 1), addr([5, 6, 7, 8], 2), b"abc");
        icmp[9] = 1;
        assert_eq!(parse_ipv4(&icmp), Err(ParseError::UnsupportedProtocol(1)));

        let short_udp = &build_udp_ipv4(addr([1, 2, 3, 4], 1), addr([5, 6, 7, 8], 2), b"")[..24];
        assert_eq!(parse_ipv4(short_udp), Err(ParseError::Truncated));
    }
}

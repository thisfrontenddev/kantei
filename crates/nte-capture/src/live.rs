//! Live capture through a Windows raw socket in "receive all" mode.
//!
//! This needs no driver install, only administrator rights. The socket is a
//! read-only tap on the chosen network interface: it never sends anything.

use std::ffi::c_void;
use std::io::{self, Read};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::os::windows::io::AsRawSocket;
use std::ptr;
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Networking::WinSock::{WSAIoctl, SOCKET};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::CaptureError;

/// `SIO_RCVALL`: deliver every IPv4 packet seen on the bound interface.
const SIO_RCVALL: u32 = 0x9800_0001;
const RCVALL_ON: u32 = 1;
const WSAEACCES: i32 = 10013;
const RECV_BUFFER_BYTES: usize = 8 * 1024 * 1024;
const MAX_FRAME: usize = 65_535;
/// How long a read waits before returning `None`, so callers can check for shutdown.
pub const READ_TIMEOUT: Duration = Duration::from_millis(200);

pub struct RawSocketCapture {
    socket: Socket,
    local_ip: Ipv4Addr,
    buffer: Vec<u8>,
}

fn classify(error: io::Error) -> CaptureError {
    if error.kind() == io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(WSAEACCES) {
        CaptureError::NotElevated
    } else {
        CaptureError::Io(error)
    }
}

impl RawSocketCapture {
    /// Open a capture on the interface that owns `local_ip`.
    pub fn open(local_ip: Ipv4Addr) -> Result<Self, CaptureError> {
        let socket =
            Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::from(0))).map_err(classify)?;
        socket
            .bind(&SocketAddr::V4(SocketAddrV4::new(local_ip, 0)).into())
            .map_err(classify)?;
        // A bigger buffer only reduces drops under load; failing to grow it is not fatal.
        let _ = socket.set_recv_buffer_size(RECV_BUFFER_BYTES);
        socket.set_read_timeout(Some(READ_TIMEOUT))?;

        let enable: u32 = RCVALL_ON;
        let mut returned: u32 = 0;
        // SAFETY: the socket handle is valid for the lifetime of `socket`, the input
        // buffer is a live u32, and no output buffer or overlapped I/O is used.
        let rc = unsafe {
            WSAIoctl(
                socket.as_raw_socket() as SOCKET,
                SIO_RCVALL,
                ptr::from_ref(&enable).cast::<c_void>(),
                size_of::<u32>() as u32,
                ptr::null_mut(),
                0,
                &mut returned,
                ptr::null_mut(),
                None,
            )
        };
        if rc != 0 {
            return Err(classify(io::Error::last_os_error()));
        }

        Ok(Self {
            socket,
            local_ip,
            buffer: vec![0u8; MAX_FRAME],
        })
    }

    pub fn local_ip(&self) -> Ipv4Addr {
        self.local_ip
    }

    /// Wait for the next frame (starting at the IPv4 header).
    /// Returns `Ok(None)` when nothing arrived within [`READ_TIMEOUT`].
    pub fn next_frame(&mut self) -> Result<Option<&[u8]>, CaptureError> {
        match self.socket.read(&mut self.buffer) {
            Ok(len) => Ok(Some(&self.buffer[..len])),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(None)
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(None),
            Err(e) => Err(CaptureError::Io(e)),
        }
    }
}

/// The IPv4 address of the interface the default route uses.
///
/// Connecting a UDP socket only asks the OS to pick a route; no packet is sent.
pub fn default_local_ipv4() -> io::Result<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // 192.0.2.0/24 is reserved for documentation and is never a real host.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
    match socket.local_addr()? {
        SocketAddr::V4(addr) if !addr.ip().is_unspecified() => Ok(*addr.ip()),
        _ => Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "no IPv4 route available",
        )),
    }
}

/// Whether this process runs with an elevated (administrator) token.
pub fn is_elevated() -> bool {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: plain Win32 token query on our own process; every pointer refers to
    // a live local and the token handle is closed before returning.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            ptr::from_mut(&mut elevation).cast::<c_void>(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

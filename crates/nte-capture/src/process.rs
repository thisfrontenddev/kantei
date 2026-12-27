//! Attribute sockets to the game process using the OS socket tables.
//!
//! This asks Windows which local ports belong to which process ID. It never
//! opens a handle to the game process itself.

use std::collections::HashSet;
use std::ffi::c_void;
use std::io;
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE, NO_ERROR,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
    MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDP6TABLE_OWNER_PID,
    MIB_UDPROW_OWNER_PID, MIB_UDPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

use crate::Transport;

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;

/// Process IDs whose executable name matches one of `names` (case-insensitive).
pub fn pids_by_name(names: &[String]) -> io::Result<Vec<u32>> {
    // SAFETY: standard Toolhelp snapshot walk; `entry` is a correctly sized,
    // zero-initialised PROCESSENTRY32W and the snapshot handle is closed below.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut pids = Vec::new();
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if names.iter().any(|name| name.eq_ignore_ascii_case(&exe)) {
                pids.push(entry.th32ProcessID);
            }
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        Ok(pids)
    }
}

/// Local ports owned by a set of processes.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PortSet {
    pub udp: HashSet<u16>,
    pub tcp: HashSet<u16>,
}

impl PortSet {
    pub fn contains(&self, transport: Transport, port: u16) -> bool {
        match transport {
            Transport::Udp => self.udp.contains(&port),
            Transport::Tcp => self.tcp.contains(&port),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.udp.is_empty() && self.tcp.is_empty()
    }
}

/// Call a `GetExtended*Table` function until the buffer is large enough.
/// The buffer is `u32`-aligned, which matches every table row type.
fn fetch_table(mut call: impl FnMut(*mut c_void, *mut u32) -> u32) -> io::Result<Vec<u32>> {
    let mut buffer: Vec<u32> = Vec::new();
    let mut size: u32 = 0;
    for _ in 0..8 {
        let pointer = if buffer.is_empty() {
            ptr::null_mut()
        } else {
            buffer.as_mut_ptr().cast::<c_void>()
        };
        match call(pointer, &mut size) {
            NO_ERROR => return Ok(buffer),
            ERROR_INSUFFICIENT_BUFFER => {
                // Leave headroom: sockets can appear between the two calls.
                buffer = vec![0u32; (size as usize).div_ceil(4) + 256];
                size = (buffer.len() * 4) as u32;
            }
            other => return Err(io::Error::from_raw_os_error(other as i32)),
        }
    }
    Err(io::Error::other(
        "socket table kept growing while it was read",
    ))
}

/// Read `(port, pid)` pairs out of a table whose layout is `{ u32 count; Row rows[]; }`.
macro_rules! owned_ports {
    ($buffer:expr, $table:ty, $row:ty, $pids:expr, $into:expr) => {{
        let buffer: &Vec<u32> = $buffer;
        if !buffer.is_empty() {
            let table = buffer.as_ptr().cast::<$table>();
            // SAFETY: the buffer was filled by the matching GetExtended*Table call, is
            // u32-aligned, and holds `dwNumEntries` rows directly after the count.
            let rows = unsafe {
                let count = (*table).dwNumEntries as usize;
                let first = ptr::addr_of!((*table).table).cast::<$row>();
                let available =
                    (buffer.len() * 4).saturating_sub(size_of::<u32>()) / size_of::<$row>();
                std::slice::from_raw_parts(first, count.min(available))
            };
            for row in rows {
                if $pids.contains(&row.dwOwningPid) {
                    // The port sits in the low 16 bits in network byte order.
                    $into.insert(u16::from_be(row.dwLocalPort as u16));
                }
            }
        }
    }};
}

/// Local UDP and TCP ports (IPv4 and dual-stack IPv6 sockets) owned by `pids`.
pub fn ports_for_pids(pids: &[u32]) -> io::Result<PortSet> {
    let mut ports = PortSet::default();
    if pids.is_empty() {
        return Ok(ports);
    }

    // SAFETY (all four closures): `pointer`/`size` come from `fetch_table`, which
    // passes either null with size 0 or a buffer of exactly `size` bytes.
    let udp4 = fetch_table(|pointer, size| unsafe {
        GetExtendedUdpTable(pointer, size, 0, AF_INET, UDP_TABLE_OWNER_PID, 0)
    })?;
    owned_ports!(
        &udp4,
        MIB_UDPTABLE_OWNER_PID,
        MIB_UDPROW_OWNER_PID,
        pids,
        ports.udp
    );

    let udp6 = fetch_table(|pointer, size| unsafe {
        GetExtendedUdpTable(pointer, size, 0, AF_INET6, UDP_TABLE_OWNER_PID, 0)
    })?;
    owned_ports!(
        &udp6,
        MIB_UDP6TABLE_OWNER_PID,
        MIB_UDP6ROW_OWNER_PID,
        pids,
        ports.udp
    );

    let tcp4 = fetch_table(|pointer, size| unsafe {
        GetExtendedTcpTable(pointer, size, 0, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0)
    })?;
    owned_ports!(
        &tcp4,
        MIB_TCPTABLE_OWNER_PID,
        MIB_TCPROW_OWNER_PID,
        pids,
        ports.tcp
    );

    let tcp6 = fetch_table(|pointer, size| unsafe {
        GetExtendedTcpTable(pointer, size, 0, AF_INET6, TCP_TABLE_OWNER_PID_ALL, 0)
    })?;
    owned_ports!(
        &tcp6,
        MIB_TCP6TABLE_OWNER_PID,
        MIB_TCP6ROW_OWNER_PID,
        pids,
        ports.tcp
    );

    Ok(ports)
}

/// What changed during a [`ProcessFilter::refresh_if_due`] call.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Refresh {
    pub pids_changed: bool,
    /// At least one port was newly attributed to the game.
    pub ports_added: bool,
}

/// Keeps an up-to-date view of which local ports belong to the watched processes.
pub struct ProcessFilter {
    names: Vec<String>,
    pids: Vec<u32>,
    ports: PortSet,
    last_pid_scan: Option<Instant>,
    last_port_scan: Option<Instant>,
}

impl ProcessFilter {
    /// How often to look for the process while it is not running / running.
    const PID_SCAN_IDLE: Duration = Duration::from_millis(500);
    const PID_SCAN_RUNNING: Duration = Duration::from_secs(2);
    /// How often to re-read the socket tables while the process runs.
    const PORT_SCAN: Duration = Duration::from_millis(200);

    pub fn new(names: Vec<String>) -> Self {
        Self {
            names,
            pids: Vec::new(),
            ports: PortSet::default(),
            last_pid_scan: None,
            last_port_scan: None,
        }
    }

    pub fn pids(&self) -> &[u32] {
        &self.pids
    }

    pub fn ports(&self) -> &PortSet {
        &self.ports
    }

    pub fn is_running(&self) -> bool {
        !self.pids.is_empty()
    }

    pub fn matches(&self, transport: Transport, local_port: u16) -> bool {
        self.ports.contains(transport, local_port)
    }

    /// Re-scan processes and sockets if their intervals have elapsed.
    /// Scan failures keep the previous view rather than dropping traffic.
    pub fn refresh_if_due(&mut self) -> Refresh {
        let now = Instant::now();
        let mut refresh = Refresh::default();

        let pid_interval = if self.pids.is_empty() {
            Self::PID_SCAN_IDLE
        } else {
            Self::PID_SCAN_RUNNING
        };
        if self.last_pid_scan.is_none_or(|at| now - at >= pid_interval) {
            self.last_pid_scan = Some(now);
            if let Ok(mut pids) = pids_by_name(&self.names) {
                pids.sort_unstable();
                if pids != self.pids {
                    self.pids = pids;
                    refresh.pids_changed = true;
                    self.last_port_scan = None;
                }
            }
        }

        if self.pids.is_empty() {
            if !self.ports.is_empty() {
                self.ports = PortSet::default();
            }
            return refresh;
        }

        if self
            .last_port_scan
            .is_none_or(|at| now - at >= Self::PORT_SCAN)
        {
            self.last_port_scan = Some(now);
            if let Ok(ports) = ports_for_pids(&self.pids) {
                refresh.ports_added = ports.udp.iter().any(|p| !self.ports.udp.contains(p))
                    || ports.tcp.iter().any(|p| !self.ports.tcp.contains(p));
                self.ports = ports;
            }
        }
        refresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;

    #[test]
    fn finds_ports_owned_by_this_process() {
        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let ports = ports_for_pids(&[std::process::id()]).unwrap();
        assert!(ports.contains(Transport::Udp, port));
        assert!(!ports_for_pids(&[]).unwrap().contains(Transport::Udp, port));
    }

    #[test]
    fn finds_this_process_by_name() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().to_uppercase();
        let pids = pids_by_name(&[name]).unwrap();
        assert!(pids.contains(&std::process::id()));
    }

    #[test]
    fn filter_tracks_a_running_process() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = socket.local_addr().unwrap().port();

        let mut filter = ProcessFilter::new(vec![name]);
        let refresh = filter.refresh_if_due();
        assert!(refresh.pids_changed);
        assert!(refresh.ports_added);
        assert!(filter.is_running());
        assert!(filter.matches(Transport::Udp, port));
        assert!(!filter.matches(Transport::Tcp, port));
    }
}

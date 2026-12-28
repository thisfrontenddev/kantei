//! Read-only checks that answer "is this machine ready to capture?".

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    /// Live capture is implemented for this operating system.
    pub supported: bool,
    /// The process has administrator rights (needed to capture).
    pub elevated: bool,
    /// Address of the interface a capture would listen on.
    pub local_ip: Option<String>,
    pub local_ip_error: Option<String>,
    /// Executable names being watched.
    pub process_names: Vec<String>,
    /// Running game client processes.
    pub game_pids: Vec<u32>,
    /// Local ports the game currently has open.
    pub game_udp_ports: Vec<u16>,
    pub game_tcp_ports: Vec<u16>,
}

/// Inspect the machine. Never fails; problems are reported in the result.
#[cfg(windows)]
pub fn diagnose(process_names: &[String]) -> Diagnostics {
    use nte_capture::{live, process};

    let (local_ip, local_ip_error) = match live::default_local_ipv4() {
        Ok(ip) => (Some(ip.to_string()), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let game_pids = process::pids_by_name(process_names).unwrap_or_default();
    let ports = process::ports_for_pids(&game_pids).unwrap_or_default();
    let mut game_udp_ports: Vec<u16> = ports.udp.into_iter().collect();
    let mut game_tcp_ports: Vec<u16> = ports.tcp.into_iter().collect();
    game_udp_ports.sort_unstable();
    game_tcp_ports.sort_unstable();

    Diagnostics {
        supported: true,
        elevated: live::is_elevated(),
        local_ip,
        local_ip_error,
        process_names: process_names.to_vec(),
        game_pids,
        game_udp_ports,
        game_tcp_ports,
    }
}

/// Inspect the machine (live capture is not available on this platform).
#[cfg(not(windows))]
pub fn diagnose(process_names: &[String]) -> Diagnostics {
    Diagnostics {
        supported: false,
        elevated: false,
        local_ip: None,
        local_ip_error: None,
        process_names: process_names.to_vec(),
        game_pids: Vec::new(),
        game_udp_ports: Vec::new(),
        game_tcp_ports: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_without_failing() {
        let names = vec!["definitely-not-running.exe".to_owned()];
        let report = diagnose(&names);
        assert_eq!(report.process_names, names);
        assert!(report.game_pids.is_empty());
        assert!(report.game_udp_ports.is_empty());
        assert_eq!(report.elevated, crate::is_elevated());
    }
}

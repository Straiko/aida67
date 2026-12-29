//! Linux `/proc` helper to resolve the process name owning a local TCP client socket.
//!
//! Enables per-app bypass on Linux local SOCKS5/HTTP proxy connections without requiring eBPF/root.

use std::net::SocketAddr;

/// Returns the owning executable/process name (`comm`) for a loopback TCP client socket on Linux.
#[cfg(target_os = "linux")]
pub fn lookup_process_name(peer: SocketAddr) -> Option<String> {
    let ip = match peer {
        SocketAddr::V4(v4) if v4.ip().is_loopback() => *v4.ip(),
        _ => return None,
    };
    let port_hex = format!("{:04X}", peer.port());
    let octets = ip.octets();
    // `/proc/net/tcp` formats IPv4 addresses in little-endian hex.
    let addr_hex = format!("{:02X}{:02X}{:02X}{:02X}:{port_hex}", octets[3], octets[2], octets[1], octets[0]);

    let tcp_table = std::fs::read_to_string("/proc/net/tcp").ok()?;
    let mut target_inode: Option<&str> = None;
    for line in tcp_table.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 10 && cols[1] == addr_hex {
            target_inode = Some(cols[9]);
            break;
        }
    }
    let inode = target_inode?;
    let needle = format!("socket:[{inode}]");

    let proc_dir = std::fs::read_dir("/proc").ok()?;
    for entry in proc_dir.flatten() {
        let file_name = entry.file_name();
        let pid = file_name.to_string_lossy();
        if !pid.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let fd_dir = entry.path().join("fd");
        let Ok(fds) = std::fs::read_dir(fd_dir) else {
            continue;
        };
        for fd in fds.flatten() {
            if let Ok(link) = std::fs::read_link(fd.path()) {
                if link.to_string_lossy() == needle {
                    let comm_path = entry.path().join("comm");
                    if let Ok(comm) = std::fs::read_to_string(comm_path) {
                        let clean = comm.trim().to_string();
                        if !clean.is_empty() {
                            return Some(clean);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Non-Linux fallback returning `None`.
#[cfg(not(target_os = "linux"))]
pub fn lookup_process_name(_peer: SocketAddr) -> Option<String> {
    None
}

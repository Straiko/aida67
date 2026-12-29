//! TUN packet bridge for Android `VpnService` and Linux TUN file descriptors.
//!
//! Handles IPv4 DNS (UDP port 53) forwarding with synthesized response checksums
//! and tracks live tunnel packet/byte telemetry while the local SOCKS5/HTTP engine runs.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::telemetry::Telemetry;

/// Optional platform hook invoked before forwarding DNS/sockets to avoid VPN routing loops.
pub type ProtectSocketFn = fn(i32) -> bool;

/// Computes the standard RFC 1071 IPv4/UDP ones'-complement checksum.
pub fn internet_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(2);
    for chunk in &mut chunks {
        sum = sum.wrapping_add(u16::from_be_bytes([chunk[0], chunk[1]]) as u32);
    }
    if let Some(&rem) = chunks.remainder().first() {
        sum = sum.wrapping_add((rem as u32) << 8);
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Builds a valid IPv4 + UDP reply packet swapping source/destination addresses and ports.
pub fn build_ipv4_udp_reply(
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    payload: &[u8],
) -> Vec<u8> {
    let ip_hdr_len = 20usize;
    let udp_len = 8 + payload.len();
    let total_len = ip_hdr_len + udp_len;
    let mut pkt = vec![0u8; total_len];

    pkt[0] = 0x45; // IPv4, IHL=5 (20 bytes)
    pkt[2..4].copy_from_slice(&(total_len as u16).to_be_bytes());
    pkt[8] = 64; // TTL
    pkt[9] = 17; // UDP
    pkt[12..16].copy_from_slice(&src_ip.octets());
    pkt[16..20].copy_from_slice(&dst_ip.octets());
    let ip_csum = internet_checksum(&pkt[..ip_hdr_len]);
    pkt[10..12].copy_from_slice(&ip_csum.to_be_bytes());

    pkt[20..22].copy_from_slice(&src_port.to_be_bytes());
    pkt[22..24].copy_from_slice(&dst_port.to_be_bytes());
    pkt[24..26].copy_from_slice(&(udp_len as u16).to_be_bytes());
    // UDP checksum 0 is valid in IPv4.
    pkt[26..28].copy_from_slice(&[0, 0]);
    pkt[28..].copy_from_slice(payload);

    pkt
}

/// Spawns a blocking TUN read loop that forwards IPv4 DNS UDP/53 queries and tracks bytes.
#[cfg(unix)]
pub async fn run_tun_loop(
    tun_fd: i32,
    dns_upstream: SocketAddrV4,
    protect_fn: Option<ProtectSocketFn>,
    telemetry: Telemetry,
    cancel: CancellationToken,
) {
    use std::io::{Read, Write};
    use std::os::unix::io::FromRawFd;

    telemetry.info(format!("TUN-мост запущен (fd={tun_fd}, dns={dns_upstream})"));

    // Duplicate the FD so Android VpnService retains ownership of its ParcelFileDescriptor.
    let dup_fd = unsafe { libc::dup(tun_fd) };
    if dup_fd < 0 {
        telemetry.error("Не удалось дублировать TUN fd");
        return;
    }

    let mut file = unsafe { std::fs::File::from_raw_fd(dup_fd) };
    let (pkt_tx, mut pkt_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(128);
    let cancel_reader = cancel.clone();
    let telem_reader = telemetry.clone();

    let reader_task = tokio::task::spawn_blocking(move || {
        let mut buf = vec![0u8; 4096];
        loop {
            if cancel_reader.is_cancelled() {
                break;
            }
            // Poll with short timeout so shutdown cancels promptly.
            let mut pfd = libc::pollfd {
                fd: dup_fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let pr = unsafe { libc::poll(&mut pfd, 1, 200) };
            if pr <= 0 {
                continue;
            }
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    telem_reader.add_tx(n as u64);
                    let packet = buf[..n].to_vec();
                    if pkt_tx.blocking_send(packet).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });

    // Separate write FD duplicate so DNS replies never contend with blocking reads.
    let write_fd = unsafe { libc::dup(tun_fd) };
    let mut writer_opt = if write_fd >= 0 {
        Some(unsafe { std::fs::File::from_raw_fd(write_fd) })
    } else {
        None
    };

    while !cancel.is_cancelled() {
        let Some(packet) = tokio::select! (
            _ = cancel.cancelled() => None,
            p = pkt_rx.recv() => p,
        ) else {
            break;
        };

        if let Some((src_ip, dst_ip, src_port, dst_port, dns_query)) = parse_ipv4_udp(&packet) {
            if dst_port == 53 {
                if let Some(reply_payload) = forward_dns(dns_upstream, dns_query, protect_fn).await {
                    let reply_pkt = build_ipv4_udp_reply(dst_ip, src_ip, dst_port, src_port, &reply_payload);
                    telemetry.add_rx(reply_pkt.len() as u64);
                    if let Some(writer) = writer_opt.as_mut() {
                        let _ = writer.write_all(&reply_pkt);
                    }
                }
            }
        }
    }

    let _ = reader_task.await;
    telemetry.info("TUN-мост остановлен");
}

/// Non-Unix stub for platforms without POSIX TUN file descriptors.
#[cfg(not(unix))]
pub async fn run_tun_loop(
    _tun_fd: i32,
    _dns_upstream: SocketAddrV4,
    _protect_fn: Option<ProtectSocketFn>,
    telemetry: Telemetry,
    cancel: CancellationToken,
) {
    telemetry.warn("TUN-мост не поддерживается на этой платформе");
    cancel.cancelled().await;
}

fn parse_ipv4_udp(packet: &[u8]) -> Option<(Ipv4Addr, Ipv4Addr, u16, u16, &[u8])> {
    if packet.len() < 28 {
        return None;
    }
    let version = packet[0] >> 4;
    let ihl = ((packet[0] & 0x0F) as usize) * 4;
    if version != 4 || ihl < 20 || packet.len() < ihl + 8 || packet[9] != 17 {
        return None;
    }
    let src_ip = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
    let dst_ip = Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]);
    let src_port = u16::from_be_bytes([packet[ihl], packet[ihl + 1]]);
    let dst_port = u16::from_be_bytes([packet[ihl + 2], packet[ihl + 3]]);
    let udp_len = u16::from_be_bytes([packet[ihl + 4], packet[ihl + 5]]) as usize;
    if udp_len < 8 || packet.len() < ihl + udp_len {
        return None;
    }
    let payload = &packet[ihl + 8..ihl + udp_len];
    Some((src_ip, dst_ip, src_port, dst_port, payload))
}

async fn forward_dns(
    upstream: SocketAddrV4,
    query: &[u8],
    protect_fn: Option<ProtectSocketFn>,
) -> Option<Vec<u8>> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    #[cfg(unix)]
    if let Some(protect) = protect_fn {
        use std::os::unix::io::AsRawFd;
        let _ = protect(sock.as_raw_fd());
    }
    #[cfg(not(unix))]
    let _ = protect_fn;

    sock.send_to(query, upstream).await.ok()?;
    let mut buf = vec![0u8; 4096];
    let (n, _) = timeout(Duration::from_secs(3), sock.recv_from(&mut buf))
        .await
        .ok()?
        .ok()?;
    buf.truncate(n);
    Some(buf)
}

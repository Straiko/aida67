//! Adapter for external `sing-box` and `xray` engines (full VLESS+REALITY, XHTTP, Hysteria2, VMess).

use std::path::{Path, PathBuf};
use std::process::Stdio;

use aida67_core::{BypassConfig, Protocol, RoutingMode, Security, ServerProfile, Transport};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

use crate::error::EngineError;
use crate::telemetry::Telemetry;

/// External proxy binary kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalBackendKind {
    /// `sing-box` 1.10+
    SingBox,
    /// `xray-core`
    Xray,
}

impl ExternalBackendKind {
    /// Canonical executable name.
    pub fn binary_name(self) -> &'static str {
        #[cfg(windows)]
        {
            match self {
                Self::SingBox => "sing-box.exe",
                Self::Xray => "xray.exe",
            }
        }
        #[cfg(not(windows))]
        {
            match self {
                Self::SingBox => "sing-box",
                Self::Xray => "xray",
            }
        }
    }
}

/// Locates `sing-box` or `xray` next to the current executable, in Android `nativeLibraryDir`,
/// `~/.local/share/aida67/bin/`, or system `PATH`.
pub fn find_external_binary(kind: ExternalBackendKind) -> Option<PathBuf> {
    let bin = kind.binary_name();
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let sibling = exe_dir.join(bin);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    #[cfg(windows)]
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let local_candidate = PathBuf::from(local_app_data)
            .join("aida67")
            .join("bin")
            .join(bin);
        if local_candidate.is_file() {
            return Some(local_candidate);
        }
    }
    if let Ok(lib_dir) = std::env::var("AIDA67_NATIVE_LIB_DIR") {
        let dir = PathBuf::from(lib_dir);
        let so_name = match kind {
            ExternalBackendKind::SingBox => "libsingbox.so",
            ExternalBackendKind::Xray => "libxray.so",
        };
        let so_candidate = dir.join(so_name);
        if so_candidate.is_file() {
            return Some(so_candidate);
        }
        let plain_candidate = dir.join(bin);
        if plain_candidate.is_file() {
            return Some(plain_candidate);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_candidate = PathBuf::from(home).join(".local/share/aida67/bin").join(bin);
        if local_candidate.is_file() {
            return Some(local_candidate);
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Returns true if `iface` looks like a virtual VPN/container interface rather than a physical NIC.
fn is_virtual_interface(iface: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "tun", "tap", "wg", "utun", "happ", "aida67", "xray", "sing", "docker", "br-", "lxc",
        "veth", "virbr", "tailscale", "zt", "ppp", "lo",
    ];
    let lower = iface.to_ascii_lowercase();
    PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Parses `ip route show default` and returns the first physical default network interface (e.g. `wlo1`).
pub fn detect_physical_default_interface() -> Option<String> {
    let out = std::process::Command::new("ip")
        .args(["route", "show", "default"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let mut tokens = line.split_whitespace();
        while let Some(tok) = tokens.next() {
            if tok == "dev" {
                if let Some(iface) = tokens.next() {
                    if !is_virtual_interface(iface) {
                        return Some(iface.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Detects an active conflicting VPN TUN default route (such as `happ-xray`), excluding `aida67-tun`.
pub fn detect_conflicting_vpn_interface() -> Option<String> {
    let out = std::process::Command::new("ip")
        .args(["route", "show", "default"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let mut tokens = line.split_whitespace();
        while let Some(tok) = tokens.next() {
            if tok == "dev" {
                if let Some(iface) = tokens.next() {
                    let lower = iface.to_ascii_lowercase();
                    if lower.starts_with("aida67") {
                        continue;
                    }
                    if lower.starts_with("happ")
                        || lower.starts_with("tun")
                        || lower.starts_with("utun")
                        || lower.starts_with("wg")
                        || lower.starts_with("xray")
                        || lower.starts_with("sing")
                    {
                        return Some(iface.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Checks whether `binary` can create a Linux TUN interface without prompting for root (`CAP_NET_ADMIN`).
pub fn has_tun_capability(binary: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = std::process::Command::new("id").arg("-u").output() {
            if String::from_utf8_lossy(&out.stdout).trim() == "0" {
                return true;
            }
        }
        for cmd in ["/usr/sbin/getcap", "getcap"] {
            if let Ok(out) = std::process::Command::new(cmd).arg(binary).output() {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if text.contains("cap_net_admin") {
                        return true;
                    }
                }
            }
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = binary;
        false
    }
}

/// Requests `CAP_NET_ADMIN` once via graphical `pkexec setcap` so `sing-box` can open `aida67-tun` silently.
pub fn grant_tun_capability_pkexec(binary: &Path) -> Result<(), EngineError> {
    #[cfg(target_os = "linux")]
    {
        if has_tun_capability(binary) {
            return Ok(());
        }
        let setcap_bin = if Path::new("/usr/sbin/setcap").is_file() {
            "/usr/sbin/setcap"
        } else {
            "setcap"
        };
        let status = std::process::Command::new("pkexec")
            .arg(setcap_bin)
            .arg("cap_net_admin,cap_net_bind_service,cap_net_raw=+ep")
            .arg(binary)
            .status()
            .map_err(|e| EngineError::External(format!("Не удалось запустить pkexec: {e}")))?;

        if !status.success() {
            return Err(EngineError::External(
                "Выдача прав TUN отменена (или неверный пароль)".to_string(),
            ));
        }
        if !has_tun_capability(binary) {
            return Err(EngineError::External(
                "Права cap_net_admin не применились к sing-box".to_string(),
            ));
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = binary;
        Err(EngineError::Unsupported(
            "Linux TUN недоступен на этой платформе".to_string(),
        ))
    }
}

/// Generates a `sing-box` 1.12+ JSON configuration with full smart RU bypass, optional system TUN, and DNS routing.
pub fn generate_singbox_config(
    profile: &ServerProfile,
    routing_mode: RoutingMode,
    bypass: &BypassConfig,
    socks_port: u16,
    http_port: u16,
    tun_enabled: bool,
) -> Result<Value, EngineError> {
    generate_singbox_config_with_api(
        profile,
        routing_mode,
        bypass,
        socks_port,
        http_port,
        tun_enabled,
        None,
    )
}

/// Generates a `sing-box` 1.12+ JSON configuration with optional local Clash API controller for live telemetry & instant URL-test probing.
pub fn generate_singbox_config_with_api(
    profile: &ServerProfile,
    routing_mode: RoutingMode,
    bypass: &BypassConfig,
    socks_port: u16,
    http_port: u16,
    tun_enabled: bool,
    clash_api_port: Option<u16>,
) -> Result<Value, EngineError> {
    let mut outbounds: Vec<Value> = Vec::new();
    if profile.balancer_nodes.is_empty() {
        outbounds.push(build_singbox_outbound(profile, "proxy")?);
    } else {
        let mut tags = Vec::with_capacity(profile.balancer_nodes.len() + 1);
        let primary_tag = "node-0".to_string();
        outbounds.push(build_singbox_outbound(profile, &primary_tag)?);
        tags.push(primary_tag);
        for (idx, node) in profile.balancer_nodes.iter().enumerate() {
            let tag = format!("node-{}", idx + 1);
            outbounds.push(build_singbox_outbound(node, &tag)?);
            tags.push(tag);
        }
        // Sticky urltest policy: startup gstatic_204 probe selects the fastest healthy node before
        // traffic starts; 5m interval + 150ms tolerance prevent mid-video flapping, and
        // interrupt_exist_connections=true ensures YouTube keep-alive and googlevideo.com chunk
        // requests never split across two different exit IPs when a node genuinely fails.
        outbounds.push(json!({
            "type": "urltest",
            "tag": "proxy",
            "outbounds": tags,
            "url": "https://www.gstatic.com/generate_204",
            "interval": "5m",
            "tolerance": 150,
            "idle_timeout": "30m",
            "interrupt_exist_connections": true
        }));
    }
    outbounds.push(json!({ "type": "direct", "tag": "direct" }));

    let mut inbounds: Vec<Value> = vec![
        json!({
            "type": "socks",
            "tag": "socks-in",
            "listen": "127.0.0.1",
            "listen_port": socks_port
        }),
        json!({
            "type": "http",
            "tag": "http-in",
            "listen": "127.0.0.1",
            "listen_port": http_port
        }),
    ];
    if tun_enabled {
        // Use standard 1500 MTU to prevent oversized UDP/QUIC datagram drops over VLESS-TCP,
        // `mixed` stack (native kernel TCP throughput + gVisor UDP NAT stability), and
        // `dns_mode: "disabled"` so unprivileged cap_net_admin sing-box never spawns `resolvectl`
        // (which triggers 4-5 PolicyKit password dialogs on systemd-resolved desktops); DNS is
        // already intercepted at packet level via `hijack-dns` in `route.rules`.
        inbounds.push(json!({
            "type": "tun",
            "tag": "tun-in",
            "interface_name": "aida67-tun",
            "address": ["172.20.0.1/30"],
            "mtu": 1500,
            "dns_mode": "disabled",
            "auto_route": true,
            "strict_route": true,
            "stack": "mixed"
        }));
    }

    let mut rules: Vec<Value> = vec![json!({ "action": "sniff", "timeout": "150ms" })];
    // On Android, hev-socks5-tunnel forwards UDP/TCP port 53 into sing-box's mixed inbound,
    // so hijacking DNS routes RU bypass domains via Yandex DNS and everything else via DoH.
    if tun_enabled || cfg!(target_os = "android") {
        rules.push(json!({ "protocol": "dns", "action": "hijack-dns" }));
    }
    rules.push(json!({ "ip_is_private": true, "action": "route", "outbound": "direct" }));

    let bypass_domains = if matches!(routing_mode, RoutingMode::SmartBypass) {
        bypass.active_domains()
    } else {
        Vec::new()
    };

    if matches!(routing_mode, RoutingMode::Direct) {
        rules.push(json!({ "action": "route", "outbound": "direct" }));
    } else {
        // Android per-app exclusion is enforced natively via VpnService.Builder.addDisallowedApplication.
        #[cfg(not(target_os = "android"))]
        if !bypass.excluded_linux_apps.is_empty() {
            let procs: Vec<&str> = bypass.excluded_linux_apps.iter().map(String::as_str).collect();
            rules.push(json!({ "process_name": procs, "action": "route", "outbound": "direct" }));
        }
        if matches!(routing_mode, RoutingMode::SmartBypass) {
            if !bypass_domains.is_empty() {
                rules.push(json!({
                    "domain_suffix": bypass_domains,
                    "action": "route",
                    "outbound": "direct"
                }));
            }
            if !bypass.custom_bypass_cidrs.is_empty() {
                rules.push(json!({
                    "ip_cidr": bypass.custom_bypass_cidrs,
                    "action": "route",
                    "outbound": "direct"
                }));
            }
        }
        // Reject proxied QUIC (UDP:443) after direct-bypass rules so Russian/LAN sites keep
        // native HTTP/3 while YouTube/video CDNs immediately fall back from stalled UDP-over-TCP
        // to full-speed HTTP/2 over TCP.
        rules.push(json!({
            "network": "udp",
            "port": 443,
            "action": "reject"
        }));
    }

    let final_outbound = if matches!(routing_mode, RoutingMode::Direct) {
        "direct"
    } else {
        "proxy"
    };

    // Pin to the physical NIC on Linux desktop so outbound sockets never loop;
    // on Android 11+, SELinux restricts NETLINK_ROUTE and VpnService excludes our app UID directly.
    #[cfg_attr(target_os = "android", allow(unused_mut))]
    let mut route_obj = json!({
        "rules": rules,
        "final": final_outbound,
        "default_domain_resolver": "local"
    });
    #[cfg(not(target_os = "android"))]
    {
        if let Some(phys_iface) = detect_physical_default_interface() {
            route_obj["default_interface"] = json!(phys_iface);
        } else {
            route_obj["auto_detect_interface"] = json!(true);
        }
    }

    // DNS configuration (sing-box 1.12+ typed DNS servers) so TUN & domain resolution never leak or hang.
    let mut dns_rules: Vec<Value> = Vec::new();
    if !bypass_domains.is_empty() {
        dns_rules.push(json!({
            "domain_suffix": bypass_domains,
            "server": "local"
        }));
    }
    // Suppress HTTPS/SVCB/AAAA records for proxied domains so browsers immediately connect over
    // IPv4 HTTP/2 without wasting RTTs on unused IPv6 or QUIC (alpn=h3) negotiation.
    if !matches!(routing_mode, RoutingMode::Direct) {
        dns_rules.push(json!({
            "query_type": ["HTTPS", "SVCB", "AAAA"],
            "action": "predefined",
            "rcode": "NOERROR"
        }));
    }
    let dns_final = if matches!(routing_mode, RoutingMode::Direct) {
        "local"
    } else {
        "remote"
    };
    let dns_obj = json!({
        "servers": [
            {
                "tag": "remote",
                "type": "https",
                "server": "1.1.1.1",
                "detour": "proxy"
            },
            {
                "tag": "local",
                "type": "udp",
                "server": "77.88.8.8"
            }
        ],
        "rules": dns_rules,
        "final": dns_final,
        "strategy": "prefer_ipv4"
    });

    let mut root = json!({
        "log": { "level": "warn", "timestamp": true },
        "dns": dns_obj,
        "inbounds": inbounds,
        "outbounds": outbounds,
        "route": route_obj
    });
    if let Some(ctrl_port) = clash_api_port {
        root["experimental"] = json!({
            "clash_api": {
                "external_controller": format!("127.0.0.1:{ctrl_port}")
            }
        });
    }
    Ok(root)
}

fn build_singbox_outbound(profile: &ServerProfile, tag: &str) -> Result<Value, EngineError> {
    let tls_obj = build_singbox_tls(profile);
    let transport_obj = build_singbox_transport(profile);

    let mut out = match profile.protocol {
        Protocol::Vless => {
            let mut obj = json!({
                "type": "vless",
                "tag": tag,
                "server": profile.host,
                "server_port": profile.port,
                "uuid": profile.auth,
            });
            if let Some(flow) = &profile.flow {
                if !flow.is_empty() {
                    obj["flow"] = json!(flow);
                }
            }
            obj
        }
        Protocol::Vmess => json!({
            "type": "vmess",
            "tag": tag,
            "server": profile.host,
            "server_port": profile.port,
            "uuid": profile.auth,
            "security": profile.method.as_deref().unwrap_or("auto"),
        }),
        Protocol::Trojan => json!({
            "type": "trojan",
            "tag": tag,
            "server": profile.host,
            "server_port": profile.port,
            "password": profile.auth,
        }),
        Protocol::Shadowsocks => json!({
            "type": "shadowsocks",
            "tag": tag,
            "server": profile.host,
            "server_port": profile.port,
            "method": profile.method.as_deref().unwrap_or("aes-256-gcm"),
            "password": profile.auth,
        }),
        Protocol::Hysteria2 => {
            let mut obj = json!({
                "type": "hysteria2",
                "tag": tag,
                "server": profile.host,
                "server_port": profile.port,
                "password": profile.auth,
            });
            if let (Some(obfs), Some(obfs_pw)) = (&profile.method, &profile.pbk) {
                if !obfs.is_empty() && !obfs_pw.is_empty() {
                    obj["obfs"] = json!({ "type": obfs, "password": obfs_pw });
                }
            }
            obj
        }
        Protocol::Socks5 => {
            let mut obj = json!({
                "type": "socks",
                "tag": tag,
                "server": profile.host,
                "server_port": profile.port,
                "version": "5",
            });
            if let Some((u, p)) = profile.auth.split_once(':') {
                obj["username"] = json!(u);
                obj["password"] = json!(p);
            }
            obj
        }
    };

    if let Some(tls) = tls_obj {
        out["tls"] = tls;
    }
    if let Some(transport) = transport_obj {
        out["transport"] = transport;
    }
    Ok(out)
}

fn build_singbox_tls(profile: &ServerProfile) -> Option<Value> {
    if matches!(profile.security, Security::None) && profile.protocol != Protocol::Hysteria2 {
        return None;
    }
    let server_name = profile
        .sni
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(&profile.host);
    let mut tls = json!({
        "enabled": true,
        "server_name": server_name,
        "insecure": profile.allow_insecure,
    });
    if !profile.alpn.is_empty() {
        tls["alpn"] = json!(profile.alpn);
    }
    if let Some(fp) = &profile.fp {
        if !fp.is_empty() {
            tls["utls"] = json!({ "enabled": true, "fingerprint": fp });
        }
    }
    if matches!(profile.security, Security::Reality) {
        tls["reality"] = json!({
            "enabled": true,
            "public_key": profile.pbk.as_deref().unwrap_or(""),
            "short_id": profile.sid.as_deref().unwrap_or(""),
        });
    }
    Some(tls)
}

fn build_singbox_transport(profile: &ServerProfile) -> Option<Value> {
    match profile.transport {
        Transport::Tcp => None,
        Transport::Ws => {
            let mut t = json!({
                "type": "ws",
                "path": profile.path.as_deref().unwrap_or("/"),
            });
            if let Some(h) = &profile.host_header {
                if !h.is_empty() {
                    t["headers"] = json!({ "Host": h });
                }
            }
            Some(t)
        }
        Transport::Grpc => Some(json!({
            "type": "grpc",
            "service_name": profile.path.as_deref().unwrap_or(""),
        })),
        Transport::Xhttp => Some(json!({
            "type": "http",
            "path": profile.path.as_deref().unwrap_or("/"),
        })),
    }
}

/// Generates an `xray-core` JSON configuration with full smart RU bypass rules.
pub fn generate_xray_config(
    profile: &ServerProfile,
    routing_mode: RoutingMode,
    bypass: &BypassConfig,
    socks_port: u16,
    http_port: u16,
) -> Result<Value, EngineError> {
    let mut rules: Vec<Value> = vec![json!({
        "type": "field",
        "ip": ["geoip:private"],
        "outboundTag": "direct"
    })];

    if matches!(routing_mode, RoutingMode::SmartBypass) {
        let domains: Vec<String> = bypass
            .active_domains()
            .into_iter()
            .map(|d| format!("domain:{d}"))
            .collect();
        if !domains.is_empty() {
            rules.push(json!({
                "type": "field",
                "domain": domains,
                "outboundTag": "direct"
            }));
        }
        if !bypass.custom_bypass_cidrs.is_empty() {
            rules.push(json!({
                "type": "field",
                "ip": bypass.custom_bypass_cidrs,
                "outboundTag": "direct"
            }));
        }
    }

    let outbound_settings = match profile.protocol {
        Protocol::Vless => json!({
            "vnext": [{
                "address": profile.host,
                "port": profile.port,
                "users": [{
                    "id": profile.auth,
                    "encryption": profile.method.as_deref().unwrap_or("none"),
                    "flow": profile.flow.as_deref().unwrap_or(""),
                }]
            }]
        }),
        Protocol::Vmess => json!({
            "vnext": [{
                "address": profile.host,
                "port": profile.port,
                "users": [{
                    "id": profile.auth,
                    "security": profile.method.as_deref().unwrap_or("auto"),
                }]
            }]
        }),
        Protocol::Trojan => json!({
            "servers": [{
                "address": profile.host,
                "port": profile.port,
                "password": profile.auth,
            }]
        }),
        Protocol::Shadowsocks => json!({
            "servers": [{
                "address": profile.host,
                "port": profile.port,
                "method": profile.method.as_deref().unwrap_or("aes-256-gcm"),
                "password": profile.auth,
            }]
        }),
        Protocol::Socks5 => json!({
            "servers": [{
                "address": profile.host,
                "port": profile.port,
            }]
        }),
        Protocol::Hysteria2 => {
            return Err(EngineError::Unsupported(
                "Hysteria2 is supported via sing-box, not xray".to_string(),
            ));
        }
    };

    let security_str = match profile.security {
        Security::None => "none",
        Security::Tls => "tls",
        Security::Reality => "reality",
    };
    let network_str = match profile.transport {
        Transport::Tcp => "tcp",
        Transport::Ws => "ws",
        Transport::Grpc => "grpc",
        Transport::Xhttp => "xhttp",
    };
    let mut stream_settings = json!({
        "network": network_str,
        "security": security_str,
    });
    if matches!(profile.security, Security::Reality) {
        stream_settings["realitySettings"] = json!({
            "serverName": profile.sni.as_deref().unwrap_or(&profile.host),
            "fingerprint": profile.fp.as_deref().unwrap_or("chrome"),
            "publicKey": profile.pbk.as_deref().unwrap_or(""),
            "shortId": profile.sid.as_deref().unwrap_or(""),
        });
    } else if matches!(profile.security, Security::Tls) {
        stream_settings["tlsSettings"] = json!({
            "serverName": profile.sni.as_deref().unwrap_or(&profile.host),
            "allowInsecure": profile.allow_insecure,
            "fingerprint": profile.fp.as_deref().unwrap_or("chrome"),
        });
    }

    let first_tag = if matches!(routing_mode, RoutingMode::Direct) {
        "direct"
    } else {
        "proxy"
    };

    Ok(json!({
        "log": { "loglevel": "warning" },
        "inbounds": [
            { "listen": "127.0.0.1", "port": socks_port, "protocol": "socks", "settings": { "udp": true } },
            { "listen": "127.0.0.1", "port": http_port, "protocol": "http" }
        ],
        "outbounds": [
            {
                "tag": first_tag,
                "protocol": match profile.protocol {
                    Protocol::Vless => "vless",
                    Protocol::Vmess => "vmess",
                    Protocol::Trojan => "trojan",
                    Protocol::Shadowsocks => "shadowsocks",
                    Protocol::Socks5 => "socks",
                    Protocol::Hysteria2 => "freedom",
                },
                "settings": outbound_settings,
                "streamSettings": stream_settings
            },
            { "tag": "direct", "protocol": "freedom" },
            { "tag": "block", "protocol": "blackhole" }
        ],
        "routing": {
            "domainStrategy": "IPIfNonMatch",
            "rules": rules
        }
    }))
}

/// Strips ANSI CSI escape sequences (e.g. `\x1b[31m...\x1b[0m`) from subprocess log lines.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Spawns `sing-box` or `xray` with a generated JSON config and kills it cleanly on cancellation.
pub async fn spawn_external(
    kind: ExternalBackendKind,
    binary: &Path,
    config_json: &Value,
    telemetry: Telemetry,
    cancel: CancellationToken,
) -> Result<(), EngineError> {
    let cfg_path = std::env::temp_dir().join(format!("aida67-{}.json", uuid::Uuid::new_v4()));
    let content = serde_json::to_vec_pretty(config_json)?;
    tokio::fs::write(&cfg_path, content).await?;

    let mut cmd = Command::new(binary);
    match kind {
        ExternalBackendKind::SingBox => {
            cmd.arg("run").arg("-c").arg(&cfg_path);
        }
        ExternalBackendKind::Xray => {
            cmd.arg("run").arg("-config").arg(&cfg_path);
        }
    }
    // Ensure Tokio reaps the child if the owning task/future is dropped unexpectedly.
    cmd.kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        // Prevent sing-box.exe / xray.exe from popping up a black console window on Windows.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child: Child = cmd.spawn().map_err(|e| {
        EngineError::External(format!("failed to start {}: {e}", kind.binary_name()))
    })?;

    if let Some(stdout) = child.stdout.take() {
        let log_tel = telemetry.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let clean = strip_ansi(&line);
                if !clean.trim().is_empty() {
                    log_tel.info(clean);
                }
            }
        });
    }

    let last_err = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    if let Some(stderr) = child.stderr.take() {
        let log_tel = telemetry.clone();
        let err_buf = std::sync::Arc::clone(&last_err);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let clean = strip_ansi(&line);
                if !clean.trim().is_empty() {
                    if clean.contains("FATAL") || clean.contains("ERROR") || clean.contains("failed") || clean.contains("bind:") {
                        if let Ok(mut b) = err_buf.lock() {
                            b.clone_from(&clean);
                        }
                        log_tel.error(clean);
                    } else {
                        log_tel.info(clean);
                    }
                }
            }
        });
    }

    let exit_err: Option<EngineError> = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            None
        }
        status = child.wait() => {
            // Give stderr reader a brief moment to flush final FATAL line.
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            match status {
                Ok(st) if !st.success() => {
                    let detail = last_err
                        .lock()
                        .ok()
                        .map(|s| s.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("{} завершился с кодом {st}", kind.binary_name()));
                    telemetry.error(detail.clone());
                    Some(EngineError::External(detail))
                }
                Err(e) => Some(EngineError::External(format!("{} wait error: {e}", kind.binary_name()))),
                _ => None,
            }
        }
    };

    let _ = tokio::fs::remove_file(&cfg_path).await;
    if let Some(err) = exit_err {
        return Err(err);
    }
    Ok(())
}

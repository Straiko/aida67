//! High-level `AidaEngine` facade coordinating pure-Rust and external backends with graceful shutdown.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aida67_core::{ping_single_tcp, BypassConfig, EnginePreference, RoutingMode, ServerProfile};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{oneshot, Mutex};
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;

use crate::error::EngineError;
use crate::external::{
    find_external_binary, generate_singbox_config_with_api, generate_xray_config, spawn_external,
    ExternalBackendKind,
};
use crate::inbound::tun_bridge::{self, ProtectSocketFn};
use crate::inbound::{http, socks5, RouteContext};
use crate::telemetry::{LogEntry, Telemetry, TelemetrySnapshot};

/// Backend currently serving traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveBackend {
    /// Engine is stopped.
    Stopped,
    /// Built-in pure-Rust engine.
    NativeRust,
    /// External `sing-box` subprocess.
    SingBox,
    /// External `xray` subprocess.
    Xray,
}

impl ActiveBackend {
    /// Short human-readable backend label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::NativeRust => "pure-rust",
            Self::SingBox => "sing-box",
            Self::Xray => "xray",
        }
    }
}

/// Parameters required to start [`AidaEngine`].
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Target remote server profile.
    pub profile: ServerProfile,
    /// Routing mode (`SmartBypass`, `Global`, `Direct`).
    pub routing_mode: RoutingMode,
    /// Bypass categories, domains, CIDRs, and app exclusions.
    pub bypass: BypassConfig,
    /// Backend selection policy.
    pub preference: EnginePreference,
    /// Local SOCKS5 listen port (`0` picks an ephemeral port).
    pub socks_port: u16,
    /// Local HTTP CONNECT listen port (`0` picks an ephemeral port).
    pub http_port: u16,
    /// Enable Linux system-wide TUN inbound (`aida67-tun`) when using `sing-box`.
    pub tun_enabled: bool,
    /// Optional POSIX TUN file descriptor (used by Android `VpnService`).
    pub tun_fd: Option<i32>,
    /// Optional socket protection callback (Android `VpnService.protect`).
    pub protect_fn: Option<ProtectSocketFn>,
}

/// Returns `preferred` if bindable on `127.0.0.1`, otherwise picks a free ephemeral port.
fn resolve_free_port(preferred: u16, exclude: &[u16]) -> Result<u16, EngineError> {
    if preferred != 0 && !exclude.contains(&preferred) {
        if let Ok(listener) = std::net::TcpListener::bind(("127.0.0.1", preferred)) {
            let port = listener.local_addr()?.port();
            drop(listener);
            return Ok(port);
        }
    }
    for _ in 0..8 {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        drop(listener);
        if !exclude.contains(&port) {
            return Ok(port);
        }
    }
    Err(EngineError::External("Не удалось выделить свободный локальный порт".to_string()))
}

/// Pre-ranks multi-node balancer locations via a fast concurrent TCP race (350ms cap) so `node-0`
/// is always a responsive server on cold start before `sing-box` completes its HTTP 204 probe.
async fn pre_rank_balancer_nodes(profile: &ServerProfile) -> ServerProfile {
    if profile.balancer_nodes.is_empty() {
        return profile.clone();
    }
    let mut all_nodes = Vec::with_capacity(profile.balancer_nodes.len() + 1);
    all_nodes.push(profile.clone());
    all_nodes.extend(profile.balancer_nodes.iter().cloned());
    all_nodes[0].balancer_nodes.clear();

    let mut set = JoinSet::new();
    for (idx, node) in all_nodes.iter().enumerate() {
        let host = node.host.clone();
        let port = node.port;
        set.spawn(async move {
            let rtt = ping_single_tcp(&host, port, Duration::from_millis(350)).await;
            (idx, rtt)
        });
    }

    let mut scores = vec![None; all_nodes.len()];
    while let Some(Ok((idx, rtt))) = set.join_next().await {
        scores[idx] = rtt;
    }

    let mut indexed: Vec<(usize, ServerProfile)> = all_nodes.into_iter().enumerate().collect();
    indexed.sort_by_key(|(idx, _)| scores[*idx].unwrap_or(u32::MAX));

    let mut ordered: Vec<ServerProfile> = indexed.into_iter().map(|(_, p)| p).collect();
    let mut primary = ordered.remove(0);
    primary.name.clone_from(&profile.name);
    primary.subtitle.clone_from(&profile.subtitle);
    primary.country_code.clone_from(&profile.country_code);
    primary.id.clone_from(&profile.id);
    primary.subscription_id.clone_from(&profile.subscription_id);
    primary.balancer_nodes = ordered;
    primary
}

struct RunningState {
    backend: ActiveBackend,
    socks_addr: SocketAddr,
    http_addr: SocketAddr,
    cancel: CancellationToken,
    tasks: Vec<JoinHandle<()>>,
}

/// Thread-safe handle controlling the AIDA67 proxy engine lifecycle.
pub struct AidaEngine {
    telemetry: Telemetry,
    state: Mutex<Option<RunningState>>,
}

impl Default for AidaEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AidaEngine {
    /// Creates a new stopped engine instance.
    pub fn new() -> Self {
        Self {
            telemetry: Telemetry::new(),
            state: Mutex::new(None),
        }
    }

    /// Returns a cheap clone of the shared telemetry collector.
    pub fn telemetry(&self) -> Telemetry {
        self.telemetry.clone()
    }

    /// Returns a point-in-time telemetry snapshot.
    pub fn snapshot(&self) -> TelemetrySnapshot {
        self.telemetry.snapshot()
    }

    /// Returns all buffered logs.
    pub fn logs(&self) -> Vec<LogEntry> {
        self.telemetry.logs()
    }

    /// Resolves which backend should handle `profile` given `preference`.
    pub fn resolve_backend(
        profile: &ServerProfile,
        preference: EnginePreference,
    ) -> Result<ActiveBackend, EngineError> {
        match preference {
            EnginePreference::NativeRust => {
                if profile.supports_native_rust() {
                    Ok(ActiveBackend::NativeRust)
                } else {
                    Err(EngineError::Unsupported(format!(
                        "{} ({}/{}) не поддерживается Pure-Rust ядром — выберите «Авто» или установите sing-box/xray",
                        profile.protocol.label(),
                        profile.security.label(),
                        profile.transport.label()
                    )))
                }
            }
            EnginePreference::SingBox => {
                if find_external_binary(ExternalBackendKind::SingBox).is_some() {
                    Ok(ActiveBackend::SingBox)
                } else {
                    Err(EngineError::External("sing-box не найден в PATH или ~/.local/share/aida67/bin/".to_string()))
                }
            }
            EnginePreference::Xray => {
                if find_external_binary(ExternalBackendKind::Xray).is_some() {
                    Ok(ActiveBackend::Xray)
                } else {
                    Err(EngineError::External("xray не найден в PATH или ~/.local/share/aida67/bin/".to_string()))
                }
            }
            EnginePreference::Auto => {
                if profile.supports_native_rust() {
                    return Ok(ActiveBackend::NativeRust);
                }
                if find_external_binary(ExternalBackendKind::SingBox).is_some() {
                    return Ok(ActiveBackend::SingBox);
                }
                if find_external_binary(ExternalBackendKind::Xray).is_some() {
                    return Ok(ActiveBackend::Xray);
                }
                Err(EngineError::Unsupported(format!(
                    "Для {} ({}/{}) нужен sing-box или xray в PATH (либо ~/.local/share/aida67/bin/)",
                    profile.protocol.label(),
                    profile.security.label(),
                    profile.transport.label()
                )))
            }
        }
    }

    /// Starts the proxy engine and returns the bound local `(socks_addr, http_addr, backend)`.
    pub async fn start(
        &self,
        cfg: EngineConfig,
    ) -> Result<(SocketAddr, SocketAddr, ActiveBackend), EngineError> {
        let mut guard = self.state.lock().await;
        if guard.is_some() {
            return Err(EngineError::AlreadyRunning);
        }

        let backend = match cfg.routing_mode {
            // Direct mode always runs natively unless Linux TUN is explicitly requested with sing-box.
            RoutingMode::Direct if !cfg.tun_enabled => ActiveBackend::NativeRust,
            _ => {
                if cfg.tun_enabled && find_external_binary(ExternalBackendKind::SingBox).is_some() {
                    ActiveBackend::SingBox
                } else {
                    Self::resolve_backend(&cfg.profile, cfg.preference)?
                }
            }
        };

        let cancel = CancellationToken::new();
        let mut tasks = Vec::new();
        let (socks_addr, http_addr) = match backend {
            ActiveBackend::NativeRust => {
                let socks_port = resolve_free_port(cfg.socks_port, &[])?;
                let http_port = resolve_free_port(cfg.http_port, &[socks_port])?;
                let socks_listener =
                    TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], socks_port))).await?;
                let http_listener =
                    TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], http_port))).await?;
                let socks_addr = socks_listener.local_addr()?;
                let http_addr = http_listener.local_addr()?;

                let ctx = RouteContext {
                    profile: Arc::new(cfg.profile.clone()),
                    routing_mode: cfg.routing_mode,
                    bypass: Arc::new(cfg.bypass.clone()),
                    telemetry: self.telemetry.clone(),
                };

                let s_ctx = ctx.clone();
                let s_cancel = cancel.clone();
                let s_tel = self.telemetry.clone();
                tasks.push(tokio::spawn(async move {
                    if let Err(err) = socks5::serve(socks_listener, s_ctx, s_cancel).await {
                        s_tel.error(format!("SOCKS5 listener stopped: {err}"));
                    }
                }));

                let h_cancel = cancel.clone();
                let h_tel = self.telemetry.clone();
                tasks.push(tokio::spawn(async move {
                    if let Err(err) = http::serve(http_listener, ctx, h_cancel).await {
                        h_tel.error(format!("HTTP listener stopped: {err}"));
                    }
                }));

                (socks_addr, http_addr)
            }
            ActiveBackend::SingBox | ActiveBackend::Xray => {
                let kind = if backend == ActiveBackend::SingBox {
                    ExternalBackendKind::SingBox
                } else {
                    ExternalBackendKind::Xray
                };
                let binary = find_external_binary(kind).ok_or_else(|| {
                    EngineError::External(format!("{} binary disappeared", kind.binary_name()))
                })?;

                let socks_port = resolve_free_port(cfg.socks_port, &[])?;
                let http_port = resolve_free_port(cfg.http_port, &[socks_port])?;
                let ctrl_port = if kind == ExternalBackendKind::SingBox {
                    Some(resolve_free_port(0, &[socks_port, http_port])?)
                } else {
                    None
                };
                if socks_port != cfg.socks_port || http_port != cfg.http_port {
                    self.telemetry.warn(format!(
                        "Порты {}/{} заняты другим приложением — выбраны свободные {}/{}",
                        cfg.socks_port, cfg.http_port, socks_port, http_port
                    ));
                }

                let ranked_profile = if kind == ExternalBackendKind::SingBox {
                    pre_rank_balancer_nodes(&cfg.profile).await
                } else {
                    cfg.profile.clone()
                };

                let mut node_hosts: Vec<(String, String)> = Vec::new();
                if ranked_profile.balancer_nodes.is_empty() {
                    node_hosts.push(("proxy".to_string(), ranked_profile.host.clone()));
                } else {
                    node_hosts.push(("node-0".to_string(), ranked_profile.host.clone()));
                    for (idx, n) in ranked_profile.balancer_nodes.iter().enumerate() {
                        node_hosts.push((format!("node-{}", idx + 1), n.host.clone()));
                    }
                }
                let has_balancer = !ranked_profile.balancer_nodes.is_empty();

                let config_json = match kind {
                    ExternalBackendKind::SingBox => generate_singbox_config_with_api(
                        &ranked_profile,
                        cfg.routing_mode,
                        &cfg.bypass,
                        socks_port,
                        http_port,
                        cfg.tun_enabled,
                        ctrl_port,
                    )?,
                    ExternalBackendKind::Xray => generate_xray_config(
                        &ranked_profile,
                        cfg.routing_mode,
                        &cfg.bypass,
                        socks_port,
                        http_port,
                    )?,
                };

                let (first_exit_tx, mut exit_rx) = oneshot::channel::<Result<(), String>>();
                let ext_cancel = cancel.clone();
                let ext_tel = self.telemetry.clone();
                let handle = tokio::spawn(async move {
                    // Auto-heal supervisor: if sing-box crashes mid-session (e.g. Wi-Fi roam / suspend),
                    // respawn up to 3 consecutive times before giving up.
                    let mut first_tx = Some(first_exit_tx);
                    let mut consecutive_crashes = 0u8;
                    loop {
                        let started_at = Instant::now();
                        let res = spawn_external(
                            kind,
                            &binary,
                            &config_json,
                            ext_tel.clone(),
                            ext_cancel.clone(),
                        )
                        .await;

                        if let Some(tx) = first_tx.take() {
                            match &res {
                                Ok(()) => {
                                    let _ = tx.send(Ok(()));
                                }
                                Err(EngineError::External(msg)) => {
                                    let _ = tx.send(Err(msg.clone()));
                                }
                                Err(err) => {
                                    let _ = tx.send(Err(err.to_string()));
                                }
                            }
                        }

                        if ext_cancel.is_cancelled() {
                            break;
                        }

                        // Do not auto-loop if it died during initial startup (< 2s).
                        if started_at.elapsed() < Duration::from_secs(2) {
                            ext_tel.mark_stopped();
                            break;
                        }

                        if started_at.elapsed() >= Duration::from_secs(30) {
                            consecutive_crashes = 0;
                        }
                        consecutive_crashes += 1;
                        if consecutive_crashes > 3 {
                            ext_tel.error("Превышен лимит автоперезапусков ядра — соединение остановлено");
                            ext_tel.mark_stopped();
                            break;
                        }
                        ext_tel.warn(format!(
                            "Автовосстановление туннеля (попытка {consecutive_crashes}/3)…"
                        ));
                        tokio::select! {
                            _ = ext_cancel.cancelled() => break,
                            _ = tokio::time::sleep(Duration::from_millis(800)) => {}
                        }
                    }
                });
                tasks.push(handle);

                let s_addr = SocketAddr::from(([127, 0, 0, 1], socks_port));
                let h_addr = SocketAddr::from(([127, 0, 0, 1], http_port));

                // Condition-based readiness check: wait up to 3s for HTTP inbound to accept TCP OR fail fast on crash.
                let mut ready = false;
                for _ in 0..30 {
                    match exit_rx.try_recv() {
                        Ok(Err(err_msg)) => {
                            cancel.cancel();
                            for t in tasks {
                                let _ = t.await;
                            }
                            return Err(EngineError::External(err_msg));
                        }
                        Ok(Ok(())) => {
                            cancel.cancel();
                            for t in tasks {
                                let _ = t.await;
                            }
                            return Err(EngineError::External(format!(
                                "{} завершился сразу после запуска",
                                kind.binary_name()
                            )));
                        }
                        Err(oneshot::error::TryRecvError::Closed) => {
                            cancel.cancel();
                            for t in tasks {
                                let _ = t.await;
                            }
                            return Err(EngineError::External(format!(
                                "{} аварийно завершился при запуске",
                                kind.binary_name()
                            )));
                        }
                        Err(oneshot::error::TryRecvError::Empty) => {}
                    }
                    if TcpStream::connect(h_addr).await.is_ok() {
                        ready = true;
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }

                if !ready {
                    cancel.cancel();
                    for t in tasks {
                        let _ = t.await;
                    }
                    return Err(EngineError::External(format!(
                        "{} не открыл локальный порт {} за 3 сек (проверьте журнал)",
                        kind.binary_name(),
                        http_port
                    )));
                }

                if let Some(api_port) = ctrl_port {
                    // For multi-node urltest groups, complete an initial real HTTP 204 probe
                    // BEFORE declaring the tunnel ready so browser keep-alive tabs (e.g. YouTube)
                    // open on the fastest healthy node from millisecond 0 instead of node-0.
                    if has_balancer {
                        let delay_path = "/group/proxy/delay?url=https%3A%2F%2Fwww.gstatic.com%2Fgenerate_204&timeout=1800";
                        let _ = tokio::time::timeout(
                            Duration::from_millis(2400),
                            clash_api_get_json(api_port, delay_path),
                        )
                        .await;
                    }
                    let mon_tel = self.telemetry.clone();
                    let mon_cancel = cancel.clone();
                    tasks.push(tokio::spawn(async move {
                        run_singbox_clash_monitor(
                            api_port,
                            has_balancer,
                            node_hosts,
                            mon_tel,
                            mon_cancel,
                        )
                        .await;
                    }));
                }

                (s_addr, h_addr)
            }
            ActiveBackend::Stopped => unreachable!("resolve_backend never returns Stopped"),
        };

        if let Some(tun_fd) = cfg.tun_fd {
            let t_cancel = cancel.clone();
            let t_tel = self.telemetry.clone();
            let dns = SocketAddrV4::new(Ipv4Addr::new(1, 1, 1, 1), 53);
            let protect = cfg.protect_fn;
            tasks.push(tokio::spawn(async move {
                tun_bridge::run_tun_loop(tun_fd, dns, protect, t_tel, t_cancel).await;
            }));
        }

        self.telemetry.mark_started(backend.label());
        self.telemetry.info(format!(
            "SOCKS5 {socks_addr} | HTTP {http_addr} | Сервер: {} ({})",
            cfg.profile.name,
            cfg.routing_mode.label_ru()
        ));

        *guard = Some(RunningState {
            backend,
            socks_addr,
            http_addr,
            cancel,
            tasks,
        });

        Ok((socks_addr, http_addr, backend))
    }

    /// Stops all listeners, subprocesses, and TUN loops cleanly.
    pub async fn stop(&self) {
        let taken = {
            let mut guard = self.state.lock().await;
            guard.take()
        };
        let Some(state) = taken else {
            return;
        };
        state.cancel.cancel();
        for task in state.tasks {
            let _ = task.await;
        }
        self.telemetry.mark_stopped();
    }

    /// Returns active local endpoints if running.
    pub async fn endpoints(&self) -> Option<(SocketAddr, SocketAddr, ActiveBackend)> {
        let guard = self.state.lock().await;
        guard
            .as_ref()
            .map(|s| (s.socks_addr, s.http_addr, s.backend))
    }
}

/// Performs a lightweight localhost HTTP/1.1 GET against `sing-box`'s Clash controller and parses JSON body.
async fn clash_api_get_json(port: u16, path: &str) -> Option<Value> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(addr))
        .await
        .ok()?
        .ok()?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.ok()?;
    let mut buf = Vec::with_capacity(4096);
    tokio::time::timeout(Duration::from_secs(4), stream.read_to_end(&mut buf))
        .await
        .ok()?
        .ok()?;
    let text = String::from_utf8_lossy(&buf);
    let (_, body) = text.split_once("\r\n\r\n")?;
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    serde_json::from_str(&body[start..=end]).ok()
}

/// Streams real-time byte counters (`/traffic`) and polls active node HTTP 204 health.
async fn run_singbox_clash_monitor(
    port: u16,
    has_balancer: bool,
    node_hosts: Vec<(String, String)>,
    telemetry: Telemetry,
    cancel: CancellationToken,
) {
    let tel_probe = telemetry.clone();
    let hosts_map = node_hosts;
    let probe_cancel = cancel.clone();
    let health_fut = async move {
        if !has_balancer {
            let delay_path =
                "/proxies/proxy/delay?url=https%3A%2F%2Fwww.gstatic.com%2Fgenerate_204&timeout=2500";
            let _ = tokio::select! {
                _ = probe_cancel.cancelled() => return,
                res = clash_api_get_json(port, delay_path) => res,
            };
        }

        loop {
            let info_opt = tokio::select! {
                _ = probe_cancel.cancelled() => break,
                res = clash_api_get_json(port, "/proxies/proxy") => res,
            };
            if let Some(info) = info_opt {
                let selected_tag = info
                    .get("now")
                    .and_then(Value::as_str)
                    .unwrap_or("proxy");
                let host_label = hosts_map
                    .iter()
                    .find(|(t, _)| t == selected_tag)
                    .map(|(_, h)| h.clone());

                // Look up latest measured HTTP 204 delay for the active node.
                let detail = if selected_tag != "proxy" {
                    let proxy_path = format!("/proxies/{selected_tag}");
                    tokio::select! {
                        _ = probe_cancel.cancelled() => break,
                        res = clash_api_get_json(port, &proxy_path) => res,
                    }
                } else {
                    Some(info)
                };
                let rtt = detail
                    .as_ref()
                    .and_then(|d| d.get("history"))
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.last())
                    .and_then(|h| h.get("delay"))
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    .filter(|v| *v > 0);

                tel_probe.set_route_health(host_label, rtt);
            }

            tokio::select! {
                _ = probe_cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
        }
    };

    // Stream 1-second byte deltas from `/traffic` so UI speed & session traffic counters work for TUN & Proxy.
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let traffic_fut = async move {
        loop {
            if cancel.is_cancelled() {
                break;
            }
            if let Ok(Ok(mut stream)) =
                tokio::time::timeout(Duration::from_secs(2), TcpStream::connect(addr)).await
            {
                let req = format!("GET /traffic HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
                if stream.write_all(req.as_bytes()).await.is_ok() {
                    let mut lines = BufReader::new(stream).lines();
                    loop {
                        tokio::select! {
                            _ = cancel.cancelled() => return,
                            line_res = lines.next_line() => {
                                let Ok(Some(line)) = line_res else { break; };
                                let trimmed = line.trim();
                                if trimmed.starts_with('{') && trimmed.ends_with('}') {
                                    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                                        let up = val.get("up").and_then(Value::as_u64).unwrap_or(0);
                                        let down = val.get("down").and_then(Value::as_u64).unwrap_or(0);
                                        if down > 0 {
                                            telemetry.add_rx(down);
                                        }
                                        if up > 0 {
                                            telemetry.add_tx(up);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
    };

    tokio::join!(health_fut, traffic_fut);
}

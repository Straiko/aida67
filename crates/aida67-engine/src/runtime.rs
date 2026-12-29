//! High-level `AidaEngine` facade coordinating pure-Rust and external backends with graceful shutdown.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;

use aida67_core::{BypassConfig, EnginePreference, RoutingMode, ServerProfile};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::error::EngineError;
use crate::external::{
    find_external_binary, generate_singbox_config, generate_xray_config, spawn_external,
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
    /// Optional POSIX TUN file descriptor (used by Android `VpnService`).
    pub tun_fd: Option<i32>,
    /// Optional socket protection callback (Android `VpnService.protect`).
    pub protect_fn: Option<ProtectSocketFn>,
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
            // Direct mode always runs natively without requiring external binaries.
            RoutingMode::Direct => ActiveBackend::NativeRust,
            _ => Self::resolve_backend(&cfg.profile, cfg.preference)?,
        };

        let cancel = CancellationToken::new();
        let mut tasks = Vec::new();
        let (socks_addr, http_addr) = match backend {
            ActiveBackend::NativeRust => {
                let socks_listener =
                    TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], cfg.socks_port))).await?;
                let http_listener =
                    TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], cfg.http_port))).await?;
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
                let config_json = match kind {
                    ExternalBackendKind::SingBox => generate_singbox_config(
                        &cfg.profile,
                        cfg.routing_mode,
                        &cfg.bypass,
                        cfg.socks_port,
                        cfg.http_port,
                    )?,
                    ExternalBackendKind::Xray => generate_xray_config(
                        &cfg.profile,
                        cfg.routing_mode,
                        &cfg.bypass,
                        cfg.socks_port,
                        cfg.http_port,
                    )?,
                };

                let ext_cancel = cancel.clone();
                let ext_tel = self.telemetry.clone();
                tasks.push(tokio::spawn(async move {
                    if let Err(err) =
                        spawn_external(kind, &binary, &config_json, ext_tel.clone(), ext_cancel)
                            .await
                    {
                        ext_tel.error(format!("Внешнее ядро завершилось с ошибкой: {err}"));
                    }
                }));

                (
                    SocketAddr::from(([127, 0, 0, 1], cfg.socks_port)),
                    SocketAddr::from(([127, 0, 0, 1], cfg.http_port)),
                )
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

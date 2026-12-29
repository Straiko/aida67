//! Local inbound listeners (`socks5`, `http`), Linux process lookup, and TUN bridge.

pub mod http;
pub mod linux_proc;
pub mod socks5;
pub mod tun_bridge;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use aida67_core::{BypassConfig, BypassDecision, RoutingMode, ServerProfile};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::EngineError;
use crate::outbound::{dial_outbound, direct, BoxStream, TargetAddr};
use crate::telemetry::Telemetry;

/// Shared immutable routing context passed into every inbound connection task.
#[derive(Clone)]
pub struct RouteContext {
    /// Active remote server profile.
    pub profile: Arc<ServerProfile>,
    /// Routing mode (`SmartBypass`, `Global`, `Direct`).
    pub routing_mode: RoutingMode,
    /// Smart Russian bypass rules and excluded app lists.
    pub bypass: Arc<BypassConfig>,
    /// Shared telemetry and log ring buffer.
    pub telemetry: Telemetry,
}

impl RouteContext {
    /// Opens either a direct or proxied stream to `target` based on bypass rules and caller process.
    pub async fn connect_target(
        &self,
        peer_addr: SocketAddr,
        target: &TargetAddr,
    ) -> Result<(BoxStream, BypassDecision), EngineError> {
        let ip = target.host.parse::<IpAddr>().ok();
        let proc_name = linux_proc::lookup_process_name(peer_addr);
        let decision = self
            .bypass
            .should_bypass(self.routing_mode, &target.host, ip, proc_name.as_deref());

        let stream = match decision {
            BypassDecision::Direct(reason) => {
                self.telemetry.record_bypass();
                self.telemetry.info(format!(
                    "DIRECT [{reason}] {}{}",
                    target.to_host_port(),
                    proc_name
                        .as_deref()
                        .map(|n| format!(" ({n})"))
                        .unwrap_or_default()
                ));
                direct::connect(target, Duration::from_secs(10)).await?
            }
            BypassDecision::Proxy => {
                self.telemetry.record_proxy();
                dial_outbound(&self.profile, target).await?
            }
        };

        Ok((stream, decision))
    }
}

/// Copies bytes bidirectionally while counting uploaded (`tx`) and downloaded (`rx`) bytes.
pub async fn relay_bidirectional(
    inbound: &mut BoxStream,
    outbound: &mut BoxStream,
    telemetry: &Telemetry,
) -> Result<(u64, u64), EngineError> {
    let (mut in_r, mut in_w) = tokio::io::split(inbound);
    let (mut out_r, mut out_w) = tokio::io::split(outbound);

    let t_tx = telemetry.clone();
    let up = async move {
        let mut buf = vec![0u8; 16 * 1024];
        let mut total = 0u64;
        loop {
            let n = in_r.read(&mut buf).await?;
            if n == 0 {
                let _ = out_w.shutdown().await;
                break;
            }
            out_w.write_all(&buf[..n]).await?;
            total = total.saturating_add(n as u64);
            t_tx.add_tx(n as u64);
        }
        Ok::<u64, std::io::Error>(total)
    };

    let t_rx = telemetry.clone();
    let down = async move {
        let mut buf = vec![0u8; 16 * 1024];
        let mut total = 0u64;
        loop {
            let n = out_r.read(&mut buf).await?;
            if n == 0 {
                let _ = in_w.shutdown().await;
                break;
            }
            in_w.write_all(&buf[..n]).await?;
            total = total.saturating_add(n as u64);
            t_rx.add_rx(n as u64);
        }
        Ok::<u64, std::io::Error>(total)
    };

    let (tx_res, rx_res) = tokio::join!(up, down);
    let tx = tx_res.unwrap_or(0);
    let rx = rx_res.unwrap_or(0);
    Ok((tx, rx))
}

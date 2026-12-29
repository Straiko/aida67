//! Pure-Rust Trojan client over TLS.

use std::time::Duration;

use aida67_core::ServerProfile;
use sha2::{Digest, Sha224};
use tokio::io::AsyncWriteExt;

use crate::error::EngineError;
use crate::outbound::{connect_tcp, connect_tls, effective_sni, BoxStream, TargetAddr};

/// Connects to `target` via a Trojan-over-TLS server.
pub async fn connect(
    profile: &ServerProfile,
    target: &TargetAddr,
    limit: Duration,
) -> Result<BoxStream, EngineError> {
    let tcp = connect_tcp(&profile.host, profile.port, limit).await?;
    let sni = effective_sni(profile);
    let mut tls = connect_tls(tcp, sni, &profile.alpn, profile.allow_insecure).await?;

    let hash = Sha224::digest(profile.auth.as_bytes());
    let hex_pass = hex::encode(hash);
    let addr_bytes = target.encode_socks_style()?;

    let mut req = Vec::with_capacity(hex_pass.len() + addr_bytes.len() + 6);
    req.extend_from_slice(hex_pass.as_bytes());
    req.extend_from_slice(b"\r\n");
    req.push(0x01); // TCP CONNECT command
    req.extend_from_slice(&addr_bytes);
    req.extend_from_slice(b"\r\n");

    tls.write_all(&req).await?;
    tls.flush().await?;
    Ok(tls)
}

//! Outbound proxy connectors (`direct`, `socks5`, `shadowsocks`, `trojan`, `vless`) and TLS helpers.

pub mod direct;
pub mod shadowsocks;
pub mod socks5;
pub mod trojan;
pub mod vless;

use std::net::IpAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use aida67_core::{Protocol, Security, ServerProfile};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;

use crate::error::EngineError;

/// Unified async duplex byte stream returned by all outbound connectors.
pub trait IoStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IoStream for T {}

/// Heap-allocated outbound or inbound duplex stream.
pub type BoxStream = Box<dyn IoStream>;

/// Target destination address passed to outbound connectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetAddr {
    /// Hostname or textual IP address.
    pub host: String,
    /// Destination port.
    pub port: u16,
}

impl TargetAddr {
    /// Creates a new target address.
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
        }
    }

    /// Encodes the address using the SOCKS5/Trojan/Shadowsocks ATYP wire format.
    pub fn encode_socks_style(&self) -> Result<Vec<u8>, EngineError> {
        let mut buf = Vec::with_capacity(self.host.len() + 7);
        if let Ok(ip) = self.host.parse::<IpAddr>() {
            match ip {
                IpAddr::V4(v4) => {
                    buf.push(0x01);
                    buf.extend_from_slice(&v4.octets());
                }
                IpAddr::V6(v6) => {
                    buf.push(0x04);
                    buf.extend_from_slice(&v6.octets());
                }
            }
        } else {
            let bytes = self.host.as_bytes();
            if bytes.len() > 255 {
                return Err(EngineError::Protocol("destination host exceeds 255 bytes".to_string()));
            }
            buf.push(0x03);
            buf.push(bytes.len() as u8);
            buf.extend_from_slice(bytes);
        }
        buf.extend_from_slice(&self.port.to_be_bytes());
        Ok(buf)
    }

    /// Formats as `host:port` (bracketed for IPv6).
    pub fn to_host_port(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

/// Ensures the `rustls` ring crypto provider is registered exactly once.
pub fn ensure_rustls_provider() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[derive(Debug)]
struct AcceptAnyCertVerifier;

impl ServerCertVerifier for AcceptAnyCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Connects TCP to `host:port` with a timeout and enables `TCP_NODELAY`.
pub async fn connect_tcp(host: &str, port: u16, limit: Duration) -> Result<TcpStream, EngineError> {
    let addr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let stream = timeout(limit, TcpStream::connect(&addr))
        .await
        .map_err(|_| EngineError::Timeout(format!("tcp connect {addr}")))??;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// Wraps a TCP stream with rustls TLS client handshake.
pub async fn connect_tls(
    tcp: TcpStream,
    server_name: &str,
    alpn: &[String],
    allow_insecure: bool,
) -> Result<BoxStream, EngineError> {
    ensure_rustls_provider();
    let config = if allow_insecure {
        // Explicit user-supplied `allowInsecure=1` flag on a proxy URI.
        ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyCertVerifier))
            .with_no_client_auth()
    } else {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        ClientConfig::builder()
            .with_root_certificates(root_store)
            .with_no_client_auth()
    };

    let mut cfg = config;
    if !alpn.is_empty() {
        cfg.alpn_protocols = alpn.iter().map(|s| s.as_bytes().to_vec()).collect();
    }

    let sni = ServerName::try_from(server_name.to_string())
        .map_err(|e| EngineError::Tls(format!("invalid server name '{server_name}': {e}")))?;

    let connector = TlsConnector::from(Arc::new(cfg));
    let tls = connector
        .connect(sni, tcp)
        .await
        .map_err(|e| EngineError::Tls(e.to_string()))?;
    Ok(Box::new(tls))
}

/// Dispatches an outbound connection through the native pure-Rust connector for `profile`.
pub async fn dial_outbound(profile: &ServerProfile, target: &TargetAddr) -> Result<BoxStream, EngineError> {
    let connect_timeout = Duration::from_secs(10);
    if !profile.supports_native_rust() {
        return Err(EngineError::Unsupported(format!(
            "{} ({}/{}) requires sing-box or xray backend",
            profile.protocol.label(),
            profile.security.label(),
            profile.transport.label()
        )));
    }

    match profile.protocol {
        Protocol::Socks5 => socks5::connect(profile, target, connect_timeout).await,
        Protocol::Shadowsocks => shadowsocks::connect(profile, target, connect_timeout).await,
        Protocol::Trojan => trojan::connect(profile, target, connect_timeout).await,
        Protocol::Vless => vless::connect(profile, target, connect_timeout).await,
        Protocol::Vmess | Protocol::Hysteria2 => Err(EngineError::Unsupported(format!(
            "{} requires sing-box or xray backend",
            profile.protocol.label()
        ))),
    }
}

/// Resolves effective SNI hostname for a TLS profile.
pub fn effective_sni(profile: &ServerProfile) -> &str {
    profile
        .sni
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| profile.host_header.as_deref().filter(|s| !s.is_empty()))
        .unwrap_or(&profile.host)
}

/// Returns true when TLS wrapping should be applied to `profile`.
pub fn needs_tls(profile: &ServerProfile) -> bool {
    matches!(profile.security, Security::Tls)
}

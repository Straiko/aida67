//! Typed errors for `aida67-engine`.

use thiserror::Error;

/// Errors emitted by the proxy engine runtime and protocol adapters.
#[derive(Debug, Error)]
pub enum EngineError {
    /// Underlying socket or file I/O failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// Protocol handshake or framing failure.
    #[error("protocol error: {0}")]
    Protocol(String),

    /// TLS setup or handshake failure.
    #[error("tls error: {0}")]
    Tls(String),

    /// Cryptographic cipher error.
    #[error("crypto error: {0}")]
    Crypto(String),

    /// Requested backend or profile is unsupported by the selected engine.
    #[error("unsupported configuration: {0}")]
    Unsupported(String),

    /// External `sing-box` or `xray` binary was not found or exited unexpectedly.
    #[error("external engine error: {0}")]
    External(String),

    /// Serialization error when generating external engine configs.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// Connection attempt timed out.
    #[error("timeout: {0}")]
    Timeout(String),

    /// Engine is already running.
    #[error("engine already running")]
    AlreadyRunning,
}

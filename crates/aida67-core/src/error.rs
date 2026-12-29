//! Typed error hierarchy for `aida67-core`.

use thiserror::Error;

/// Errors returned by `aida67-core` operations.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Failed to parse a server URI or subscription body.
    #[error("invalid uri or format: {0}")]
    InvalidFormat(String),

    /// URI scheme is not supported by AIDA67.
    #[error("unsupported protocol scheme: {0}")]
    UnsupportedScheme(String),

    /// Base64 decoding failed.
    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),

    /// URL parsing failed.
    #[error("url parse error: {0}")]
    Url(#[from] url::ParseError),

    /// JSON serialization or deserialization failed.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// HTTP request failed while fetching a subscription.
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    /// Filesystem I/O failed.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// Requested entity was not found in app state.
    #[error("not found: {0}")]
    NotFound(String),

    /// Invalid share payload or deep link.
    #[error("invalid share link: {0}")]
    InvalidShareLink(String),
}

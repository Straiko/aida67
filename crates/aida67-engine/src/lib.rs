//! Hybrid proxy engine for AIDA67: pure-Rust outbounds, local SOCKS5/HTTP inbounds,
//! Linux process bypass lookup, Android/Linux TUN bridge, and sing-box/xray adapter.

pub mod error;
pub mod external;
pub mod inbound;
pub mod outbound;
pub mod runtime;
pub mod telemetry;

pub use error::EngineError;
pub use external::{
    find_external_binary, generate_singbox_config, generate_xray_config, ExternalBackendKind,
};
pub use runtime::{ActiveBackend, AidaEngine, EngineConfig};
pub use telemetry::{LogEntry, LogLevel, Telemetry, TelemetrySnapshot};

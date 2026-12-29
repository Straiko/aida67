//! Core data models shared across Linux CLI, Linux GUI, and Android FFI.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::bypass::BypassConfig;

/// Default local SOCKS5 proxy port (conflict-free with Happ's 10808).
pub const DEFAULT_SOCKS_PORT: u16 = 10867;
/// Default local HTTP/HTTPS CONNECT proxy port (conflict-free with Happ's 10809).
pub const DEFAULT_HTTP_PORT: u16 = 10868;

/// Supported proxy outbound protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// VLESS proxy protocol.
    Vless,
    /// VMess proxy protocol.
    Vmess,
    /// Trojan proxy protocol.
    Trojan,
    /// Shadowsocks AEAD proxy protocol.
    Shadowsocks,
    /// Hysteria2 QUIC-based protocol (handled via sing-box/xray backend).
    Hysteria2,
    /// Plain SOCKS5 upstream proxy.
    Socks5,
}

impl Protocol {
    /// Human-friendly badge label shown in UI lists.
    pub fn label(self) -> &'static str {
        match self {
            Self::Vless => "VLESS",
            Self::Vmess => "VMESS",
            Self::Trojan => "TROJAN",
            Self::Shadowsocks => "SS",
            Self::Hysteria2 => "HY2",
            Self::Socks5 => "SOCKS5",
        }
    }

    /// Returns true when the built-in pure-Rust engine supports this profile without external binaries.
    pub fn is_native_supported(self) -> bool {
        matches!(self, Self::Vless | Self::Trojan | Self::Shadowsocks | Self::Socks5)
    }
}

impl fmt::Display for Protocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Transport encapsulation used by proxy protocols.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// Raw TCP stream.
    #[default]
    Tcp,
    /// WebSocket framing.
    Ws,
    /// gRPC transport (handled via external engine).
    Grpc,
    /// SplitHTTP / XHTTP transport (handled via external engine).
    Xhttp,
}

impl Transport {
    /// Short display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tcp => "TCP",
            Self::Ws => "WS",
            Self::Grpc => "gRPC",
            Self::Xhttp => "XHTTP",
        }
    }
}

/// Transport-layer security wrapper.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    /// No TLS encryption wrapper.
    #[default]
    None,
    /// Standard TLS.
    Tls,
    /// XTLS REALITY (handled via sing-box/xray backend).
    Reality,
}

impl Security {
    /// Short display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Tls => "TLS",
            Self::Reality => "REALITY",
        }
    }
}

/// Parsed server profile imported from a URI or subscription.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerProfile {
    /// Stable profile identifier.
    pub id: String,
    /// Display name shown to the user.
    pub name: String,
    /// Proxy protocol kind.
    pub protocol: Protocol,
    /// Remote server hostname or IP address.
    pub host: String,
    /// Remote server port.
    pub port: u16,
    /// UUID, password, or username:password credential.
    pub auth: String,
    /// Cipher method for Shadowsocks or security setting for VMess.
    #[serde(default)]
    pub method: Option<String>,
    /// TLS / REALITY / None.
    #[serde(default)]
    pub security: Security,
    /// Server Name Indication override.
    #[serde(default)]
    pub sni: Option<String>,
    /// REALITY public key (`pbk`).
    #[serde(default)]
    pub pbk: Option<String>,
    /// REALITY short id (`sid`).
    #[serde(default)]
    pub sid: Option<String>,
    /// uTLS fingerprint (`fp`), e.g. `chrome`.
    #[serde(default)]
    pub fp: Option<String>,
    /// VLESS flow (`xtls-rprx-vision`).
    #[serde(default)]
    pub flow: Option<String>,
    /// Transport layer (`tcp`, `ws`, `grpc`, `xhttp`).
    #[serde(default)]
    pub transport: Transport,
    /// WebSocket path, gRPC service name, or XHTTP path.
    #[serde(default)]
    pub path: Option<String>,
    /// HTTP Host header override for WS/XHTTP.
    #[serde(default)]
    pub host_header: Option<String>,
    /// ALPN negotiation list.
    #[serde(default)]
    pub alpn: Vec<String>,
    /// Skip TLS certificate verification when explicitly configured by URI.
    #[serde(default)]
    pub allow_insecure: bool,
    /// Original shareable URI.
    pub raw_uri: String,
    /// Optional location description (second line of Happ `remarks`).
    #[serde(default)]
    pub subtitle: Option<String>,
    /// Extracted ISO 2-letter country code (`DE`, `PL`, `NL`, `EU`) or `AUTO`.
    #[serde(default)]
    pub country_code: Option<String>,
    /// Additional failover/balancer nodes grouped under the same Happ location entry.
    #[serde(default)]
    pub balancer_nodes: Vec<ServerProfile>,
    /// Last measured latency in milliseconds.
    #[serde(default)]
    pub last_ping_ms: Option<u32>,
    /// Parent subscription identifier, if imported from a subscription.
    #[serde(default)]
    pub subscription_id: Option<String>,
}

impl ServerProfile {
    /// Returns true if the built-in pure-Rust engine can dial this profile directly.
    pub fn supports_native_rust(&self) -> bool {
        if !self.protocol.is_native_supported() {
            return false;
        }
        if matches!(self.security, Security::Reality) {
            return false;
        }
        if matches!(self.transport, Transport::Grpc | Transport::Xhttp) {
            return false;
        }
        true
    }

    /// Concise `host:port` string for compact displays.
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

/// Subscription feed metadata and its child profile IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    /// Stable subscription identifier.
    pub id: String,
    /// Human-readable subscription title.
    pub title: String,
    /// Source subscription URL.
    pub url: String,
    /// Uploaded bytes reported by `subscription-userinfo`.
    #[serde(default)]
    pub upload_bytes: Option<u64>,
    /// Downloaded bytes reported by `subscription-userinfo`.
    #[serde(default)]
    pub download_bytes: Option<u64>,
    /// Total traffic quota in bytes reported by `subscription-userinfo`.
    #[serde(default)]
    pub total_bytes: Option<u64>,
    /// Expiration unix timestamp (seconds) reported by `subscription-userinfo`.
    #[serde(default)]
    pub expire_ts: Option<i64>,
    /// Last refresh unix timestamp (seconds).
    pub updated_at: i64,
    /// Ordered IDs of profiles belonging to this subscription.
    #[serde(default)]
    pub profile_ids: Vec<String>,
    /// Optional provider announcement decoded from the `announce` header.
    #[serde(default)]
    pub announce: Option<String>,
}

impl Subscription {
    /// Total used traffic (`upload + download`) when reported by the provider.
    pub fn used_bytes(&self) -> Option<u64> {
        match (self.upload_bytes, self.download_bytes) {
            (Some(u), Some(d)) => Some(u.saturating_add(d)),
            (Some(u), None) => Some(u),
            (None, Some(d)) => Some(d),
            (None, None) => None,
        }
    }
}

/// High-level routing mode shown on the main screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingMode {
    /// Route traffic through VPN while bypassing Gosuslugi, Russian banks, LAN, and excluded apps.
    #[default]
    SmartBypass,
    /// Route all traffic through VPN (still honoring explicit per-app exclusions).
    Global,
    /// Send all traffic directly without VPN.
    Direct,
}

impl RoutingMode {
    /// Russian label for UI display.
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::SmartBypass => "Умный обход (РФ напрямую)",
            Self::Global => "Глобальный (весь трафик)",
            Self::Direct => "Напрямую (без VPN)",
        }
    }
}

/// Engine backend selection preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnginePreference {
    /// Prefer pure-Rust for native profiles and fall back to sing-box/xray for REALITY/Hy2/etc.
    #[default]
    Auto,
    /// Force the built-in pure-Rust engine.
    NativeRust,
    /// Force external `sing-box` binary.
    SingBox,
    /// Force external `xray` binary.
    Xray,
}

impl EnginePreference {
    /// Short display label.
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Auto => "Авто (Rust + sing-box/xray)",
            Self::NativeRust => "Pure Rust",
            Self::SingBox => "sing-box",
            Self::Xray => "xray-core",
        }
    }
}

/// Persisted application state shared by CLI, GUI, and Android.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppState {
    /// Schema version for forward migrations.
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Imported subscriptions.
    #[serde(default)]
    pub subscriptions: Vec<Subscription>,
    /// All known server profiles.
    #[serde(default)]
    pub profiles: Vec<ServerProfile>,
    /// Currently selected profile ID.
    #[serde(default)]
    pub active_profile_id: Option<String>,
    /// Active routing mode (defaults to `SmartBypass`).
    #[serde(default)]
    pub routing_mode: RoutingMode,
    /// Preferred proxy engine backend.
    #[serde(default)]
    pub engine_pref: EnginePreference,
    /// Bypass configuration (defaults to Gosuslugi & Russian banks enabled).
    #[serde(default)]
    pub bypass_config: BypassConfig,
    /// Local SOCKS5 listen port.
    #[serde(default = "default_socks_port")]
    pub local_socks_port: u16,
    /// Local HTTP CONNECT listen port.
    #[serde(default = "default_http_port")]
    pub local_http_port: u16,
    /// Whether desktop system proxy auto-toggle is enabled (fallback when TUN is off).
    #[serde(default = "default_true")]
    pub system_proxy_enabled: bool,
    /// Whether Linux system-wide TUN mode (`aida67-tun`) is enabled by default.
    #[serde(default = "default_true")]
    pub tun_mode_enabled: bool,
    /// Keep smooth 30 FPS orbital animation when unfocused.
    /// When `false` (default eco mode), orbits freeze cleanly in background instead of stuttering at 1 FPS.
    #[serde(default)]
    pub animate_when_unfocused: bool,
}

fn default_schema_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

fn default_socks_port() -> u16 {
    DEFAULT_SOCKS_PORT
}

fn default_http_port() -> u16 {
    DEFAULT_HTTP_PORT
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            subscriptions: Vec::new(),
            profiles: Vec::new(),
            active_profile_id: None,
            routing_mode: RoutingMode::SmartBypass,
            engine_pref: EnginePreference::Auto,
            bypass_config: BypassConfig::default(),
            local_socks_port: DEFAULT_SOCKS_PORT,
            local_http_port: DEFAULT_HTTP_PORT,
            system_proxy_enabled: true,
            tun_mode_enabled: true,
            animate_when_unfocused: false,
        }
    }
}

impl AppState {
    /// Looks up the active profile, falling back to the first available profile.
    pub fn active_profile(&self) -> Option<&ServerProfile> {
        if let Some(id) = self.active_profile_id.as_deref() {
            if let Some(found) = self.profiles.iter().find(|p| p.id == id) {
                return Some(found);
            }
        }
        self.profiles.first()
    }

    /// Inserts or replaces a subscription (matching by `id` OR `url` to prevent duplicates).
    pub fn upsert_subscription(&mut self, sub: Subscription, new_profiles: Vec<ServerProfile>) {
        let old_ids: Vec<String> = self
            .subscriptions
            .iter()
            .filter(|s| s.id == sub.id || (!sub.url.is_empty() && s.url == sub.url))
            .map(|s| s.id.clone())
            .collect();

        self.profiles.retain(|p| {
            let pid = p.subscription_id.as_deref();
            pid != Some(sub.id.as_str()) && !old_ids.iter().any(|old| pid == Some(old.as_str()))
        });
        self.subscriptions
            .retain(|s| s.id != sub.id && (sub.url.is_empty() || s.url != sub.url));

        let first_new_id = new_profiles.first().map(|p| p.id.clone());
        self.profiles.extend(new_profiles);
        self.subscriptions.push(sub);

        if self.active_profile_id.is_none()
            || !self
                .profiles
                .iter()
                .any(|p| Some(p.id.as_str()) == self.active_profile_id.as_deref())
        {
            self.active_profile_id = first_new_id;
        }
    }

    /// Adds a standalone profile URI and selects it when none is selected.
    pub fn add_standalone_profile(&mut self, profile: ServerProfile) {
        let id = profile.id.clone();
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.raw_uri == profile.raw_uri && p.subscription_id.is_none()) {
            existing.name = profile.name;
            return;
        }
        self.profiles.push(profile);
        if self.active_profile_id.is_none() {
            self.active_profile_id = Some(id);
        }
    }

    /// Removes a subscription and all profiles belonging to it.
    pub fn remove_subscription(&mut self, sub_id: &str) -> bool {
        let before = self.subscriptions.len();
        self.subscriptions.retain(|s| s.id != sub_id);
        if self.subscriptions.len() == before {
            return false;
        }
        self.profiles.retain(|p| p.subscription_id.as_deref() != Some(sub_id));
        if let Some(active) = self.active_profile_id.as_deref() {
            if !self.profiles.iter().any(|p| p.id == active) {
                self.active_profile_id = self.profiles.first().map(|p| p.id.clone());
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_subscription_deduplicates_by_url() {
        let mut st = AppState::default();
        let make_sub = |id: &str| Subscription {
            id: id.to_string(),
            title: "Official VPN".to_string(),
            url: "https://example.com/sub".to_string(),
            upload_bytes: None,
            download_bytes: None,
            total_bytes: None,
            expire_ts: None,
            updated_at: 1,
            profile_ids: vec![format!("p-{id}")],
            announce: None,
        };
        let make_prof = |id: &str, sid: &str| ServerProfile {
            id: id.to_string(),
            name: "Германия".to_string(),
            protocol: Protocol::Vless,
            host: "de.example.com".to_string(),
            port: 443,
            auth: "uuid".to_string(),
            method: None,
            security: Security::Reality,
            sni: None,
            pbk: None,
            sid: None,
            fp: None,
            flow: None,
            transport: Transport::Tcp,
            path: None,
            host_header: None,
            alpn: Vec::new(),
            allow_insecure: false,
            raw_uri: "vless://uuid@de.example.com:443#DE".to_string(),
            subtitle: None,
            country_code: Some("DE".to_string()),
            balancer_nodes: Vec::new(),
            last_ping_ms: None,
            subscription_id: Some(sid.to_string()),
        };

        st.upsert_subscription(make_sub("sub-1"), vec![make_prof("p-sub-1", "sub-1")]);
        st.upsert_subscription(make_sub("sub-2"), vec![make_prof("p-sub-2", "sub-2")]);
        assert_eq!(st.subscriptions.len(), 1);
        assert_eq!(st.profiles.len(), 1);
        assert_eq!(st.profiles[0].subscription_id.as_deref(), Some("sub-2"));
    }
}

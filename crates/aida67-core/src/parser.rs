//! Parsers for proxy URIs (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `socks://`)
//! and Happ-compatible subscription feeds & headers.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use serde_json::Value;
use url::Url;
use uuid::Uuid;

use crate::error::CoreError;
use crate::models::{Protocol, Security, ServerProfile, Transport};

/// Decodes base64 across standard, URL-safe, padded, and unpadded variants.
pub fn decode_base64_lenient(input: &str) -> Result<Vec<u8>, CoreError> {
    let compact: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if let Ok(bytes) = STANDARD.decode(&compact) {
        return Ok(bytes);
    }
    if let Ok(bytes) = STANDARD_NO_PAD.decode(&compact) {
        return Ok(bytes);
    }
    if let Ok(bytes) = URL_SAFE.decode(&compact) {
        return Ok(bytes);
    }
    if let Ok(bytes) = URL_SAFE_NO_PAD.decode(&compact) {
        return Ok(bytes);
    }
    // Fall back to explicit padding calculation for malformed subscription payloads.
    let rem = compact.len() % 4;
    if rem != 0 {
        let padded = format!("{}{}", compact, "=".repeat(4 - rem));
        if let Ok(bytes) = STANDARD.decode(&padded) {
            return Ok(bytes);
        }
        if let Ok(bytes) = URL_SAFE.decode(&padded) {
            return Ok(bytes);
        }
    }
    Err(CoreError::InvalidFormat("invalid base64 payload".to_string()))
}

/// Parses a single proxy URI into a [`ServerProfile`].
pub fn parse_profile_uri(raw: &str, subscription_id: Option<&str>) -> Result<ServerProfile, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidFormat("empty URI".to_string()));
    }
    let Some((scheme, _)) = trimmed.split_once("://") else {
        return Err(CoreError::InvalidFormat(format!("missing scheme in URI: {trimmed}")));
    };

    let mut profile = match scheme.to_ascii_lowercase().as_str() {
        "vless" => parse_vless(trimmed)?,
        "trojan" => parse_trojan(trimmed)?,
        "vmess" => parse_vmess(trimmed)?,
        "ss" => parse_shadowsocks(trimmed)?,
        "hy2" | "hysteria2" => parse_hysteria2(trimmed)?,
        "socks" | "socks5" => parse_socks5(trimmed)?,
        other => return Err(CoreError::UnsupportedScheme(other.to_string())),
    };

    profile.subscription_id = subscription_id.map(str::to_string);
    Ok(profile)
}

/// Parses a subscription response body (plain URI list or Base64-encoded URI list).
pub fn parse_subscription_body(body: &str, subscription_id: Option<&str>) -> Vec<ServerProfile> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let decoded = if trimmed.contains("://") {
        trimmed.to_string()
    } else if let Ok(bytes) = decode_base64_lenient(trimmed) {
        String::from_utf8(bytes).unwrap_or_else(|_| trimmed.to_string())
    } else {
        trimmed.to_string()
    };

    let mut profiles = Vec::new();
    for line in decoded.lines() {
        let candidate = line.trim();
        if candidate.is_empty() || candidate.starts_with('#') || candidate.starts_with("//") {
            continue;
        }
        if let Ok(profile) = parse_profile_uri(candidate, subscription_id) {
            profiles.push(profile);
        }
    }
    profiles
}

/// Parsed fields from the `subscription-userinfo` HTTP header.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubscriptionUserInfo {
    /// Uploaded bytes.
    pub upload: Option<u64>,
    /// Downloaded bytes.
    pub download: Option<u64>,
    /// Quota limit in bytes.
    pub total: Option<u64>,
    /// Expiration unix timestamp in seconds.
    pub expire: Option<i64>,
}

/// Parses `upload=...; download=...; total=...; expire=...`.
pub fn parse_userinfo_header(header: &str) -> SubscriptionUserInfo {
    let mut info = SubscriptionUserInfo::default();
    for pair in header.split(';') {
        let Some((key, val)) = pair.split_once('=') else {
            continue;
        };
        let k = key.trim().to_ascii_lowercase();
        let v = val.trim();
        match k.as_str() {
            "upload" => info.upload = v.parse::<u64>().ok(),
            "download" => info.download = v.parse::<u64>().ok(),
            "total" => info.total = v.parse::<u64>().ok(),
            "expire" => info.expire = v.parse::<i64>().ok(),
            _ => {}
        }
    }
    info
}

/// Parses a Happ/Clash `profile-title` header (supports `base64:...` values).
pub fn parse_subscription_title(header: &str) -> Option<String> {
    let trimmed = header.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(encoded) = trimmed.strip_prefix("base64:") {
        if let Ok(bytes) = decode_base64_lenient(encoded) {
            if let Ok(text) = String::from_utf8(bytes) {
                let title = text.trim().to_string();
                if !title.is_empty() {
                    return Some(title);
                }
            }
        }
    }
    Some(trimmed.to_string())
}

fn query_param(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
}

fn fragment_name(url: &Url, fallback: &str) -> String {
    let Some(frag) = url.fragment() else {
        return fallback.to_string();
    };
    let decoded = percent_decode(frag);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn parse_transport(raw: Option<&str>) -> Transport {
    match raw.unwrap_or("tcp").trim().to_ascii_lowercase().as_str() {
        "ws" | "websocket" => Transport::Ws,
        "grpc" => Transport::Grpc,
        "xhttp" | "splithttp" => Transport::Xhttp,
        _ => Transport::Tcp,
    }
}

fn parse_security(raw: Option<&str>) -> Security {
    match raw.unwrap_or("none").trim().to_ascii_lowercase().as_str() {
        "tls" | "ssl" => Security::Tls,
        "reality" => Security::Reality,
        _ => Security::None,
    }
}

fn parse_alpn(raw: Option<String>) -> Vec<String> {
    let Some(val) = raw else {
        return Vec::new();
    };
    val.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_bool_flag(raw: Option<String>) -> bool {
    matches!(
        raw.as_deref().map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("1" | "true" | "yes")
    )
}

fn parse_vless(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(raw)?;
    let host = url
        .host_str()
        .ok_or_else(|| CoreError::InvalidFormat("vless missing host".to_string()))?
        .to_string();
    let port = url
        .port()
        .ok_or_else(|| CoreError::InvalidFormat("vless missing port".to_string()))?;
    let auth = url.username().to_string();
    if auth.is_empty() {
        return Err(CoreError::InvalidFormat("vless missing uuid".to_string()));
    }

    let security = parse_security(query_param(&url, "security").as_deref());
    let transport = parse_transport(query_param(&url, "type").as_deref());
    let path = query_param(&url, "path").or_else(|| query_param(&url, "serviceName"));

    Ok(ServerProfile {
        id: Uuid::new_v4().to_string(),
        name: fragment_name(&url, &format!("VLESS {host}")),
        protocol: Protocol::Vless,
        host,
        port,
        auth,
        method: query_param(&url, "encryption"),
        security,
        sni: query_param(&url, "sni"),
        pbk: query_param(&url, "pbk"),
        sid: query_param(&url, "sid"),
        fp: query_param(&url, "fp"),
        flow: query_param(&url, "flow"),
        transport,
        path,
        host_header: query_param(&url, "host"),
        alpn: parse_alpn(query_param(&url, "alpn")),
        allow_insecure: parse_bool_flag(query_param(&url, "allowInsecure"))
            || parse_bool_flag(query_param(&url, "insecure")),
        raw_uri: raw.to_string(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_trojan(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(raw)?;
    let host = url
        .host_str()
        .ok_or_else(|| CoreError::InvalidFormat("trojan missing host".to_string()))?
        .to_string();
    let port = url.port().unwrap_or(443);
    let auth = percent_decode(url.username());
    if auth.is_empty() {
        return Err(CoreError::InvalidFormat("trojan missing password".to_string()));
    }
    let security = match query_param(&url, "security") {
        Some(sec) => parse_security(Some(&sec)),
        None => Security::Tls,
    };

    Ok(ServerProfile {
        id: Uuid::new_v4().to_string(),
        name: fragment_name(&url, &format!("Trojan {host}")),
        protocol: Protocol::Trojan,
        host,
        port,
        auth,
        method: None,
        security,
        sni: query_param(&url, "sni").or_else(|| query_param(&url, "peer")),
        pbk: query_param(&url, "pbk"),
        sid: query_param(&url, "sid"),
        fp: query_param(&url, "fp"),
        flow: None,
        transport: parse_transport(query_param(&url, "type").as_deref()),
        path: query_param(&url, "path").or_else(|| query_param(&url, "serviceName")),
        host_header: query_param(&url, "host"),
        alpn: parse_alpn(query_param(&url, "alpn")),
        allow_insecure: parse_bool_flag(query_param(&url, "allowInsecure"))
            || parse_bool_flag(query_param(&url, "insecure")),
        raw_uri: raw.to_string(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_vmess(raw: &str) -> Result<ServerProfile, CoreError> {
    let encoded = raw
        .strip_prefix("vmess://")
        .or_else(|| raw.strip_prefix("VMESS://"))
        .ok_or_else(|| CoreError::InvalidFormat("invalid vmess prefix".to_string()))?;
    let bytes = decode_base64_lenient(encoded)?;
    let json: Value = serde_json::from_slice(&bytes)?;

    let host = json
        .get("add")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::InvalidFormat("vmess missing add".to_string()))?
        .to_string();

    let port = match json.get("port") {
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidFormat("vmess invalid port".to_string()))?,
        Some(Value::String(s)) => s
            .parse::<u16>()
            .map_err(|_| CoreError::InvalidFormat("vmess invalid port".to_string()))?,
        _ => return Err(CoreError::InvalidFormat("vmess missing port".to_string())),
    };

    let auth = json
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::InvalidFormat("vmess missing id".to_string()))?
        .to_string();

    let name = json
        .get("ps")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("VMess {host}"));

    let tls = json.get("tls").and_then(Value::as_str).unwrap_or("");
    let security = if tls.eq_ignore_ascii_case("tls") {
        Security::Tls
    } else {
        Security::None
    };

    Ok(ServerProfile {
        id: Uuid::new_v4().to_string(),
        name,
        protocol: Protocol::Vmess,
        host,
        port,
        auth,
        method: json
            .get("scy")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        security,
        sni: json
            .get("sni")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        pbk: None,
        sid: None,
        fp: json
            .get("fp")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        flow: None,
        transport: parse_transport(json.get("net").and_then(Value::as_str)),
        path: json
            .get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        host_header: json
            .get("host")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        alpn: parse_alpn(
            json.get("alpn")
                .and_then(Value::as_str)
                .map(str::to_string),
        ),
        allow_insecure: false,
        raw_uri: raw.to_string(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_shadowsocks(raw: &str) -> Result<ServerProfile, CoreError> {
    let without_scheme = raw
        .strip_prefix("ss://")
        .or_else(|| raw.strip_prefix("SS://"))
        .ok_or_else(|| CoreError::InvalidFormat("invalid ss prefix".to_string()))?;

    let (main, name_opt) = match without_scheme.split_once('#') {
        Some((left, frag)) => (left, Some(percent_decode(frag))),
        None => (without_scheme, None),
    };
    let main_no_query = main.split('?').next().unwrap_or(main);

    // SIP002: ss://base64(method:pass)@host:port OR legacy: ss://base64(method:pass@host:port)
    let (method, password, host, port) = if let Some((userinfo, hostport)) = main_no_query.split_once('@') {
        let user_decoded = if userinfo.contains(':') {
            percent_decode(userinfo)
        } else {
            let bytes = decode_base64_lenient(userinfo)?;
            String::from_utf8(bytes)
                .map_err(|_| CoreError::InvalidFormat("ss userinfo not utf-8".to_string()))?
        };
        let (method, pass) = user_decoded
            .split_once(':')
            .ok_or_else(|| CoreError::InvalidFormat("ss missing method:password".to_string()))?;
        let (host, port) = split_host_port(hostport)?;
        (method.to_string(), pass.to_string(), host, port)
    } else {
        let bytes = decode_base64_lenient(main_no_query)?;
        let decoded = String::from_utf8(bytes)
            .map_err(|_| CoreError::InvalidFormat("ss legacy payload not utf-8".to_string()))?;
        let (userinfo, hostport) = decoded
            .rsplit_once('@')
            .ok_or_else(|| CoreError::InvalidFormat("ss legacy missing @".to_string()))?;
        let (method, pass) = userinfo
            .split_once(':')
            .ok_or_else(|| CoreError::InvalidFormat("ss legacy missing method:password".to_string()))?;
        let (host, port) = split_host_port(hostport)?;
        (method.to_string(), pass.to_string(), host, port)
    };

    let name = name_opt
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("SS {host}"));

    Ok(ServerProfile {
        id: Uuid::new_v4().to_string(),
        name,
        protocol: Protocol::Shadowsocks,
        host,
        port,
        auth: password,
        method: Some(method),
        security: Security::None,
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
        raw_uri: raw.to_string(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_hysteria2(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(raw)?;
    let host = url
        .host_str()
        .ok_or_else(|| CoreError::InvalidFormat("hy2 missing host".to_string()))?
        .to_string();
    let port = url.port().unwrap_or(443);
    let auth = percent_decode(url.username());

    Ok(ServerProfile {
        id: Uuid::new_v4().to_string(),
        name: fragment_name(&url, &format!("HY2 {host}")),
        protocol: Protocol::Hysteria2,
        host,
        port,
        auth,
        method: query_param(&url, "obfs"),
        security: Security::Tls,
        sni: query_param(&url, "sni"),
        pbk: query_param(&url, "obfs-password"),
        sid: None,
        fp: None,
        flow: None,
        transport: Transport::Tcp,
        path: None,
        host_header: None,
        alpn: parse_alpn(query_param(&url, "alpn")),
        allow_insecure: parse_bool_flag(query_param(&url, "insecure")),
        raw_uri: raw.to_string(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_socks5(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(raw)?;
    let host = url
        .host_str()
        .ok_or_else(|| CoreError::InvalidFormat("socks5 missing host".to_string()))?
        .to_string();
    let port = url.port().unwrap_or(1080);
    let auth = match (url.username(), url.password()) {
        (u, Some(p)) if !u.is_empty() => format!("{}:{}", percent_decode(u), percent_decode(p)),
        _ => String::new(),
    };

    Ok(ServerProfile {
        id: Uuid::new_v4().to_string(),
        name: fragment_name(&url, &format!("SOCKS5 {host}")),
        protocol: Protocol::Socks5,
        host,
        port,
        auth,
        method: None,
        security: Security::None,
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
        raw_uri: raw.to_string(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn split_host_port(hostport: &str) -> Result<(String, u16), CoreError> {
    let cleaned = hostport.trim().trim_end_matches('/');
    if let Some(rest) = cleaned.strip_prefix('[') {
        let Some((host, after)) = rest.split_once("]:") else {
            return Err(CoreError::InvalidFormat(format!("invalid ipv6 host:port: {cleaned}")));
        };
        let port = after
            .parse::<u16>()
            .map_err(|_| CoreError::InvalidFormat(format!("invalid port: {after}")))?;
        return Ok((host.to_string(), port));
    }
    let Some((host, port_str)) = cleaned.rsplit_once(':') else {
        return Err(CoreError::InvalidFormat(format!("missing port in host:port: {cleaned}")));
    };
    let port = port_str
        .parse::<u16>()
        .map_err(|_| CoreError::InvalidFormat(format!("invalid port: {port_str}")))?;
    Ok((host.to_string(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vless_reality_uri() {
        let uri = "vless://11111111-2222-3333-4444-555555555555@de.example.com:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=www.cloudflare.com&fp=chrome&pbk=PUBKEY123&sid=a1b2&type=tcp#DE%20Fast";
        let profile = parse_profile_uri(uri, Some("sub-1")).unwrap();
        assert_eq!(profile.protocol, Protocol::Vless);
        assert_eq!(profile.security, Security::Reality);
        assert_eq!(profile.name, "DE Fast");
        assert_eq!(profile.sni.as_deref(), Some("www.cloudflare.com"));
        assert_eq!(profile.pbk.as_deref(), Some("PUBKEY123"));
        assert_eq!(profile.sid.as_deref(), Some("a1b2"));
        assert_eq!(profile.flow.as_deref(), Some("xtls-rprx-vision"));
        assert!(!profile.supports_native_rust());
    }

    #[test]
    fn parses_trojan_tls_uri() {
        let uri = "trojan://secretpass@nl.example.com:443?sni=nl.example.com&alpn=h2,http/1.1#NL";
        let profile = parse_profile_uri(uri, None).unwrap();
        assert_eq!(profile.protocol, Protocol::Trojan);
        assert_eq!(profile.security, Security::Tls);
        assert_eq!(profile.auth, "secretpass");
        assert_eq!(profile.alpn, vec!["h2", "http/1.1"]);
        assert!(profile.supports_native_rust());
    }

    #[test]
    fn parses_vmess_base64_uri() {
        let payload = serde_json::json!({
            "v": "2",
            "ps": "Finland 1",
            "add": "fi.example.com",
            "port": "443",
            "id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "net": "ws",
            "path": "/ws",
            "tls": "tls",
            "sni": "fi.example.com"
        });
        let encoded = STANDARD.encode(payload.to_string());
        let profile = parse_profile_uri(&format!("vmess://{encoded}"), None).unwrap();
        assert_eq!(profile.protocol, Protocol::Vmess);
        assert_eq!(profile.name, "Finland 1");
        assert_eq!(profile.transport, Transport::Ws);
        assert_eq!(profile.port, 443);
    }

    #[test]
    fn parses_shadowsocks_sip002_and_legacy() {
        let userinfo = URL_SAFE_NO_PAD.encode("aes-256-gcm:my-secret");
        let sip = format!("ss://{userinfo}@1.2.3.4:8388#SS%20SIP");
        let p1 = parse_profile_uri(&sip, None).unwrap();
        assert_eq!(p1.protocol, Protocol::Shadowsocks);
        assert_eq!(p1.method.as_deref(), Some("aes-256-gcm"));
        assert_eq!(p1.auth, "my-secret");
        assert_eq!(p1.name, "SS SIP");

        let legacy = format!("ss://{}#Legacy", STANDARD.encode("chacha20-ietf-poly1305:pw@5.6.7.8:9000"));
        let p2 = parse_profile_uri(&legacy, None).unwrap();
        assert_eq!(p2.method.as_deref(), Some("chacha20-ietf-poly1305"));
        assert_eq!(p2.port, 9000);
    }

    #[test]
    fn parses_base64_subscription_body() {
        let raw = "trojan://pw@a.com:443#A\nss://YWVzLTI1Ni1nY206cHc@b.com:8388#B\n";
        let b64 = STANDARD.encode(raw);
        let list = parse_subscription_body(&b64, Some("s1"));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].subscription_id.as_deref(), Some("s1"));
    }

    #[test]
    fn parses_userinfo_and_base64_title_headers() {
        let info = parse_userinfo_header("upload=100; download=200; total=1000; expire=1900000000");
        assert_eq!(info.upload, Some(100));
        assert_eq!(info.download, Some(200));
        assert_eq!(info.total, Some(1000));
        assert_eq!(info.expire, Some(1900000000));

        let title = format!("base64:{}", STANDARD.encode("AIDA67 Подписка"));
        assert_eq!(parse_subscription_title(&title).as_deref(), Some("AIDA67 Подписка"));
    }
}

//! Parsers for proxy URIs (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `socks://`),
//! Base64 lists, Sing-box JSON, Xray/V2Ray JSON, Clash/Mihomo YAML, and Happ headers.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use serde_json::Value;
use url::Url;
use uuid::Uuid;

use crate::error::CoreError;
use crate::models::{Protocol, Security, ServerProfile, Transport};

/// Decodes base64 across standard, URL-safe, padded, and unpadded variants.
pub fn decode_base64_lenient(input: &str) -> Result<Vec<u8>, CoreError> {
    let stripped = input.trim_start_matches('\u{feff}');
    let compact: String = stripped.chars().filter(|c| !c.is_whitespace()).collect();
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
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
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

/// Parses a subscription response body across plain URIs, Base64 URI lists,
/// Sing-box JSON, Xray/V2Ray JSON, and Clash/Mihomo YAML.
pub fn parse_subscription_body(body: &str, subscription_id: Option<&str>) -> Vec<ServerProfile> {
    let trimmed = body.trim().trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    // 1. JSON configs (Sing-box or Xray/V2Ray).
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let json_profiles = parse_json_subscription(trimmed, subscription_id);
        if !json_profiles.is_empty() {
            return json_profiles;
        }
    }

    // 2. Clash / Mihomo YAML.
    if looks_like_clash_yaml(trimmed) {
        let clash_profiles = parse_clash_yaml(trimmed, subscription_id);
        if !clash_profiles.is_empty() {
            return clash_profiles;
        }
    }

    // 3. Plain URI lines.
    if contains_proxy_scheme(trimmed) {
        let direct = parse_uri_lines(trimmed, subscription_id);
        if !direct.is_empty() {
            return direct;
        }
    }

    // 4. Base64-encoded body (URI lines, JSON, or YAML).
    if let Ok(bytes) = decode_base64_lenient(trimmed) {
        if let Ok(decoded_raw) = String::from_utf8(bytes) {
            let decoded = decoded_raw.trim().trim_start_matches('\u{feff}').trim();
            if decoded.starts_with('{') || decoded.starts_with('[') {
                let json_profiles = parse_json_subscription(decoded, subscription_id);
                if !json_profiles.is_empty() {
                    return json_profiles;
                }
            }
            if looks_like_clash_yaml(decoded) {
                let clash_profiles = parse_clash_yaml(decoded, subscription_id);
                if !clash_profiles.is_empty() {
                    return clash_profiles;
                }
            }
            let uri_profiles = parse_uri_lines(decoded, subscription_id);
            if !uri_profiles.is_empty() {
                return uri_profiles;
            }
        }
    }

    Vec::new()
}

fn contains_proxy_scheme(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["vless://", "vmess://", "trojan://", "ss://", "hy2://", "hysteria2://", "socks://", "socks5://"]
        .iter()
        .any(|s| lower.contains(s))
}

fn parse_uri_lines(text: &str, subscription_id: Option<&str>) -> Vec<ServerProfile> {
    let mut profiles = Vec::new();
    for line in text.lines() {
        let candidate = line.trim().trim_start_matches('\u{feff}');
        if candidate.is_empty() || candidate.starts_with('#') || candidate.starts_with("//") {
            continue;
        }
        if let Ok(profile) = parse_profile_uri(candidate, subscription_id) {
            profiles.push(profile);
        }
    }
    profiles
}

fn looks_like_clash_yaml(text: &str) -> bool {
    text.lines().any(|l| l.trim_start().starts_with("proxies:"))
}

/// Extracts clean title, optional subtitle, and ISO country code (or `"AUTO"`) from Happ `remarks`.
pub fn parse_remarks(raw: &str) -> (String, Option<String>, Option<String>) {
    let mut lines = raw.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or("").trim();
    let subtitle = lines.next().map(str::to_string).filter(|s| !s.is_empty());

    // Extract 2-letter ISO code from Unicode Regional Indicator pairs (e.g. 🇩🇪 -> DE, 🇵🇱 -> PL).
    let mut indicators: Vec<char> = Vec::new();
    let mut cleaned = String::with_capacity(first.len());
    for ch in first.chars() {
        let code = ch as u32;
        if (0x1F1E6..=0x1F1FF).contains(&code) {
            let letter = char::from_u32(b'A' as u32 + (code - 0x1F1E6));
            if let Some(l) = letter {
                indicators.push(l);
            }
            continue;
        }
        // Strip variation selectors, ZWJ, and common emoji pictographs absent in Inter.
        if matches!(code, 0xFE0E | 0xFE0F | 0x200D | 0x1F504 | 0x1F3F3 | 0x1F3F4 | 0x26A1) {
            continue;
        }
        cleaned.push(ch);
    }

    let title = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();

    let lower = title.to_ascii_lowercase();
    let lower_utf = title.to_lowercase();
    let country_code = if lower_utf.contains("автовыбор") || lower.contains("auto") {
        Some("AUTO".to_string())
    } else if lower_utf.contains("умная маршрутизация") {
        Some("EU".to_string())
    } else if lower_utf.contains("белые списки") {
        Some("LTE".to_string())
    } else if indicators.len() >= 2 {
        Some(format!("{}{}", indicators[0], indicators[1]))
    } else {
        None
    };

    (title, subtitle, country_code)
}

fn parse_json_subscription(text: &str, subscription_id: Option<&str>) -> Vec<ServerProfile> {
    let Ok(val) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match val {
        Value::Object(map) => {
            let root_remarks = map.get("remarks").and_then(Value::as_str);
            if let Some(Value::Array(outbounds)) = map.get("outbounds") {
                let nodes: Vec<ServerProfile> = outbounds
                    .iter()
                    .filter_map(|ob| parse_outbound_json(ob, subscription_id))
                    .collect();
                if let Some(remarks) = root_remarks {
                    if let Some(grouped) = group_location_nodes(nodes, remarks) {
                        out.push(grouped);
                    }
                } else {
                    out.extend(nodes);
                }
            } else if let Some(p) = parse_outbound_json(&Value::Object(map), subscription_id) {
                out.push(p);
            }
        }
        Value::Array(items) => {
            for item in &items {
                if let Some(Value::Array(outbounds)) = item.get("outbounds") {
                    let nodes: Vec<ServerProfile> = outbounds
                        .iter()
                        .filter_map(|ob| parse_outbound_json(ob, subscription_id))
                        .collect();
                    if nodes.is_empty() {
                        continue;
                    }
                    if let Some(remarks) = item.get("remarks").and_then(Value::as_str) {
                        if let Some(grouped) = group_location_nodes(nodes, remarks) {
                            out.push(grouped);
                        }
                    } else {
                        out.extend(nodes);
                    }
                } else if let Some(p) = parse_outbound_json(item, subscription_id) {
                    out.push(p);
                }
            }
        }
        _ => {}
    }
    out
}

fn group_location_nodes(mut nodes: Vec<ServerProfile>, remarks: &str) -> Option<ServerProfile> {
    if nodes.is_empty() {
        return None;
    }
    let (clean_title, subtitle, country_code) = parse_remarks(remarks);
    let mut primary = nodes.remove(0);
    if !clean_title.is_empty() {
        primary.name = clean_title;
    }
    primary.subtitle = subtitle;
    primary.country_code = country_code;
    primary.balancer_nodes = nodes;
    Some(primary)
}

fn parse_outbound_json(ob: &Value, subscription_id: Option<&str>) -> Option<ServerProfile> {
    // Sing-box format uses `"type"`; Xray/V2Ray format uses `"protocol"`.
    if let Some(ob_type) = ob.get("type").and_then(Value::as_str) {
        return parse_singbox_outbound(ob, ob_type, subscription_id);
    }
    if let Some(proto) = ob.get("protocol").and_then(Value::as_str) {
        return parse_xray_outbound(ob, proto, subscription_id);
    }
    None
}

fn parse_singbox_outbound(
    ob: &Value,
    ob_type: &str,
    subscription_id: Option<&str>,
) -> Option<ServerProfile> {
    let kind = ob_type.to_ascii_lowercase();
    let protocol = match kind.as_str() {
        "vless" => Protocol::Vless,
        "vmess" => Protocol::Vmess,
        "trojan" => Protocol::Trojan,
        "shadowsocks" | "ss" => Protocol::Shadowsocks,
        "hysteria2" | "hy2" => Protocol::Hysteria2,
        "socks" | "socks5" => Protocol::Socks5,
        _ => return None, // Skip selector, urltest, direct, block, dns, etc.
    };

    let host = ob.get("server").and_then(Value::as_str)?.trim().to_string();
    let port = ob
        .get("server_port")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())?;
    if host.is_empty() || port == 0 {
        return None;
    }

    let name = ob
        .get("tag")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} {host}", protocol.label()));

    let auth = match protocol {
        Protocol::Vless | Protocol::Vmess => ob.get("uuid").and_then(Value::as_str)?.to_string(),
        Protocol::Trojan | Protocol::Shadowsocks | Protocol::Hysteria2 => {
            ob.get("password").and_then(Value::as_str).unwrap_or("").to_string()
        }
        Protocol::Socks5 => {
            let u = ob.get("username").and_then(Value::as_str).unwrap_or("");
            let p = ob.get("password").and_then(Value::as_str).unwrap_or("");
            if u.is_empty() {
                String::new()
            } else {
                format!("{u}:{p}")
            }
        }
    };

    let tls = ob.get("tls");
    let tls_enabled = tls
        .and_then(|t| t.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(protocol == Protocol::Hysteria2 || protocol == Protocol::Trojan);
    let reality = tls.and_then(|t| t.get("reality"));
    let reality_enabled = reality
        .and_then(|r| r.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let security = if reality_enabled {
        Security::Reality
    } else if tls_enabled {
        Security::Tls
    } else {
        Security::None
    };

    let sni = tls
        .and_then(|t| t.get("server_name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let allow_insecure = tls
        .and_then(|t| t.get("insecure"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let fp = tls
        .and_then(|t| t.get("utls"))
        .and_then(|u| u.get("fingerprint"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let alpn = tls
        .and_then(|t| t.get("alpn"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let pbk = reality
        .and_then(|r| r.get("public_key"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            ob.get("obfs")
                .and_then(|o| o.get("password"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    let sid = reality
        .and_then(|r| r.get("short_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let tr = ob.get("transport");
    let transport = parse_transport(tr.and_then(|t| t.get("type")).and_then(Value::as_str));
    let path = tr
        .and_then(|t| t.get("path").or_else(|| t.get("service_name")))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let host_header = tr
        .and_then(|t| t.get("headers"))
        .and_then(|h| h.get("Host"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let method = match protocol {
        Protocol::Shadowsocks => ob.get("method").and_then(Value::as_str).map(str::to_string),
        Protocol::Vmess => ob.get("security").and_then(Value::as_str).map(str::to_string),
        Protocol::Hysteria2 => ob
            .get("obfs")
            .and_then(|o| o.get("type"))
            .and_then(Value::as_str)
            .map(str::to_string),
        _ => None,
    };

    let flow = ob
        .get("flow")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut profile = ServerProfile {
        id: Uuid::new_v4().to_string(),
        name,
        protocol,
        host,
        port,
        auth,
        method,
        security,
        sni,
        pbk,
        sid,
        fp,
        flow,
        transport,
        path,
        host_header,
        alpn,
        allow_insecure,
        raw_uri: String::new(),
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
        last_ping_ms: None,
        subscription_id: subscription_id.map(str::to_string),
    };
    profile.raw_uri = synthesize_share_uri(&profile);
    Some(profile)
}

fn parse_xray_outbound(
    ob: &Value,
    proto_str: &str,
    subscription_id: Option<&str>,
) -> Option<ServerProfile> {
    let protocol = match proto_str.to_ascii_lowercase().as_str() {
        "vless" => Protocol::Vless,
        "vmess" => Protocol::Vmess,
        "trojan" => Protocol::Trojan,
        "shadowsocks" => Protocol::Shadowsocks,
        "socks" => Protocol::Socks5,
        _ => return None,
    };

    let settings = ob.get("settings")?;
    let (host, port, auth, method, flow) = match protocol {
        Protocol::Vless | Protocol::Vmess => {
            let vnext = settings.get("vnext")?.as_array()?.first()?;
            let user = vnext.get("users")?.as_array()?.first()?;
            (
                vnext.get("address")?.as_str()?.to_string(),
                u16::try_from(vnext.get("port")?.as_u64()?).ok()?,
                user.get("id")?.as_str()?.to_string(),
                user.get("security")
                    .or_else(|| user.get("encryption"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
                user.get("flow")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            )
        }
        Protocol::Trojan | Protocol::Shadowsocks | Protocol::Socks5 => {
            let srv = settings.get("servers")?.as_array()?.first()?;
            (
                srv.get("address")?.as_str()?.to_string(),
                u16::try_from(srv.get("port")?.as_u64()?).ok()?,
                srv.get("password").and_then(Value::as_str).unwrap_or("").to_string(),
                srv.get("method").and_then(Value::as_str).map(str::to_string),
                None,
            )
        }
        Protocol::Hysteria2 => return None,
    };

    let ss = ob.get("streamSettings");
    let security = parse_security(ss.and_then(|s| s.get("security")).and_then(Value::as_str));
    let transport = parse_transport(ss.and_then(|s| s.get("network")).and_then(Value::as_str));
    let sec_obj = match security {
        Security::Reality => ss.and_then(|s| s.get("realitySettings")),
        Security::Tls => ss.and_then(|s| s.get("tlsSettings")),
        Security::None => None,
    };
    let sni = sec_obj
        .and_then(|o| o.get("serverName"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let fp = sec_obj
        .and_then(|o| o.get("fingerprint"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let pbk = sec_obj
        .and_then(|o| o.get("publicKey"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let sid = sec_obj
        .and_then(|o| o.get("shortId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let allow_insecure = sec_obj
        .and_then(|o| o.get("allowInsecure"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let path = ss
        .and_then(|s| {
            s.get("wsSettings")
                .and_then(|w| w.get("path"))
                .or_else(|| s.get("grpcSettings").and_then(|g| g.get("serviceName")))
                .or_else(|| s.get("xhttpSettings").and_then(|x| x.get("path")))
        })
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let host_header = ss
        .and_then(|s| s.get("wsSettings"))
        .and_then(|w| w.get("headers"))
        .and_then(|h| h.get("Host"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let name = ob
        .get("tag")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} {host}", protocol.label()));

    let mut profile = ServerProfile {
        id: Uuid::new_v4().to_string(),
        name,
        protocol,
        host,
        port,
        auth,
        method,
        security,
        sni,
        pbk,
        sid,
        fp,
        flow,
        transport,
        path,
        host_header,
        alpn: Vec::new(),
        allow_insecure,
        raw_uri: String::new(),
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
        last_ping_ms: None,
        subscription_id: subscription_id.map(str::to_string),
    };
    profile.raw_uri = synthesize_share_uri(&profile);
    Some(profile)
}

/// Lightweight parser for Clash/Mihomo `proxies:` sections (supports flow and block YAML items).
fn parse_clash_yaml(text: &str, subscription_id: Option<&str>) -> Vec<ServerProfile> {
    let mut in_proxies = false;
    let mut proxies_indent: usize = 0;
    let mut current: Option<std::collections::HashMap<String, String>> = None;
    let mut out = Vec::new();

    let flush = |cur: &mut Option<std::collections::HashMap<String, String>>,
                 out: &mut Vec<ServerProfile>| {
        if let Some(map) = cur.take() {
            if let Some(p) = build_profile_from_clash_map(&map, subscription_id) {
                out.push(p);
            }
        }
    };

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.chars().take_while(|c| *c == ' ').count();

        if !in_proxies {
            if trimmed == "proxies:" {
                in_proxies = true;
                proxies_indent = indent;
            }
            continue;
        }

        if indent <= proxies_indent && !trimmed.starts_with('-') {
            flush(&mut current, &mut out);
            in_proxies = false;
            continue;
        }

        if let Some(after_dash) = trimmed.strip_prefix('-') {
            flush(&mut current, &mut out);
            let item = after_dash.trim();
            if item.starts_with('{') && item.ends_with('}') {
                let map = parse_clash_inline_map(&item[1..item.len() - 1]);
                if let Some(p) = build_profile_from_clash_map(&map, subscription_id) {
                    out.push(p);
                }
                continue;
            }
            let mut map = std::collections::HashMap::new();
            if let Some((k, v)) = item.split_once(':') {
                map.insert(k.trim().to_ascii_lowercase(), clean_yaml_val(v));
            }
            current = Some(map);
        } else if let Some(map) = current.as_mut() {
            if let Some((k, v)) = trimmed.split_once(':') {
                map.insert(k.trim().to_ascii_lowercase(), clean_yaml_val(v));
            }
        }
    }
    flush(&mut current, &mut out);
    out
}

fn parse_clash_inline_map(inner: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let mut token = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';
    let mut depth = 0i32;

    let mut pairs = Vec::new();
    for ch in inner.chars() {
        match ch {
            '"' | '\'' if !in_quotes => {
                in_quotes = true;
                quote_char = ch;
                token.push(ch);
            }
            c if in_quotes && c == quote_char => {
                in_quotes = false;
                token.push(ch);
            }
            '{' | '[' if !in_quotes => {
                depth += 1;
                token.push(ch);
            }
            '}' | ']' if !in_quotes => {
                depth = (depth - 1).max(0);
                token.push(ch);
            }
            ',' if !in_quotes && depth == 0 => {
                pairs.push(std::mem::take(&mut token));
            }
            _ => token.push(ch),
        }
    }
    if !token.trim().is_empty() {
        pairs.push(token);
    }
    for pair in pairs {
        if let Some((k, v)) = pair.split_once(':') {
            map.insert(k.trim().to_ascii_lowercase(), clean_yaml_val(v));
        }
    }
    map
}

fn clean_yaml_val(raw: &str) -> String {
    let trimmed = raw.trim();
    if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        return trimmed[1..trimmed.len() - 1].to_string();
    }
    trimmed.to_string()
}

fn build_profile_from_clash_map(
    map: &std::collections::HashMap<String, String>,
    subscription_id: Option<&str>,
) -> Option<ServerProfile> {
    let kind = map.get("type")?.to_ascii_lowercase();
    let protocol = match kind.as_str() {
        "vless" => Protocol::Vless,
        "vmess" => Protocol::Vmess,
        "trojan" => Protocol::Trojan,
        "ss" | "shadowsocks" => Protocol::Shadowsocks,
        "hysteria2" | "hy2" => Protocol::Hysteria2,
        "socks5" | "socks" => Protocol::Socks5,
        _ => return None,
    };

    let host = map.get("server")?.trim().to_string();
    let port = map.get("port")?.parse::<u16>().ok()?;
    let name = map
        .get("name")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{} {host}", protocol.label()));

    let auth = match protocol {
        Protocol::Vless | Protocol::Vmess => map.get("uuid")?.clone(),
        Protocol::Trojan | Protocol::Shadowsocks | Protocol::Hysteria2 => {
            map.get("password").cloned().unwrap_or_default()
        }
        Protocol::Socks5 => {
            let u = map.get("username").map(String::as_str).unwrap_or("");
            let p = map.get("password").map(String::as_str).unwrap_or("");
            if u.is_empty() { String::new() } else { format!("{u}:{p}") }
        }
    };

    let pbk = map.get("public-key").cloned();
    let sid = map.get("short-id").cloned();
    let tls_flag = map
        .get("tls")
        .map(|s| s.eq_ignore_ascii_case("true"))
        .unwrap_or(protocol == Protocol::Trojan || protocol == Protocol::Hysteria2);
    let security = if pbk.is_some() {
        Security::Reality
    } else if tls_flag {
        Security::Tls
    } else {
        Security::None
    };

    let sni = map
        .get("servername")
        .or_else(|| map.get("sni"))
        .cloned()
        .filter(|s| !s.is_empty());
    let fp = map.get("client-fingerprint").cloned().filter(|s| !s.is_empty());
    let flow = map.get("flow").cloned().filter(|s| !s.is_empty());
    let transport = parse_transport(map.get("network").map(String::as_str));
    let method = map
        .get("cipher")
        .or_else(|| map.get("obfs"))
        .cloned()
        .filter(|s| !s.is_empty());
    let allow_insecure = map
        .get("skip-cert-verify")
        .map(|s| s.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let mut profile = ServerProfile {
        id: Uuid::new_v4().to_string(),
        name,
        protocol,
        host,
        port,
        auth,
        method,
        security,
        sni,
        pbk,
        sid,
        fp,
        flow,
        transport,
        path: map.get("path").cloned(),
        host_header: map.get("host").cloned(),
        alpn: Vec::new(),
        allow_insecure,
        raw_uri: String::new(),
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
        last_ping_ms: None,
        subscription_id: subscription_id.map(str::to_string),
    };
    profile.raw_uri = synthesize_share_uri(&profile);
    Some(profile)
}

fn synthesize_share_uri(p: &ServerProfile) -> String {
    let encoded_name = p.name.replace(' ', "%20");
    match p.protocol {
        Protocol::Vless => {
            let mut q = vec![format!("type={}", p.transport.label().to_ascii_lowercase())];
            match p.security {
                Security::Reality => q.push("security=reality".to_string()),
                Security::Tls => q.push("security=tls".to_string()),
                Security::None => q.push("security=none".to_string()),
            }
            if let Some(sni) = &p.sni { q.push(format!("sni={sni}")); }
            if let Some(fp) = &p.fp { q.push(format!("fp={fp}")); }
            if let Some(pbk) = &p.pbk { q.push(format!("pbk={pbk}")); }
            if let Some(sid) = &p.sid { q.push(format!("sid={sid}")); }
            if let Some(flow) = &p.flow { q.push(format!("flow={flow}")); }
            if let Some(path) = &p.path { q.push(format!("path={path}")); }
            format!("vless://{}@{}:{}?{}#{encoded_name}", p.auth, p.host, p.port, q.join("&"))
        }
        Protocol::Trojan => {
            let sni = p.sni.as_deref().unwrap_or(&p.host);
            format!("trojan://{}@{}:{}?sni={sni}#{encoded_name}", p.auth, p.host, p.port)
        }
        Protocol::Shadowsocks => {
            let method = p.method.as_deref().unwrap_or("aes-256-gcm");
            let userinfo = URL_SAFE_NO_PAD.encode(format!("{method}:{}", p.auth));
            format!("ss://{userinfo}@{}:{}#{encoded_name}", p.host, p.port)
        }
        Protocol::Hysteria2 => {
            let sni = p.sni.as_deref().unwrap_or(&p.host);
            format!("hy2://{}@{}:{}?sni={sni}#{encoded_name}", p.auth, p.host, p.port)
        }
        Protocol::Vmess => {
            let payload = serde_json::json!({
                "v": "2",
                "ps": p.name,
                "add": p.host,
                "port": p.port.to_string(),
                "id": p.auth,
                "net": p.transport.label().to_ascii_lowercase(),
                "tls": if matches!(p.security, Security::Tls) { "tls" } else { "" },
                "sni": p.sni.as_deref().unwrap_or(""),
                "path": p.path.as_deref().unwrap_or(""),
            });
            format!("vmess://{}", STANDARD.encode(payload.to_string()))
        }
        Protocol::Socks5 => {
            if p.auth.is_empty() {
                format!("socks5://{}:{}#{encoded_name}", p.host, p.port)
            } else {
                format!("socks5://{}@{}:{}#{encoded_name}", p.auth, p.host, p.port)
            }
        }
    }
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
        "xhttp" | "splithttp" | "httpupgrade" => Transport::Xhttp,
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

fn sanitize_raw_uri(raw: &str) -> String {
    // Allow unencoded spaces or unicode inside the `#fragment` display label.
    if let Some((head, frag)) = raw.split_once('#') {
        format!("{head}#{}", frag.replace(' ', "%20"))
    } else {
        raw.to_string()
    }
}

fn parse_vless(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(&sanitize_raw_uri(raw))?;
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
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_trojan(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(&sanitize_raw_uri(raw))?;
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
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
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
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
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
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_hysteria2(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(&sanitize_raw_uri(raw))?;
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
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
        last_ping_ms: None,
        subscription_id: None,
    })
}

fn parse_socks5(raw: &str) -> Result<ServerProfile, CoreError> {
    let url = Url::parse(&sanitize_raw_uri(raw))?;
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
        subtitle: None,
        country_code: None,
        balancer_nodes: Vec::new(),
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
        let uri = "vless://11111111-2222-3333-4444-555555555555@de.example.com:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=www.cloudflare.com&fp=chrome&pbk=PUBKEY123&sid=a1b2&type=tcp#DE Fast";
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
    fn parses_base64_subscription_body_with_bom() {
        let raw = "trojan://pw@a.com:443#A\nss://YWVzLTI1Ni1nY206cHc@b.com:8388#B\n";
        let b64 = format!("\u{feff}{}", STANDARD.encode(raw));
        let list = parse_subscription_body(&b64, Some("s1"));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].subscription_id.as_deref(), Some("s1"));
    }

    #[test]
    fn parses_singbox_json_subscription() {
        let body = r#"{
            "outbounds": [
                { "type": "selector", "tag": "auto", "outbounds": ["nl"] },
                {
                    "type": "vless",
                    "tag": "NL Reality",
                    "server": "nl.example.com",
                    "server_port": 443,
                    "uuid": "11111111-2222-3333-4444-555555555555",
                    "flow": "xtls-rprx-vision",
                    "tls": {
                        "enabled": true,
                        "server_name": "yahoo.com",
                        "utls": { "enabled": true, "fingerprint": "chrome" },
                        "reality": { "enabled": true, "public_key": "PK1", "short_id": "aa11" }
                    }
                }
            ]
        }"#;
        let list = parse_subscription_body(body, Some("sb1"));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "NL Reality");
        assert_eq!(list[0].security, Security::Reality);
        assert_eq!(list[0].pbk.as_deref(), Some("PK1"));
        assert!(list[0].raw_uri.starts_with("vless://"));
    }

    #[test]
    fn parses_xray_json_subscription() {
        let body = r#"{
            "outbounds": [
                {
                    "tag": "DE Xray",
                    "protocol": "vless",
                    "settings": {
                        "vnext": [{
                            "address": "de.example.com",
                            "port": 8443,
                            "users": [{ "id": "11111111-2222-3333-4444-555555555555", "encryption": "none", "flow": "xtls-rprx-vision" }]
                        }]
                    },
                    "streamSettings": {
                        "network": "tcp",
                        "security": "reality",
                        "realitySettings": { "serverName": "dl.google.com", "fingerprint": "chrome", "publicKey": "XPK", "shortId": "01" }
                    }
                }
            ]
        }"#;
        let list = parse_subscription_body(body, None);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "DE Xray");
        assert_eq!(list[0].port, 8443);
        assert_eq!(list[0].pbk.as_deref(), Some("XPK"));
    }

    #[test]
    fn parses_clash_yaml_flow_and_block() {
        let yaml = r#"
proxies:
  - { name: "Finland Flow", type: vless, server: fi.example.com, port: 443, uuid: 11111111-2222-3333-4444-555555555555, tls: true, servername: cloudflare.com, client-fingerprint: chrome }
  - name: "Poland Block"
    type: trojan
    server: pl.example.com
    port: 443
    password: secret
    sni: pl.example.com
proxy-groups:
  - name: AUTO
"#;
        let list = parse_subscription_body(yaml, None);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Finland Flow");
        assert_eq!(list[0].protocol, Protocol::Vless);
        assert_eq!(list[1].name, "Poland Block");
        assert_eq!(list[1].protocol, Protocol::Trojan);
    }

    #[test]
    fn parses_happ_xray_json_array_with_remarks_and_balancers() {
        let body = r#"[
            {
                "remarks": "🇵🇱 Польша\nАльтернативное подключение",
                "outbounds": [
                    { "tag": "proxy", "protocol": "vless", "settings": { "vnext": [{ "address": "pl1.example.com", "port": 443, "users": [{ "id": "11111111-2222-3333-4444-555555555555" }] }] }, "streamSettings": { "network": "tcp", "security": "reality", "realitySettings": { "serverName": "a.com", "publicKey": "PK1" } } },
                    { "tag": "proxy-2", "protocol": "vless", "settings": { "vnext": [{ "address": "pl2.example.com", "port": 443, "users": [{ "id": "11111111-2222-3333-4444-555555555555" }] }] } },
                    { "tag": "proxy-3", "protocol": "vless", "settings": { "vnext": [{ "address": "pl3.example.com", "port": 443, "users": [{ "id": "11111111-2222-3333-4444-555555555555" }] }] } },
                    { "tag": "direct", "protocol": "freedom" },
                    { "tag": "block", "protocol": "blackhole" }
                ]
            },
            {
                "remarks": "🇸🇴Автовыбор 🔄",
                "outbounds": [
                    { "tag": "proxy", "protocol": "vless", "settings": { "vnext": [{ "address": "auto1.example.com", "port": 443, "users": [{ "id": "11111111-2222-3333-4444-555555555555" }] }] } },
                    { "tag": "proxy-2", "protocol": "vless", "settings": { "vnext": [{ "address": "auto2.example.com", "port": 443, "users": [{ "id": "11111111-2222-3333-4444-555555555555" }] }] } }
                ]
            }
        ]"#;
        let list = parse_subscription_body(body, Some("sub-happ"));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Польша");
        assert_eq!(list[0].subtitle.as_deref(), Some("Альтернативное подключение"));
        assert_eq!(list[0].country_code.as_deref(), Some("PL"));
        assert_eq!(list[0].balancer_nodes.len(), 2);
        assert_eq!(list[1].name, "Автовыбор");
        assert_eq!(list[1].country_code.as_deref(), Some("AUTO"));
        assert_eq!(list[1].balancer_nodes.len(), 1);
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

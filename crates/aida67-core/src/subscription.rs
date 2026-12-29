//! Async subscription fetcher supporting Happ, Remnawave, Marzban, Hiddify, Sing-box, and Clash panels.

use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use crate::error::CoreError;
use crate::models::{ServerProfile, Subscription};
use crate::parser::{
    decode_base64_lenient, parse_profile_uri, parse_subscription_body, parse_subscription_title,
    parse_userinfo_header,
};
use crate::share::{decode_deep_link, ShareKind};

/// Ordered User-Agent negotiation sequence used when panels tailor output format per client.
const SUBSCRIPTION_USER_AGENTS: &[&str] = &[
    "Happ/2.4.0",
    "v2rayNG/1.9.16",
    "Hiddify/2.5.7",
    "sing-box/1.11.0",
    "clash-verge/v2.0.0",
];

/// Result of importing a URL, deep link, wrapper URI, or single server URI.
#[derive(Debug, Clone)]
pub enum ImportOutcome {
    /// Subscription fetched and parsed.
    Subscription {
        /// Subscription metadata.
        subscription: Subscription,
        /// Parsed server profiles.
        profiles: Vec<ServerProfile>,
    },
    /// Single standalone proxy URI parsed.
    Profile(ServerProfile),
}

/// Unwraps client-specific wrapper URIs (`happ://add/`, `v2raytun://import/`, `hiddify://import/`, `sub://`).
pub fn unwrap_subscription_link(input: &str) -> String {
    let trimmed = input.trim();
    for prefix in [
        "happ://add/",
        "happ://import/",
        "v2raytun://import/",
        "hiddify://import/",
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim().to_string();
        }
    }
    if let Some(encoded) = trimmed.strip_prefix("sub://") {
        let token = encoded.split('#').next().unwrap_or(encoded);
        if let Ok(bytes) = decode_base64_lenient(token) {
            if let Ok(url) = String::from_utf8(bytes) {
                let u = url.trim();
                if u.starts_with("http://") || u.starts_with("https://") {
                    return u.to_string();
                }
            }
        }
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        let scheme = parsed.scheme().to_ascii_lowercase();
        if matches!(scheme.as_str(), "happ" | "v2raytun" | "v2rayng" | "hiddify") {
            if let Some((_, val)) = parsed
                .query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case("url"))
            {
                let v = val.trim();
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
    }
    trimmed.to_string()
}

/// Fetches a subscription URL, sending Happ-compatible device headers and retrying with
/// alternative client User-Agents when a panel returns HTML or an unrecognized payload.
pub async fn fetch_subscription(
    url: &str,
    existing_id: Option<&str>,
    title_override: Option<&str>,
) -> Result<(Subscription, Vec<ServerProfile>), CoreError> {
    let unwrapped = unwrap_subscription_link(url);
    let trimmed = unwrapped.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(CoreError::InvalidFormat(format!(
            "ссылка подписки должна начинаться с http:// или https://: {trimmed}"
        )));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()?;

    let sub_id = existing_id
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let hwid = device_hwid();
    let os_name = if cfg!(target_os = "android") {
        "Android"
    } else {
        "Linux"
    };

    let mut saw_html = false;
    let mut last_status = None;
    let mut last_err: Option<CoreError> = None;

    for ua in SUBSCRIPTION_USER_AGENTS {
        let resp = match client
            .get(trimmed)
            .header("User-Agent", *ua)
            .header("Accept", "*/*")
            .header("x-hwid", &hwid)
            .header("x-device-os", os_name)
            .header("x-ver-os", "14")
            .header("x-device-model", "AIDA67")
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(CoreError::Http(e));
                continue;
            }
        };

        last_status = Some(resp.status());
        if !resp.status().is_success() {
            continue;
        }

        let userinfo = resp
            .headers()
            .get("subscription-userinfo")
            .and_then(|v| v.to_str().ok())
            .map(parse_userinfo_header)
            .unwrap_or_default();

        let header_title = resp
            .headers()
            .get("profile-title")
            .and_then(|v| v.to_str().ok())
            .and_then(parse_subscription_title);

        let announce = resp
            .headers()
            .get("announce")
            .and_then(|v| v.to_str().ok())
            .and_then(parse_subscription_title);

        let body = match resp.text().await {
            Ok(t) => t,
            Err(e) => {
                last_err = Some(CoreError::Http(e));
                continue;
            }
        };

        if looks_like_html(&body) {
            saw_html = true;
            continue;
        }

        let profiles = parse_subscription_body(&body, Some(&sub_id));
        if profiles.is_empty() {
            continue;
        }

        let fallback_title = url::Url::parse(trimmed)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "Подписка AIDA67".to_string());

        let title = title_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or(header_title)
            .unwrap_or(fallback_title);

        let profile_ids = profiles.iter().map(|p| p.id.clone()).collect();
        let sub = Subscription {
            id: sub_id,
            title,
            url: trimmed.to_string(),
            upload_bytes: userinfo.upload,
            download_bytes: userinfo.download,
            total_bytes: userinfo.total,
            expire_ts: userinfo.expire,
            updated_at: Utc::now().timestamp(),
            profile_ids,
            announce,
        };
        return Ok((sub, profiles));
    }

    if let Some(err) = last_err {
        if last_status.is_none() {
            return Err(err);
        }
    }

    if saw_html {
        return Err(CoreError::InvalidFormat(
            "сервер вернул HTML-страницу вместо подписки — проверьте ссылку (может требоваться ключ или зашифрованная подписка Happ)"
                .to_string(),
        ));
    }

    if let Some(code) = last_status {
        if !code.is_success() {
            return Err(CoreError::InvalidFormat(format!(
                "сервер подписки ответил кодом HTTP {code}"
            )));
        }
    }

    Err(CoreError::InvalidFormat(
        "ответ подписки не содержит поддерживаемых серверов (VLESS/VMess/Trojan/SS/Hy2, Sing-box JSON или Clash YAML)"
            .to_string(),
    ))
}

fn looks_like_html(body: &str) -> bool {
    let head: String = body
        .trim_start_matches('\u{feff}')
        .trim_start()
        .chars()
        .take(64)
        .collect::<String>()
        .to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html") || head.starts_with("<head")
}

fn device_hwid() -> String {
    // Deterministic 16-char hex ID per host/user so panels with device limits count this machine consistently.
    let seed = format!(
        "aida67-{}-{}",
        std::env::var("USER").unwrap_or_default(),
        std::env::var("HOME").unwrap_or_default()
    );
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Imports any supported user input: `aida67://...`, share web URL, `happ://add/...`,
/// `v2raytun://import/...`, `sub://...`, `https://...` subscription, or a single proxy URI.
pub async fn import_any(input: &str) -> Result<ImportOutcome, CoreError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidFormat("пустая ссылка для импорта".to_string()));
    }

    if trimmed.starts_with("aida67://") || trimmed.contains("#share=") {
        let payload = decode_deep_link(trimmed)?;
        return match payload.kind {
            ShareKind::Sub => {
                let (subscription, profiles) =
                    fetch_subscription(&payload.url, None, Some(&payload.title)).await?;
                Ok(ImportOutcome::Subscription {
                    subscription,
                    profiles,
                })
            }
            ShareKind::Uri => {
                let mut profile = parse_profile_uri(&payload.url, None)?;
                if !payload.title.trim().is_empty() {
                    profile.name = payload.title;
                }
                Ok(ImportOutcome::Profile(profile))
            }
        };
    }

    let unwrapped = unwrap_subscription_link(trimmed);
    if unwrapped.starts_with("http://") || unwrapped.starts_with("https://") {
        let (subscription, profiles) = fetch_subscription(&unwrapped, None, None).await?;
        return Ok(ImportOutcome::Subscription {
            subscription,
            profiles,
        });
    }

    let profile = parse_profile_uri(&unwrapped, None)?;
    Ok(ImportOutcome::Profile(profile))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine as _;

    #[test]
    fn unwraps_happ_v2raytun_hiddify_and_sub_links() {
        assert_eq!(
            unwrap_subscription_link("happ://add/https://panel.example.com/sub/123"),
            "https://panel.example.com/sub/123"
        );
        assert_eq!(
            unwrap_subscription_link("v2raytun://import/https://panel.example.com/abc"),
            "https://panel.example.com/abc"
        );
        assert_eq!(
            unwrap_subscription_link("hiddify://import/https://panel.example.com/xyz"),
            "https://panel.example.com/xyz"
        );
        let b64 = URL_SAFE_NO_PAD.encode("https://panel.example.com/b64");
        assert_eq!(
            unwrap_subscription_link(&format!("sub://{b64}#Name")),
            "https://panel.example.com/b64"
        );
    }

    #[test]
    fn detects_html_error_pages() {
        assert!(looks_like_html("<!DOCTYPE html><html><body>hi</body></html>"));
        assert!(looks_like_html("\u{feff}  <html>"));
        assert!(!looks_like_html("vless://111@host:443#test"));
    }
}

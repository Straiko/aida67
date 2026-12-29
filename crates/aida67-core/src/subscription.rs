//! Async subscription fetcher and universal import helper.

use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use crate::error::CoreError;
use crate::models::{ServerProfile, Subscription};
use crate::parser::{
    parse_profile_uri, parse_subscription_body, parse_subscription_title, parse_userinfo_header,
};
use crate::share::{decode_deep_link, ShareKind};

const USER_AGENT: &str = "AIDA67/0.1 (Happ-compatible; Rust)";

/// Result of importing a URL, deep link, or single server URI.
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

/// Fetches a subscription URL and parses its profiles and Happ-compatible headers.
pub async fn fetch_subscription(
    url: &str,
    existing_id: Option<&str>,
    title_override: Option<&str>,
) -> Result<(Subscription, Vec<ServerProfile>), CoreError> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(CoreError::InvalidFormat(format!(
            "subscription URL must start with http:// or https://: {trimmed}"
        )));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build()?;

    let resp = client.get(trimmed).send().await?.error_for_status()?;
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

    let body = resp.text().await?;
    let sub_id = existing_id
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let profiles = parse_subscription_body(&body, Some(&sub_id));
    if profiles.is_empty() {
        return Err(CoreError::InvalidFormat(
            "subscription response contains no valid server URIs".to_string(),
        ));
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
    };

    Ok((sub, profiles))
}

/// Imports any supported user input: `aida67://...`, share web URL, `https://...` subscription,
/// or a single proxy URI (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `socks5://`).
pub async fn import_any(input: &str) -> Result<ImportOutcome, CoreError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidFormat("empty import input".to_string()));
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

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let (subscription, profiles) = fetch_subscription(trimmed, None, None).await?;
        return Ok(ImportOutcome::Subscription {
            subscription,
            profiles,
        });
    }

    let profile = parse_profile_uri(trimmed, None)?;
    Ok(ImportOutcome::Profile(profile))
}

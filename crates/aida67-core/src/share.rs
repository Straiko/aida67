//! Privacy-preserving subscription sharing via GitHub Pages `#share=` fragments and `aida67://` deep links.
//!
//! Putting the payload inside the URL `#fragment` prevents browsers from sending private
//! subscription URLs to GitHub Pages servers or HTTP access logs.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::CoreError;
use crate::parser::decode_base64_lenient;

/// Canonical GitHub Pages landing URL used in one-click share links.
pub const SITE_BASE_URL: &str = "https://straiko.github.io/aida67/";
/// Custom URI scheme registered by Android and Linux desktop apps.
pub const DEEP_LINK_SCHEME: &str = "aida67";

/// Type of resource shared by a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareKind {
    /// Subscription feed URL.
    Sub,
    /// Single proxy URI (`vless://`, `trojan://`, etc.).
    Uri,
}

/// JSON payload encoded into `#share=<base64url>` and `aida67://share/<base64url>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharePayload {
    /// Payload schema version.
    pub v: u8,
    /// Friendly display title shown on the landing page and import toast.
    pub title: String,
    /// Resource kind (`sub` or `uri`).
    pub kind: ShareKind,
    /// Subscription URL or single proxy URI.
    pub url: String,
}

impl SharePayload {
    /// Builds a payload for sharing a subscription feed URL.
    pub fn subscription(title: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            v: 1,
            title: title.into(),
            kind: ShareKind::Sub,
            url: url.into(),
        }
    }

    /// Builds a payload for sharing a single server URI.
    pub fn profile_uri(title: impl Into<String>, uri: impl Into<String>) -> Self {
        Self {
            v: 1,
            title: title.into(),
            kind: ShareKind::Uri,
            url: uri.into(),
        }
    }

    /// Encodes this payload into compact URL-safe base64 without padding.
    pub fn encode_token(&self) -> Result<String, CoreError> {
        let json = serde_json::to_vec(self)?;
        Ok(URL_SAFE_NO_PAD.encode(json))
    }

    /// Decodes a base64url token back into a [`SharePayload`].
    pub fn decode_token(token: &str) -> Result<Self, CoreError> {
        let bytes = decode_base64_lenient(token)?;
        let payload: Self = serde_json::from_slice(&bytes)?;
        if payload.url.trim().is_empty() {
            return Err(CoreError::InvalidShareLink("empty target url".to_string()));
        }
        Ok(payload)
    }
}

/// Creates a shareable GitHub Pages link (`https://straiko.github.io/aida67/#share=<token>`).
pub fn encode_share_url(payload: &SharePayload) -> Result<String, CoreError> {
    let token = payload.encode_token()?;
    Ok(format!("{SITE_BASE_URL}#share={token}"))
}

/// Creates an app deep link (`aida67://share/<token>`).
pub fn encode_deep_link(payload: &SharePayload) -> Result<String, CoreError> {
    let token = payload.encode_token()?;
    Ok(format!("{DEEP_LINK_SCHEME}://share/{token}"))
}

/// Decodes `aida67://share/<token>`, `aida67://import?url=...&name=...`, or
/// `https://straiko.github.io/aida67/#share=<token>`.
pub fn decode_deep_link(input: &str) -> Result<SharePayload, CoreError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidShareLink("empty input".to_string()));
    }

    if let Some(after_hash) = trimmed.split("#share=").nth(1) {
        let token = after_hash.split('&').next().unwrap_or(after_hash).trim();
        return SharePayload::decode_token(token);
    }

    let url = Url::parse(trimmed)?;
    if url.scheme().eq_ignore_ascii_case(DEEP_LINK_SCHEME) {
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        if host == "share" {
            let token = url.path().trim_matches('/');
            if token.is_empty() {
                return Err(CoreError::InvalidShareLink("missing token in aida67://share/".to_string()));
            }
            return SharePayload::decode_token(token);
        }
        if host == "import" {
            let target = url
                .query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case("url"))
                .map(|(_, v)| v.into_owned())
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| CoreError::InvalidShareLink("missing url param in aida67://import".to_string()))?;
            let title = url
                .query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case("name") || k.eq_ignore_ascii_case("title"))
                .map(|(_, v)| v.into_owned())
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "Подписка AIDA67".to_string());
            let kind = if target.starts_with("http://") || target.starts_with("https://") {
                ShareKind::Sub
            } else {
                ShareKind::Uri
            };
            return Ok(SharePayload {
                v: 1,
                title,
                kind,
                url: target,
            });
        }
    }

    Err(CoreError::InvalidShareLink(format!("unsupported share link: {trimmed}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_url_and_deep_link_roundtrip() {
        let original = SharePayload::subscription("Моя подписка 67", "https://sub.example.com/abc?token=1");
        let web_url = encode_share_url(&original).unwrap();
        assert!(web_url.starts_with("https://straiko.github.io/aida67/#share="));
        assert!(!web_url.contains("sub.example.com"));

        let from_web = decode_deep_link(&web_url).unwrap();
        assert_eq!(from_web, original);

        let deep_link = encode_deep_link(&original).unwrap();
        assert!(deep_link.starts_with("aida67://share/"));
        let from_app = decode_deep_link(&deep_link).unwrap();
        assert_eq!(from_app, original);
    }

    #[test]
    fn import_query_deep_link_parses_url_and_name() {
        let link = "aida67://import?url=https%3A%2F%2Fexample.com%2Fsub&name=Turbo";
        let payload = decode_deep_link(link).unwrap();
        assert_eq!(payload.kind, ShareKind::Sub);
        assert_eq!(payload.title, "Turbo");
        assert_eq!(payload.url, "https://example.com/sub");
    }

    #[test]
    fn rejects_invalid_share_links() {
        assert!(decode_deep_link("https://example.com/no-share").is_err());
        assert!(decode_deep_link("aida67://share/").is_err());
    }
}

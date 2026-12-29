//! Core domain types, URI parsers, smart RU bypass rules, sharing links, and persistence.

pub mod bypass;
pub mod error;
pub mod models;
pub mod parser;
pub mod ping;
pub mod share;
pub mod storage;
pub mod subscription;

pub use bypass::{
    BypassCategoryId, BypassCategoryPreset, BypassConfig, BypassDecision, DEFAULT_RU_PRESETS,
    RuAppPreset,
};
pub use error::CoreError;
pub use models::{
    AppState, EnginePreference, Protocol, RoutingMode, Security, ServerProfile, Subscription,
    Transport,
};
pub use parser::{parse_profile_uri, parse_subscription_body, parse_subscription_title, parse_userinfo_header};
pub use ping::{pick_fastest, ping_profiles, ping_single_tcp};
pub use share::{
    decode_deep_link, encode_deep_link, encode_share_url, ShareKind, SharePayload, SITE_BASE_URL,
};
pub use storage::{default_config_dir, load_state, save_state};
pub use subscription::{fetch_subscription, import_any, ImportOutcome};

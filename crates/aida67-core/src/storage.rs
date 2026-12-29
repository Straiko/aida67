//! Atomic JSON persistence for [`AppState`].

use std::path::{Path, PathBuf};

use crate::error::CoreError;
use crate::models::AppState;

const STATE_FILE_NAME: &str = "state.json";

/// Resolves the default platform configuration directory (`~/.config/aida67` on Linux).
pub fn default_config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("aida67");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("aida67");
    }
    PathBuf::from(".aida67")
}

/// Loads `state.json` from `config_dir`, returning [`AppState::default`] when absent.
pub fn load_state(config_dir: &Path) -> Result<AppState, CoreError> {
    let path = config_dir.join(STATE_FILE_NAME);
    if !path.exists() {
        return Ok(AppState::default());
    }
    let content = std::fs::read_to_string(&path)?;
    let state: AppState = serde_json::from_str(&content)?;
    Ok(state)
}

/// Writes `state.json` atomically using a sibling temporary file + rename.
pub fn save_state(config_dir: &Path, state: &AppState) -> Result<(), CoreError> {
    std::fs::create_dir_all(config_dir)?;
    let target = config_dir.join(STATE_FILE_NAME);
    let tmp = config_dir.join(format!("{STATE_FILE_NAME}.tmp"));
    let json = serde_json::to_string_pretty(state)?;
    std::fs::write(&tmp, json.as_bytes())?;
    std::fs::rename(&tmp, &target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::RoutingMode;

    #[test]
    fn save_and_load_roundtrip_preserves_state() {
        let dir = std::env::temp_dir().join(format!("aida67-storage-test-{}", uuid::Uuid::new_v4()));
        let mut state = AppState::default();
        state.routing_mode = RoutingMode::SmartBypass;
        state.local_socks_port = 11808;

        save_state(&dir, &state).unwrap();
        let loaded = load_state(&dir).unwrap();
        assert_eq!(loaded, state);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

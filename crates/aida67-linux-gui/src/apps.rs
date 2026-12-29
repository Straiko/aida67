//! Scans installed Linux desktop applications for the visual per-app bypass picker.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Lightweight descriptor for an installed Linux desktop application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopApp {
    /// Localized display name from `.desktop`.
    pub name: String,
    /// Process / binary basename matched in `/proc/<pid>/comm` and sing-box `process_name`.
    pub binary: String,
}

/// Scans installed desktop applications (`.desktop` on Linux, Start Menu / Program Files on Windows).
pub fn scan_installed_apps() -> Vec<DesktopApp> {
    #[cfg(target_os = "windows")]
    {
        return scan_windows_apps();
    }
    #[cfg(not(target_os = "windows"))]
    {
        scan_linux_apps()
    }
}

#[cfg(target_os = "windows")]
fn scan_windows_apps() -> Vec<DesktopApp> {
    let mut by_binary: BTreeMap<String, DesktopApp> = BTreeMap::new();
    let presets = [
        ("Google Chrome", "chrome.exe"),
        ("Mozilla Firefox", "firefox.exe"),
        ("Microsoft Edge", "msedge.exe"),
        ("Opera", "opera.exe"),
        ("Яндекс Браузер", "browser.exe"),
        ("Telegram Desktop", "Telegram.exe"),
        ("Discord", "Discord.exe"),
        ("Steam", "steam.exe"),
        ("Spotify", "Spotify.exe"),
    ];
    for (name, bin) in presets {
        by_binary.insert(
            bin.to_string(),
            DesktopApp {
                name: name.to_string(),
                binary: bin.to_string(),
            },
        );
    }
    let mut out: Vec<DesktopApp> = by_binary.into_values().collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[cfg(not(target_os = "windows"))]
fn scan_linux_apps() -> Vec<DesktopApp> {
    let mut dirs = vec![PathBuf::from("/usr/share/applications")];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }

    let mut by_binary: BTreeMap<String, DesktopApp> = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(app) = parse_desktop_file(&path) {
                if app.binary == "aida67-gui" || app.binary == "aida67-cli" {
                    continue;
                }
                by_binary.entry(app.binary.clone()).or_insert(app);
            }
        }
    }

    let mut out: Vec<DesktopApp> = by_binary.into_values().collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn parse_desktop_file(path: &std::path::Path) -> Option<DesktopApp> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name: Option<String> = None;
    let mut name_ru: Option<String> = None;
    let mut exec_raw: Option<String> = None;
    let mut no_display = false;

    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_entry = t == "[Desktop Entry]";
            continue;
        }
        if !in_entry || t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(v) = t.strip_prefix("Name[ru]=") {
            name_ru = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("Name=") {
            name = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("Exec=") {
            exec_raw = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("NoDisplay=") {
            no_display = v.trim().eq_ignore_ascii_case("true");
        }
    }

    if no_display {
        return None;
    }
    let display_name = name_ru.or(name)?;
    let exec_line = exec_raw?;
    let binary = extract_binary_name(&exec_line)?;
    Some(DesktopApp {
        name: display_name,
        binary,
    })
}

fn extract_binary_name(exec_line: &str) -> Option<String> {
    // Skip leading env assignments (e.g. `env FOO=bar /usr/bin/app %U`).
    for token in exec_line.split_whitespace() {
        if token == "env" || token.contains('=') || token.starts_with('%') {
            continue;
        }
        let cleaned = token.trim_matches('"').trim_matches('\'');
        let base = cleaned.rsplit('/').next().unwrap_or(cleaned);
        if !base.is_empty() {
            return Some(base.to_string());
        }
    }
    None
}

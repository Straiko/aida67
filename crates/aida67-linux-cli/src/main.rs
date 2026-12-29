//! Command-line client and `aida67://` protocol handler for Linux.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use aida67_core::{
    default_config_dir, encode_deep_link, encode_share_url, import_any, load_state, pick_fastest,
    ping_profiles, save_state, BypassCategoryId, ImportOutcome, SharePayload,
};
use aida67_engine::{AidaEngine, EngineConfig};
use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "aida67-cli", version, about = "AIDA67 VPN CLI для Linux")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Import a subscription URL, `aida67://` share link, or single proxy URI.
    Import { input: String },
    /// Handle an `aida67://` deep link from the browser and open the GUI.
    OpenUri { uri: String },
    /// Show imported subscriptions and servers.
    List,
    /// Measure TCP latency to all servers and print the fastest one.
    Ping,
    /// Generate a GitHub Pages share link (`#share=...`) for a subscription or active profile.
    Share {
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        deep_link: bool,
    },
    /// Connect using the active or specified profile ID.
    Connect {
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        system_proxy: bool,
        #[arg(long)]
        tun: bool,
    },
    /// Inspect or modify smart bypass rules (Gosuslugi, banks, Linux apps).
    Bypass {
        #[command(subcommand)]
        action: BypassAction,
    },
    /// Register `aida67.desktop` and the `aida67://` URI handler via `xdg-mime`.
    InstallDesktop {
        #[arg(long)]
        bin_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum BypassAction {
    /// Print active bypass categories, apps, and domain count.
    List,
    /// Toggle a built-in category (`gov`, `banks`, `marketplaces`, `telecom`, `lan`).
    Toggle { category: String, enabled: bool },
    /// Add a Linux process/binary name to the direct bypass list.
    AddApp { name: String },
    /// Remove a Linux process/binary name from the direct bypass list.
    RemoveApp { name: String },
    /// Add a custom domain suffix to bypass VPN.
    AddDomain { domain: String },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg_dir = default_config_dir();

    match cli.command {
        Commands::Import { input } => {
            let summary = run_import(&cfg_dir, &input).await?;
            println!("{summary}");
        }
        Commands::OpenUri { uri } => {
            let summary = run_import(&cfg_dir, &uri).await?;
            println!("{summary}");
            // Launch GUI alongside if installed so the user immediately sees the added subscription.
            let _ = Command::new("aida67-gui").arg(&uri).spawn();
        }
        Commands::List => {
            let state = load_state(&cfg_dir).context("failed to load state")?;
            println!("Режим маршрутизации: {}", state.routing_mode.label_ru());
            println!("Автообход РФ: {}", if state.bypass_config.smart_ru_enabled { "ВКЛ" } else { "ВЫКЛ" });
            println!("\nПодписки ({}):", state.subscriptions.len());
            for sub in &state.subscriptions {
                println!("  [{}] {} ({} серверов) -> {}", sub.id, sub.title, sub.profile_ids.len(), sub.url);
            }
            println!("\nСерверы ({}):", state.profiles.len());
            for p in &state.profiles {
                let marker = if state.active_profile_id.as_deref() == Some(p.id.as_str()) {
                    "*"
                } else {
                    " "
                };
                let ping = p
                    .last_ping_ms
                    .map(|ms| format!("{ms} ms"))
                    .unwrap_or_else(|| "—".to_string());
                println!(
                    " {marker} [{}] {} ({} / {}) — {} — {ping}",
                    p.id,
                    p.name,
                    p.protocol.label(),
                    p.security.label(),
                    p.endpoint()
                );
            }
        }
        Commands::Ping => {
            let mut state = load_state(&cfg_dir).context("failed to load state")?;
            let reachable = ping_profiles(&mut state.profiles, Duration::from_secs(3)).await;
            if let Some(fastest_id) = pick_fastest(&state.profiles) {
                state.active_profile_id = Some(fastest_id.clone());
                if let Some(p) = state.profiles.iter().find(|x| x.id == fastest_id) {
                    println!(
                        "Доступно: {reachable}/{}. Самый быстрый: {} ({} ms)",
                        state.profiles.len(),
                        p.name,
                        p.last_ping_ms.unwrap_or(0)
                    );
                }
            } else {
                println!("Доступных серверов не найдено ({reachable}/{})", state.profiles.len());
            }
            save_state(&cfg_dir, &state).context("failed to save state")?;
        }
        Commands::Share { id, deep_link } => {
            let state = load_state(&cfg_dir).context("failed to load state")?;
            let payload = resolve_share_payload(&state, id.as_deref())?;
            let link = if deep_link {
                encode_deep_link(&payload)?
            } else {
                encode_share_url(&payload)?
            };
            println!("{link}");
        }
        Commands::Connect { id, system_proxy, tun } => {
            let state = load_state(&cfg_dir).context("failed to load state")?;
            let profile = if let Some(target_id) = id {
                state
                    .profiles
                    .iter()
                    .find(|p| p.id == target_id)
                    .cloned()
                    .ok_or_else(|| anyhow!("Профиль не найден: {target_id}"))?
            } else {
                state
                    .active_profile()
                    .cloned()
                    .ok_or_else(|| anyhow!("Нет серверов. Добавьте подписку: aida67-cli import <url>"))?
            };

            let engine = AidaEngine::new();
            let (socks, http, backend) = engine
                .start(EngineConfig {
                    profile: profile.clone(),
                    routing_mode: state.routing_mode,
                    bypass: state.bypass_config.clone(),
                    preference: state.engine_pref,
                    socks_port: state.local_socks_port,
                    http_port: state.local_http_port,
                    tun_enabled: tun,
                    tun_fd: None,
                    protect_fn: None,
                })
                .await?;

            if system_proxy || state.system_proxy_enabled {
                set_gnome_proxy(true, socks.port(), http.port());
            }

            println!("AIDA67 подключён [{}]", backend.label());
            println!("  Сервер: {} ({})", profile.name, profile.endpoint());
            println!("  SOCKS5: socks5://{socks}");
            println!("  HTTP:   http://{http}");
            println!("  Режим:  {}", state.routing_mode.label_ru());
            println!("Нажмите Ctrl+C для отключения.");

            tokio::signal::ctrl_c().await?;
            if system_proxy || state.system_proxy_enabled {
                set_gnome_proxy(false, socks.port(), http.port());
            }
            engine.stop().await;
            println!("Отключено.");
        }
        Commands::Bypass { action } => {
            let mut state = load_state(&cfg_dir).context("failed to load state")?;
            match action {
                BypassAction::List => {
                    println!(
                        "Автообход РФ: {}",
                        if state.bypass_config.smart_ru_enabled { "ВКЛ" } else { "ВЫКЛ" }
                    );
                    println!("Категории:");
                    for cat in BypassCategoryId::ALL {
                        let on = state.bypass_config.enabled_categories.contains(&cat);
                        println!("  [{}] {} ({})", if on { "x" } else { " " }, cat.label_ru(), cat.as_str());
                    }
                    println!("Активных доменов обхода: {}", state.bypass_config.active_domains().len());
                    println!("Исключённые Linux-программы: {:?}", state.bypass_config.excluded_linux_apps);
                    println!("Исключённые Android-пакеты: {}", state.bypass_config.excluded_apps.len());
                }
                BypassAction::Toggle { category, enabled } => {
                    let cat = BypassCategoryId::parse(&category)
                        .ok_or_else(|| anyhow!("Неизвестная категория: {category}"))?;
                    state.bypass_config.set_category(cat, enabled);
                    save_state(&cfg_dir, &state)?;
                    println!("{} -> {}", cat.label_ru(), if enabled { "ВКЛ" } else { "ВЫКЛ" });
                }
                BypassAction::AddApp { name } => {
                    state.bypass_config.excluded_linux_apps.insert(name.trim().to_string());
                    save_state(&cfg_dir, &state)?;
                    println!("Добавлено в обход: {}", name.trim());
                }
                BypassAction::RemoveApp { name } => {
                    state.bypass_config.excluded_linux_apps.remove(name.trim());
                    save_state(&cfg_dir, &state)?;
                    println!("Удалено из обхода: {}", name.trim());
                }
                BypassAction::AddDomain { domain } => {
                    state.bypass_config.custom_bypass_domains.push(domain.trim().to_string());
                    save_state(&cfg_dir, &state)?;
                    println!("Домен добавлен в обход: {}", domain.trim());
                }
            }
        }
        Commands::InstallDesktop { bin_dir } => {
            install_desktop_entry(bin_dir)?;
            println!("Обработчик ссылок aida67:// зарегистрирован.");
        }
    }

    Ok(())
}

async fn run_import(cfg_dir: &PathBuf, input: &str) -> Result<String> {
    let mut state = load_state(cfg_dir).context("failed to load state")?;
    match import_any(input).await.context("import failed")? {
        ImportOutcome::Subscription {
            subscription,
            profiles,
        } => {
            let title = subscription.title.clone();
            let count = profiles.len();
            state.upsert_subscription(subscription, profiles);
            save_state(cfg_dir, &state).context("failed to save state")?;
            Ok(format!("Подписка добавлена: {title} ({count} серверов)"))
        }
        ImportOutcome::Profile(profile) => {
            let name = profile.name.clone();
            state.add_standalone_profile(profile);
            save_state(cfg_dir, &state).context("failed to save state")?;
            Ok(format!("Сервер добавлен: {name}"))
        }
    }
}

fn resolve_share_payload(state: &aida67_core::AppState, id: Option<&str>) -> Result<SharePayload> {
    if let Some(target_id) = id {
        if let Some(sub) = state.subscriptions.iter().find(|s| s.id == target_id) {
            return Ok(SharePayload::subscription(&sub.title, &sub.url));
        }
        if let Some(profile) = state.profiles.iter().find(|p| p.id == target_id) {
            return Ok(SharePayload::profile_uri(&profile.name, &profile.raw_uri));
        }
        return Err(anyhow!("Подписка или сервер с id '{target_id}' не найден"));
    }

    if let Some(active) = state.active_profile() {
        if let Some(sub_id) = active.subscription_id.as_deref() {
            if let Some(sub) = state.subscriptions.iter().find(|s| s.id == sub_id) {
                return Ok(SharePayload::subscription(&sub.title, &sub.url));
            }
        }
        return Ok(SharePayload::profile_uri(&active.name, &active.raw_uri));
    }

    if let Some(first_sub) = state.subscriptions.first() {
        return Ok(SharePayload::subscription(&first_sub.title, &first_sub.url));
    }

    Err(anyhow!("Нечем поделиться: сначала добавьте подписку или сервер"))
}

fn set_gnome_proxy(enable: bool, socks_port: u16, http_port: u16) {
    if enable {
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy", "mode", "manual"])
            .status();
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy.http", "host", "127.0.0.1"])
            .status();
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy.http", "port", &http_port.to_string()])
            .status();
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy.https", "host", "127.0.0.1"])
            .status();
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy.https", "port", &http_port.to_string()])
            .status();
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy.socks", "host", "127.0.0.1"])
            .status();
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy.socks", "port", &socks_port.to_string()])
            .status();
    } else {
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.system.proxy", "mode", "none"])
            .status();
    }
}

fn install_desktop_entry(bin_dir: Option<PathBuf>) -> Result<()> {
    let home = std::env::var("HOME").context("HOME is not set")?;
    let apps_dir = PathBuf::from(&home).join(".local/share/applications");
    std::fs::create_dir_all(&apps_dir)?;

    let exec_path = if let Some(dir) = bin_dir {
        dir.join("aida67-gui")
    } else {
        PathBuf::from(&home).join(".local/bin/aida67-gui")
    };
    let icon_path = PathBuf::from(&home).join(".local/share/icons/hicolor/256x256/apps/aida67.png");

    let desktop = format!(
        "[Desktop Entry]\n\
         Name=AIDA67 VPN\n\
         Comment=Быстрый VPN на Rust с автообходом Госуслуг и банков РФ\n\
         Exec={} %u\n\
         Icon={}\n\
         Terminal=false\n\
         Type=Application\n\
         Categories=Network;Security;\n\
         MimeType=x-scheme-handler/aida67;\n",
        exec_path.display(),
        icon_path.display()
    );

    let desktop_file = apps_dir.join("aida67.desktop");
    std::fs::write(&desktop_file, desktop)?;
    let _ = Command::new("xdg-mime")
        .args(["default", "aida67.desktop", "x-scheme-handler/aida67"])
        .status();
    let _ = Command::new("update-desktop-database").arg(&apps_dir).status();
    Ok(())
}

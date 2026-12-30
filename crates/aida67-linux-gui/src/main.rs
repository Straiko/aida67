#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Single-screen classic monochrome Comet desktop client for AIDA67 VPN (`eframe`/`egui`).
//!
//! Primary workflow (connect, pick country with colored circular flags, toggle TUN / Smart RU bypass,
//! share subscription, inspect live exit IP) lives on ONE screen; occasional sections (`Обход РФ`,
//! `Журнал и ядро`) open cleanly from the quiet top bar with a `← Назад` button.

mod apps;
mod flags;
mod ui_kit;

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aida67_core::{
    default_config_dir, encode_share_url, fetch_subscription, import_any, load_state,
    ping_profiles, save_state, AppState, EnginePreference, ImportOutcome, RoutingMode,
    SharePayload, DEFAULT_RU_PRESETS,
};
use aida67_engine::{
    detect_conflicting_vpn_interface, find_external_binary, grant_tun_capability_pkexec,
    has_tun_capability, AidaEngine, EngineConfig, ExternalBackendKind, LogLevel,
};
use apps::{scan_installed_apps, DesktopApp};
use eframe::egui::{self, Color32, CursorIcon, Frame, Margin, Rounding, Stroke, TextureHandle, Vec2};
use flags::draw_country_flag;
use tokio::runtime::Runtime;
use ui_kit::{
    body_text, bold_text, comet_power_button, configure_fonts, configure_theme, draw_icon,
    draw_ping_spinner, med_text, mono_text, pill_badge, segmented_control, semi_text,
    styled_button, surface_card, toggle_switch, BtnKind, IconKind, BG_CANVAS, BG_ELEVATED,
    BG_HOVER, BG_INPUT, BG_SURFACE, BORDER_STRONG, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

const PING_COOLDOWN: Duration = Duration::from_secs(5);

const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/aida67-256.png");
const LEFT_COL_W: f32 = 396.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Home,
    Bypass,
    Logs,
}

enum BgEvent {
    StateUpdated { state: AppState, toast: String },
    PingFinished { state: AppState, toast: String },
    PingError(String),
    Error(String),
    Connected {
        backend: String,
        socks: String,
        http: String,
        tun_active: bool,
        notice: Option<String>,
    },
    ExitIpVerified(String),
    SpeedMeasured(String),
    Disconnected,
    CapabilityUpdated(bool, String),
}

struct Aida67App {
    rt: Runtime,
    cfg_dir: PathBuf,
    state: AppState,
    engine: Arc<AidaEngine>,
    events: Arc<Mutex<Vec<BgEvent>>>,
    view: View,
    connected: bool,
    tun_active: bool,
    busy: bool,
    pinging: bool,
    ping_cooldown_until: Option<Instant>,
    active_backend: String,
    active_endpoints: String,
    active_http_proxy: Option<String>,
    verified_exit_ip: Option<String>,
    speed_test_result: Option<String>,
    speed_testing: bool,
    conflicting_vpn: Option<String>,
    last_conflict_check: Instant,
    tun_cap_granted: bool,
    show_import_drawer: bool,
    collapsed_subs: std::collections::HashSet<String>,
    import_input: String,
    server_search: String,
    app_search: String,
    custom_domain_input: String,
    custom_app_input: String,
    installed_apps: Vec<DesktopApp>,
    last_share_url: Option<String>,
    toast: Option<(String, bool, Instant)>,
    icon_tex: Option<TextureHandle>,
    show_only_excluded: bool,
    last_anim_time: f32,
}

impl Aida67App {
    fn new(cc: &eframe::CreationContext<'_>, startup_uri: Option<String>) -> anyhow::Result<Self> {
        configure_fonts(&cc.egui_ctx);
        configure_theme(&cc.egui_ctx);

        let icon_tex = load_icon_texture(&cc.egui_ctx);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()?;

        let cfg_dir = default_config_dir();
        let mut state = load_state(&cfg_dir).unwrap_or_default();
        // Migrate legacy Happ-conflicting ports automatically on load.
        if state.local_socks_port == 10808 && state.local_http_port == 10809 {
            state.local_socks_port = aida67_core::models::DEFAULT_SOCKS_PORT;
            state.local_http_port = aida67_core::models::DEFAULT_HTTP_PORT;
            let _ = save_state(&cfg_dir, &state);
        }

        let installed_apps = scan_installed_apps();
        let tun_cap_granted = find_external_binary(ExternalBackendKind::SingBox)
            .map(|p| has_tun_capability(&p))
            .unwrap_or(false);
        let conflicting_vpn = detect_conflicting_vpn_interface();
        let show_import_drawer = state.profiles.is_empty();

        let mut app = Self {
            rt,
            cfg_dir,
            state,
            engine: Arc::new(AidaEngine::new()),
            events: Arc::new(Mutex::new(Vec::new())),
            view: View::Home,
            connected: false,
            tun_active: false,
            busy: false,
            pinging: false,
            ping_cooldown_until: None,
            active_backend: "stopped".to_string(),
            active_endpoints: String::new(),
            active_http_proxy: None,
            verified_exit_ip: None,
            speed_test_result: None,
            speed_testing: false,
            conflicting_vpn,
            last_conflict_check: Instant::now(),
            tun_cap_granted,
            show_import_drawer,
            collapsed_subs: std::collections::HashSet::new(),
            import_input: String::new(),
            server_search: String::new(),
            app_search: String::new(),
            custom_domain_input: String::new(),
            custom_app_input: String::new(),
            installed_apps,
            last_share_url: None,
            toast: None,
            icon_tex,
            show_only_excluded: false,
            last_anim_time: 0.0,
        };

        if let Some(uri) = startup_uri {
            app.show_import_drawer = true;
            app.trigger_import(uri);
        }

        Ok(app)
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), is_error, Instant::now()));
    }

    fn persist_state(&mut self) {
        if let Err(e) = save_state(&self.cfg_dir, &self.state) {
            self.set_toast(format!("Не удалось сохранить: {e}"), true);
        }
    }

    fn push_event(events: &Arc<Mutex<Vec<BgEvent>>>, ev: BgEvent) {
        if let Ok(mut q) = events.lock() {
            q.push(ev);
        }
    }

    fn drain_events(&mut self) {
        let pending = self
            .events
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        for ev in pending {
            match ev {
                BgEvent::StateUpdated { state, toast } => {
                    self.busy = false;
                    self.state = state;
                    if !self.state.profiles.is_empty() {
                        self.show_import_drawer = false;
                    }
                    self.set_toast(toast, false);
                }
                BgEvent::PingFinished { state, toast } => {
                    self.pinging = false;
                    self.ping_cooldown_until = Some(Instant::now() + PING_COOLDOWN);
                    self.state = state;
                    self.set_toast(toast, false);
                }
                BgEvent::PingError(msg) => {
                    self.pinging = false;
                    self.ping_cooldown_until = Some(Instant::now() + PING_COOLDOWN);
                    self.set_toast(msg, true);
                }
                BgEvent::Error(msg) => {
                    self.busy = false;
                    self.set_toast(msg, true);
                }
                BgEvent::Connected {
                    backend,
                    socks,
                    http,
                    tun_active,
                    notice,
                } => {
                    self.busy = false;
                    self.connected = true;
                    self.tun_active = tun_active;
                    self.active_backend = backend;
                    self.active_http_proxy = Some(format!("http://{http}"));
                    self.active_endpoints = format!("SOCKS5 {socks} · HTTP {http}");
                    self.verified_exit_ip = None;
                    self.speed_test_result = None;
                    if let Some(n) = notice {
                        self.set_toast(n, false);
                    } else if tun_active {
                        self.set_toast("Подключено (весь трафик ПК через TUN)", false);
                    } else {
                        self.set_toast("Подключено (системный прокси)", false);
                    }
                }
                BgEvent::ExitIpVerified(ip) => {
                    if self.connected {
                        self.verified_exit_ip = Some(ip);
                    }
                }
                BgEvent::SpeedMeasured(summary) => {
                    self.speed_testing = false;
                    if self.connected {
                        self.speed_test_result = Some(summary);
                    }
                }
                BgEvent::Disconnected => {
                    self.busy = false;
                    self.connected = false;
                    self.tun_active = false;
                    self.active_backend = "stopped".to_string();
                    self.active_endpoints.clear();
                    self.active_http_proxy = None;
                    self.verified_exit_ip = None;
                    self.speed_test_result = None;
                    self.speed_testing = false;
                    self.set_toast("Отключено", false);
                }
                BgEvent::CapabilityUpdated(ok, msg) => {
                    self.busy = false;
                    self.tun_cap_granted = ok;
                    self.set_toast(msg, !ok);
                }
            }
        }

        // Detect unexpected external engine termination immediately so UI never lies.
        if self.connected && !self.busy && !self.engine.snapshot().running {
            self.connected = false;
            self.tun_active = false;
            self.active_backend = "stopped".to_string();
            self.active_endpoints.clear();
            self.verified_exit_ip = None;
            set_system_proxy(false, self.state.local_socks_port, self.state.local_http_port);
            self.set_toast("Соединение прервано — подробности в «Журнал»", true);
        }

        if self.last_conflict_check.elapsed() > Duration::from_secs(4) {
            self.last_conflict_check = Instant::now();
            self.conflicting_vpn = detect_conflicting_vpn_interface();
        }
    }

    fn trigger_import(&mut self, raw: String) {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            self.set_toast("Вставьте ссылку подписки или ключ", true);
            return;
        }
        self.busy = true;
        let cfg_dir = self.cfg_dir.clone();
        let mut st = self.state.clone();
        let events = Arc::clone(&self.events);
        self.rt.spawn(async move {
            match import_any(&trimmed).await {
                Ok(ImportOutcome::Subscription {
                    subscription,
                    profiles,
                }) => {
                    let msg = format!(
                        "Подписка «{}» добавлена ({} лок.)",
                        subscription.title,
                        profiles.len()
                    );
                    st.upsert_subscription(subscription, profiles);
                    if let Err(e) = save_state(&cfg_dir, &st) {
                        Self::push_event(&events, BgEvent::Error(e.to_string()));
                        return;
                    }
                    Self::push_event(&events, BgEvent::StateUpdated { state: st, toast: msg });
                }
                Ok(ImportOutcome::Profile(profile)) => {
                    let msg = format!("Сервер «{}» добавлен", profile.name);
                    st.add_standalone_profile(profile);
                    if let Err(e) = save_state(&cfg_dir, &st) {
                        Self::push_event(&events, BgEvent::Error(e.to_string()));
                        return;
                    }
                    Self::push_event(&events, BgEvent::StateUpdated { state: st, toast: msg });
                }
                Err(e) => Self::push_event(&events, BgEvent::Error(e.to_string())),
            }
        });
    }

    fn trigger_refresh_subscription(&mut self, sub_id: String, url: String) {
        self.busy = true;
        let cfg_dir = self.cfg_dir.clone();
        let mut st = self.state.clone();
        let events = Arc::clone(&self.events);
        self.rt.spawn(async move {
            match fetch_subscription(&url, Some(&sub_id), None).await {
                Ok((sub, profiles)) => {
                    let msg = format!("Обновлено: «{}» ({} лок.)", sub.title, profiles.len());
                    st.upsert_subscription(sub, profiles);
                    if let Err(e) = save_state(&cfg_dir, &st) {
                        Self::push_event(&events, BgEvent::Error(e.to_string()));
                        return;
                    }
                    Self::push_event(&events, BgEvent::StateUpdated { state: st, toast: msg });
                }
                Err(e) => Self::push_event(&events, BgEvent::Error(e.to_string())),
            }
        });
    }

    fn ping_cooldown_secs_left(&self) -> u64 {
        let Some(until) = self.ping_cooldown_until else {
            return 0;
        };
        let now = Instant::now();
        if until <= now {
            0
        } else {
            // Use ceiling so an exact 5.00s remaining renders as "5с", never "6с".
            (until - now).as_secs_f32().ceil() as u64
        }
    }

    fn trigger_ping_all(&mut self) {
        if self.pinging || self.ping_cooldown_secs_left() > 0 {
            return;
        }
        if self.state.profiles.is_empty() {
            self.set_toast("Сначала добавьте подписку", true);
            return;
        }
        self.pinging = true;
        let cfg_dir = self.cfg_dir.clone();
        let mut st = self.state.clone();
        let events = Arc::clone(&self.events);
        self.rt.spawn(async move {
            let reachable = ping_profiles(&mut st.profiles, Duration::from_secs(3)).await;
            if let Err(e) = save_state(&cfg_dir, &st) {
                Self::push_event(&events, BgEvent::PingError(e.to_string()));
                return;
            }
            let total = st.profiles.len();
            Self::push_event(
                &events,
                BgEvent::PingFinished {
                    state: st,
                    toast: format!("Пинг завершён: {reachable} из {total} доступны"),
                },
            );
        });
    }

    fn trigger_grant_tun_cap(&mut self) {
        let Some(bin) = find_external_binary(ExternalBackendKind::SingBox) else {
            self.set_toast("sing-box не найден в ~/.local/share/aida67/bin/", true);
            return;
        };
        self.busy = true;
        let events = Arc::clone(&self.events);
        self.rt.spawn(async move {
            let res = tokio::task::spawn_blocking(move || grant_tun_capability_pkexec(&bin))
                .await
                .unwrap_or_else(|e| Err(aida67_engine::EngineError::External(e.to_string())));
            match res {
                Ok(()) => Self::push_event(
                    &events,
                    BgEvent::CapabilityUpdated(true, "Права TUN выданы — VPN теперь перехватывает весь трафик ПК".to_string()),
                ),
                Err(e) => Self::push_event(&events, BgEvent::CapabilityUpdated(false, e.to_string())),
            }
        });
    }

    fn trigger_connect(&mut self) {
        let Some(profile) = self.state.active_profile().cloned() else {
            self.show_import_drawer = true;
            self.set_toast("Добавьте подписку справа, чтобы подключиться", true);
            return;
        };
        self.busy = true;
        self.verified_exit_ip = None;
        let engine = Arc::clone(&self.engine);
        let events = Arc::clone(&self.events);
        let want_tun = self.state.tun_mode_enabled;
        let sys_proxy = self.state.system_proxy_enabled;
        let routing_mode = self.state.routing_mode;
        let bypass = self.state.bypass_config.clone();
        let preference = self.state.engine_pref;
        let socks_port = self.state.local_socks_port;
        let http_port = self.state.local_http_port;

        self.rt.spawn(async move {
            // Stop previous connection seamlessly when switching locations while connected.
            engine.stop().await;

            let mut use_tun = false;
            let mut fallback_notice: Option<String> = None;
            if want_tun && routing_mode != RoutingMode::Direct {
                if let Some(bin) = find_external_binary(ExternalBackendKind::SingBox) {
                    if has_tun_capability(&bin) {
                        use_tun = true;
                    } else {
                        let bin_clone = bin.clone();
                        let granted = tokio::task::spawn_blocking(move || {
                            grant_tun_capability_pkexec(&bin_clone)
                        })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .is_some();
                        if granted {
                            use_tun = true;
                        } else {
                            fallback_notice = Some(
                                "Подключено в режиме прокси (для системного TUN выдайте права в «Журнал»)".to_string(),
                            );
                        }
                    }
                }
            }

            let cfg = EngineConfig {
                profile,
                routing_mode,
                bypass,
                preference,
                socks_port,
                http_port,
                tun_enabled: use_tun,
                tun_fd: None,
                protect_fn: None,
            };

            match engine.start(cfg).await {
                Ok((socks, http, backend)) => {
                    // Always configure system proxy when TUN is off (or if user explicitly kept proxy enabled).
                    if !use_tun && sys_proxy {
                        set_system_proxy(true, socks.port(), http.port());
                    } else if use_tun {
                        set_system_proxy(false, socks.port(), http.port());
                    }
                    Self::push_event(
                        &events,
                        BgEvent::Connected {
                            backend: backend.label().to_string(),
                            socks: socks.to_string(),
                            http: http.to_string(),
                            tun_active: use_tun,
                            notice: fallback_notice,
                        },
                    );

                    // Non-blocking verified Exit IP check through the active HTTP proxy.
                    let events_ip = Arc::clone(&events);
                    let proxy_url = format!("http://{http}");
                    tokio::spawn(async move {
                        if let Some(ip) = probe_exit_ip(&proxy_url).await {
                            Self::push_event(&events_ip, BgEvent::ExitIpVerified(ip));
                        }
                    });
                }
                Err(e) => Self::push_event(&events, BgEvent::Error(e.to_string())),
            }
        });
    }

    fn trigger_disconnect(&mut self) {
        self.busy = true;
        let engine = Arc::clone(&self.engine);
        let events = Arc::clone(&self.events);
        let sp = self.state.local_socks_port;
        let hp = self.state.local_http_port;
        self.rt.spawn(async move {
            set_system_proxy(false, sp, hp);
            engine.stop().await;
            Self::push_event(&events, BgEvent::Disconnected);
        });
    }

    fn share_target(&mut self, sub_or_profile_id: Option<&str>) {
        let payload = if let Some(id) = sub_or_profile_id {
            if let Some(sub) = self.state.subscriptions.iter().find(|s| s.id == id) {
                SharePayload::subscription(&sub.title, &sub.url)
            } else if let Some(p) = self.state.profiles.iter().find(|x| x.id == id) {
                SharePayload::profile_uri(&p.name, &p.raw_uri)
            } else {
                self.set_toast("Подписка не найдена", true);
                return;
            }
        } else if let Some(active) = self.state.active_profile() {
            if let Some(sub_id) = active.subscription_id.as_deref() {
                if let Some(sub) = self.state.subscriptions.iter().find(|s| s.id == sub_id) {
                    SharePayload::subscription(&sub.title, &sub.url)
                } else {
                    SharePayload::profile_uri(&active.name, &active.raw_uri)
                }
            } else {
                SharePayload::profile_uri(&active.name, &active.raw_uri)
            }
        } else if let Some(first) = self.state.subscriptions.first() {
            SharePayload::subscription(&first.title, &first.url)
        } else {
            self.set_toast("Добавьте подписку, чтобы поделиться", true);
            return;
        };

        match encode_share_url(&payload) {
            Ok(url) => {
                copy_to_clipboard(&url);
                self.last_share_url = Some(url);
                self.set_toast("Ссылка на подписку скопирована — отправьте другу", false);
            }
            Err(e) => self.set_toast(format!("Ошибка ссылки: {e}"), true),
        }
    }

    /// Quiet, full-width top bar: brand + live status on left, occasional sections on right.
    fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.view != View::Home {
                if styled_button(ui, "Назад", Some(IconKind::Back), BtnKind::Secondary, Vec2::new(88.0, 32.0), true).clicked() {
                    self.view = View::Home;
                }
                ui.add_space(6.0);
            }
            if let Some(tex) = &self.icon_tex {
                ui.add(
                    egui::Image::new(tex)
                        .fit_to_exact_size(Vec2::splat(26.0))
                        .rounding(Rounding::same(6.0)),
                );
            }
            ui.label(bold_text("AIDA67", 16.5, TEXT_PRIMARY));
            ui.add_space(4.0);
            let status_badge = if self.busy {
                "ПОДКЛЮЧЕНИЕ…"
            } else if self.connected && self.tun_active {
                "В СЕТИ · TUN"
            } else if self.connected {
                "В СЕТИ · ПРОКСИ"
            } else {
                "ОТКЛЮЧЕНО"
            };
            pill_badge(ui, status_badge, self.connected);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let logs_active = self.view == View::Logs;
                if styled_button(
                    ui,
                    "Журнал",
                    Some(IconKind::Logs),
                    if logs_active { BtnKind::Primary } else { BtnKind::Subtle },
                    Vec2::new(0.0, 32.0),
                    true,
                )
                .clicked()
                {
                    self.view = if logs_active { View::Home } else { View::Logs };
                }

                let bypass_active = self.view == View::Bypass;
                let bypass_label = format!(
                    "Обход РФ ({})",
                    self.state.bypass_config.active_domains().len()
                );
                if styled_button(
                    ui,
                    &bypass_label,
                    Some(IconKind::Shield),
                    if bypass_active { BtnKind::Primary } else { BtnKind::Subtle },
                    Vec2::new(0.0, 32.0),
                    true,
                )
                .clicked()
                {
                    self.view = if bypass_active { View::Home } else { View::Bypass };
                }
            });
        });
    }

    /// Primary single-screen workspace: left connection controls + right country list with flags.
    fn render_home(&mut self, ui: &mut egui::Ui) {
        let total_w = ui.available_width();
        let total_h = ui.available_height();
        let gap = 16.0_f32;
        // Never force right_w above the remaining viewport width so tiled Niri windows never clip.
        let left_w = (total_w * 0.41)
            .clamp(220.0, LEFT_COL_W)
            .min((total_w - 220.0 - gap).max(200.0));
        let right_w = (total_w - left_w - gap).max(180.0);

        ui.horizontal_top(|ui| {
            // LEFT COLUMN — Power stage, active country, TUN/Bypass controls, verified IP, Share.
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, total_h),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    self.render_control_column(ui, left_w);
                },
            );

            ui.add_space(gap);

            // RIGHT COLUMN — Subscription bar, search, and scrollable country list with circular flags.
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, total_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    self.render_locations_column(ui, right_w);
                },
            );
        });
    }

    fn render_control_column(&mut self, ui: &mut egui::Ui, col_w: f32) {
        let snap = self.engine.snapshot();
        let inner_w = (col_w - 8.0).max(196.0);

        // 1. Comet orbital power dial (uses frozen last_anim_time in eco background mode).
        let dial = comet_power_button(ui, self.connected, self.busy, self.last_anim_time);
        if dial.clicked() && !self.busy {
            if self.connected {
                self.trigger_disconnect();
            } else {
                self.trigger_connect();
            }
        }

        ui.add_space(6.0);

        // 2. Active selected country card with real colored circular flag.
        Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, if self.connected { TEXT_PRIMARY } else { BORDER_SUBTLE }))
            .rounding(Rounding::same(12.0))
            .inner_margin(Margin::symmetric(14.0, 12.0))
            .show(ui, |ui| {
                ui.set_width(inner_w - 28.0);
                if let Some(p) = self.state.active_profile().cloned() {
                    ui.horizontal(|ui| {
                        let code = p.country_code.as_deref().unwrap_or("");
                        let (flag_r, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                        draw_country_flag(ui.painter(), flag_r.center(), 16.5, code);
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(semi_text(truncate_chars(&p.name, 26), 15.0, TEXT_PRIMARY));
                            let nodes = if p.balancer_nodes.is_empty() {
                                format!("{} {}", p.protocol.label(), p.security.label())
                            } else {
                                format!("{} узл. · {} {}", p.balancer_nodes.len() + 1, p.protocol.label(), p.security.label())
                            };
                            if self.pinging {
                                ui.horizontal(|ui| {
                                    ui.label(mono_text(format!("{nodes} · "), 11.0, TEXT_SECONDARY));
                                    let (sp_r, _) = ui.allocate_exact_size(Vec2::splat(13.0), egui::Sense::hover());
                                    let t = ui.input(|i| i.time) as f32;
                                    draw_ping_spinner(ui.painter(), sp_r.center(), 4.8, t, 0.0);
                                    ui.label(mono_text("замер пинга…", 11.0, TEXT_PRIMARY));
                                });
                            } else {
                                let ping = p
                                    .last_ping_ms
                                    .map(|ms| format!("{ms} ms"))
                                    .unwrap_or_else(|| "—".to_string());
                                ui.label(mono_text(format!("{nodes} · {ping}"), 11.0, TEXT_SECONDARY));
                            }
                        });
                    });

                    // Live verified IP + active node HTTP RTT + 1-click speed benchmark.
                    if self.connected {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                            draw_icon(ui.painter(), ir, IconKind::Globe, TEXT_PRIMARY);
                            match &self.verified_exit_ip {
                                Some(ip) => {
                                    let rtt_part = snap
                                        .http_rtt_ms
                                        .map(|ms| format!(" · HTTP {ms} ms"))
                                        .unwrap_or_default();
                                    ui.label(mono_text(format!("IP {ip}{rtt_part}"), 11.5, TEXT_PRIMARY));
                                }
                                None => {
                                    ui.label(mono_text("Проверка IP выхода…", 11.5, TEXT_MUTED));
                                }
                            }
                        });
                        if let Some(node_host) = &snap.active_node {
                            ui.label(mono_text(
                                format!("Узел: {} · авто-фейловер 5м", truncate_chars(node_host, 28)),
                                10.5,
                                TEXT_MUTED,
                            ));
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let btn_lbl = if self.speed_testing {
                                "Замер…"
                            } else {
                                "Тест скорости"
                            };
                            if styled_button(
                                ui,
                                btn_lbl,
                                Some(IconKind::Zap),
                                BtnKind::Secondary,
                                Vec2::new(124.0, 28.0),
                                !self.speed_testing,
                            )
                            .clicked()
                            {
                                self.trigger_speed_test();
                            }
                            if let Some(res) = &self.speed_test_result {
                                ui.label(mono_text(res, 11.0, TEXT_PRIMARY));
                            }
                        });
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        ui.label(semi_text("Локация не выбрана", 14.0, TEXT_PRIMARY));
                        ui.label(body_text("Добавьте подписку справа", 12.0, TEXT_MUTED));
                    });
                }
            });

        // 3. Conflicting VPN heads-up banner (e.g. when happ-xray is running at the same time).
        if let Some(conflict) = &self.conflicting_vpn {
            ui.add_space(8.0);
            Frame::none()
                .fill(BG_ELEVATED)
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .rounding(Rounding::same(9.0))
                .inner_margin(Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.set_width(inner_w - 24.0);
                    ui.label(body_text(
                        format!("Активен другой VPN ({conflict}) — отключите его, чтобы TUN работал без конфликта"),
                        11.5,
                        TEXT_PRIMARY,
                    ));
                });
        }

        ui.add_space(12.0);

        // 4. Routing mode single-row segmented switch.
        let current_idx = match self.state.routing_mode {
            RoutingMode::SmartBypass => 0,
            RoutingMode::Global => 1,
            RoutingMode::Direct => 2,
        };
        if let Some(new_idx) = segmented_control(ui, &["Обход РФ", "Весь трафик", "Напрямую"], current_idx, inner_w) {
            self.state.routing_mode = match new_idx {
                0 => RoutingMode::SmartBypass,
                1 => RoutingMode::Global,
                _ => RoutingMode::Direct,
            };
            self.persist_state();
            if self.connected && !self.busy {
                self.trigger_connect();
            }
        }

        ui.add_space(10.0);

        // 5. System TUN toggle card (clean 1-line switch).
        Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(14.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(inner_w - 28.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(med_text("Системный TUN (весь ПК)", 12.5, TEXT_PRIMARY));
                        let hint = if self.tun_cap_granted {
                            "Готов — весь трафик браузеров и игр"
                        } else {
                            "Запросит пароль 1 раз для прав TUN"
                        };
                        ui.label(body_text(hint, 11.0, TEXT_MUTED));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut tun = self.state.tun_mode_enabled;
                        if toggle_switch(ui, &mut tun).changed() {
                            self.state.tun_mode_enabled = tun;
                            self.persist_state();
                            if self.connected && !self.busy {
                                self.trigger_connect();
                            }
                        }
                    });
                });
            });

        ui.add_space(10.0);

        // 6. Compact telemetry strip (speed + uptime).
        Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(14.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(inner_w - 28.0);
                ui.columns(3, |cols| {
                    strip_cell(&mut cols[0], "↓ Вход", &format_bps(snap.rx_bps));
                    strip_cell(&mut cols[1], "↑ Выход", &format_bps(snap.tx_bps));
                    strip_cell(&mut cols[2], "Аптайм", &format_uptime(snap.uptime_secs));
                });
            });

        ui.add_space(12.0);

        // 7. One-click Share VPN button.
        if styled_button(
            ui,
            "Поделиться VPN",
            Some(IconKind::Share),
            BtnKind::Secondary,
            Vec2::new(inner_w, 38.0),
            !self.state.profiles.is_empty(),
        )
        .clicked()
        {
            self.share_target(None);
        }
    }

    fn render_locations_column(&mut self, ui: &mut egui::Ui, col_w: f32) {
        // Subscription header bar (compact single row).
        let subs_count = self.state.subscriptions.len();
        let primary_sub = if subs_count == 1 {
            self.state.subscriptions.first().cloned()
        } else {
            None
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                if subs_count > 1 {
                    ui.label(semi_text("Подписки и локации", 16.0, TEXT_PRIMARY));
                    ui.label(mono_text(
                        format!("{subs_count} подписок · {} локаций", self.state.profiles.len()),
                        11.0,
                        TEXT_MUTED,
                    ));
                } else if let Some(sub) = &primary_sub {
                    ui.label(semi_text(&sub.title, 16.0, TEXT_PRIMARY));
                    let meta = match (sub.used_bytes(), sub.total_bytes) {
                        (Some(used), Some(total)) if total > 0 => {
                            format!("{} локаций · {} / {}", self.state.profiles.len(), format_bytes(used), format_bytes(total))
                        }
                        _ => format!("{} локаций", self.state.profiles.len()),
                    };
                    ui.label(mono_text(meta, 11.0, TEXT_MUTED));
                } else {
                    ui.label(semi_text("Локации VPN", 16.0, TEXT_PRIMARY));
                    ui.label(body_text("Добавьте подписку Happ, Sing-box или ключ", 11.5, TEXT_MUTED));
                }
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let cd = self.ping_cooldown_secs_left();
                let ping_label = if self.pinging {
                    "Пинг…".to_string()
                } else if cd > 0 {
                    format!("Пинг ({cd}с)")
                } else {
                    "Пинг".to_string()
                };
                let ping_w = if cd > 0 { 88.0 } else { 72.0 };
                let can_ping = !self.pinging && cd == 0 && !self.busy && !self.state.profiles.is_empty();
                if styled_button(
                    ui,
                    &ping_label,
                    Some(IconKind::Zap),
                    BtnKind::Secondary,
                    Vec2::new(ping_w, 30.0),
                    can_ping,
                )
                .clicked()
                    && can_ping
                {
                    self.trigger_ping_all();
                }

                if let Some(sub) = &primary_sub {
                    if styled_button(
                        ui,
                        "Обновить",
                        Some(IconKind::Refresh),
                        BtnKind::Secondary,
                        Vec2::new(0.0, 30.0),
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.trigger_refresh_subscription(sub.id.clone(), sub.url.clone());
                    }
                }

                if styled_button(
                    ui,
                    if self.show_import_drawer { "Скрыть" } else { "Добавить" },
                    Some(IconKind::Plus),
                    if self.show_import_drawer { BtnKind::Primary } else { BtnKind::Secondary },
                    Vec2::new(0.0, 30.0),
                    true,
                )
                .clicked()
                {
                    self.show_import_drawer = !self.show_import_drawer;
                }
            });
        });

        // Collapsible inline import box (stays out of the way when user already has subscriptions).
        if self.show_import_drawer {
            ui.add_space(10.0);
            Frame::none()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(12.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let input_w = (col_w - 246.0).max(150.0);
                        Frame::none()
                            .fill(BG_INPUT)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(10.0, 7.0))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.import_input)
                                        .frame(false)
                                        .hint_text("https://…, happ://add/…, aida67://… или vless://…")
                                        .desired_width(input_w - 20.0),
                                );
                            });
                        if styled_button(ui, "Вставить", Some(IconKind::Paste), BtnKind::Secondary, Vec2::new(96.0, 34.0), true).clicked() {
                            if let Some(clip) = read_clipboard() {
                                self.import_input = clip;
                            }
                        }
                        if styled_button(
                            ui,
                            if self.busy { "…" } else { "Импорт" },
                            None,
                            BtnKind::Primary,
                            Vec2::new(92.0, 34.0),
                            !self.busy,
                        )
                        .clicked()
                        {
                            let raw = self.import_input.clone();
                            self.import_input.clear();
                            self.trigger_import(raw);
                        }
                    });
                });
        }

        if self.state.profiles.is_empty() {
            ui.add_space(18.0);
            surface_card().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.label(semi_text("Подписок пока нет", 16.5, TEXT_PRIMARY));
                    ui.add_space(6.0);
                    ui.label(body_text("Скопируйте ссылку подписки (Happ / Sing-box / VLESS) и нажмите кнопку ниже.", 12.5, TEXT_SECONDARY));
                    ui.add_space(16.0);
                    if styled_button(ui, "Вставить из буфера", Some(IconKind::Paste), BtnKind::Primary, Vec2::new(210.0, 38.0), !self.busy).clicked() {
                        if let Some(clip) = read_clipboard() {
                            self.trigger_import(clip);
                        } else {
                            self.set_toast("Буфер обмена пуст", true);
                        }
                    }
                    ui.add_space(40.0);
                });
            });
            return;
        }

        ui.add_space(10.0);

        // Clean search bar.
        Frame::none()
            .fill(BG_INPUT)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(9.0))
            .inner_margin(Margin::symmetric(12.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                    draw_icon(ui.painter(), ir, IconKind::Search, TEXT_MUTED);
                    let clear_space = if self.server_search.is_empty() { 0.0 } else { 24.0 };
                    ui.add(
                        egui::TextEdit::singleline(&mut self.server_search)
                            .frame(false)
                            .hint_text("Поиск страны или локации…")
                            .desired_width((ui.available_width() - clear_space).max(120.0)),
                    );
                    if !self.server_search.is_empty()
                        && styled_button(ui, "×", None, BtnKind::Subtle, Vec2::new(20.0, 20.0), true).clicked()
                    {
                        self.server_search.clear();
                    }
                });
            });

        ui.add_space(10.0);

        // Scrollable country & location list with crisp colored circular flags.
        let q = self.server_search.trim().to_lowercase();
        let profiles = self.state.profiles.clone();
        let subs = self.state.subscriptions.clone();
        let anim_t = ui.input(|i| i.time) as f32;
        egui::ScrollArea::vertical()
            .id_salt("locations_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut known_sub_ids = std::collections::HashSet::new();
                let mut row_idx = 0usize;

                for sub in &subs {
                    known_sub_ids.insert(sub.id.clone());
                    let sub_profiles: Vec<&aida67_core::ServerProfile> = profiles
                        .iter()
                        .filter(|p| {
                            p.subscription_id.as_deref() == Some(sub.id.as_str())
                                && (q.is_empty()
                                    || p.name.to_lowercase().contains(&q)
                                    || p.country_code.as_deref().unwrap_or("").to_lowercase().contains(&q)
                                    || p.subtitle.as_deref().unwrap_or("").to_lowercase().contains(&q))
                        })
                        .collect();

                    if !q.is_empty() && sub_profiles.is_empty() {
                        continue;
                    }

                    let is_collapsed = self.collapsed_subs.contains(&sub.id) && q.is_empty();
                    ui.horizontal(|ui| {
                        let arrow = if is_collapsed { "▸" } else { "▾" };
                        if styled_button(
                            ui,
                            &format!("{arrow} {} ({})", sub.title, sub_profiles.len()),
                            None,
                            BtnKind::Subtle,
                            Vec2::new(0.0, 26.0),
                            true,
                        )
                        .clicked()
                        {
                            if self.collapsed_subs.contains(&sub.id) {
                                self.collapsed_subs.remove(&sub.id);
                            } else {
                                self.collapsed_subs.insert(sub.id.clone());
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if styled_button(ui, "Удалить", Some(IconKind::Trash), BtnKind::Danger, Vec2::new(0.0, 24.0), !self.busy).clicked() {
                                self.state.remove_subscription(&sub.id);
                                self.collapsed_subs.remove(&sub.id);
                                self.persist_state();
                                self.set_toast("Подписка удалена", false);
                            }
                            if styled_button(ui, "Обновить", Some(IconKind::Refresh), BtnKind::Secondary, Vec2::new(0.0, 24.0), !self.busy).clicked() {
                                self.trigger_refresh_subscription(sub.id.clone(), sub.url.clone());
                            }
                        });
                    });
                    ui.add_space(4.0);

                    if !is_collapsed {
                        for p in sub_profiles {
                            self.render_profile_row(ui, p, row_idx, anim_t);
                            row_idx += 1;
                        }
                    }
                    ui.add_space(6.0);
                }

                let standalone: Vec<&aida67_core::ServerProfile> = profiles
                    .iter()
                    .filter(|p| {
                        let is_standalone = p
                            .subscription_id
                            .as_deref()
                            .map(|id| !known_sub_ids.contains(id))
                            .unwrap_or(true);
                        is_standalone
                            && (q.is_empty()
                                || p.name.to_lowercase().contains(&q)
                                || p.country_code.as_deref().unwrap_or("").to_lowercase().contains(&q)
                                || p.subtitle.as_deref().unwrap_or("").to_lowercase().contains(&q))
                    })
                    .collect();

                if !standalone.is_empty() {
                    if !subs.is_empty() {
                        ui.label(semi_text(format!("Отдельные ключи ({})", standalone.len()), 12.5, TEXT_MUTED));
                        ui.add_space(4.0);
                    }
                    for p in standalone {
                        self.render_profile_row(ui, p, row_idx, anim_t);
                        row_idx += 1;
                    }
                }
            });
    }

    fn render_profile_row(&mut self, ui: &mut egui::Ui, p: &aida67_core::ServerProfile, row_idx: usize, anim_t: f32) {

                    let selected = self.state.active_profile_id.as_deref() == Some(p.id.as_str());
                    let row_w = (ui.available_width() - 4.0).max(160.0);
                    let row_h = 54.0_f32;
                    let (row_rect, resp) = ui.allocate_exact_size(
                        Vec2::new(row_w, row_h),
                        egui::Sense::click(),
                    );
                    let hovered = resp.hovered();
                    if hovered {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }

                    let bg = if selected {
                        BG_ELEVATED
                    } else if hovered {
                        BG_HOVER
                    } else {
                        BG_SURFACE
                    };
                    let border = if selected {
                        TEXT_PRIMARY
                    } else if hovered {
                        BORDER_STRONG
                    } else {
                        BORDER_SUBTLE
                    };

                    let painter = ui.painter();
                    painter.rect_filled(row_rect, Rounding::same(10.0), bg);
                    painter.rect_stroke(row_rect, Rounding::same(10.0), Stroke::new(1.0_f32, border));

                    // Left: crisp 30px colored circular country flag.
                    let flag_center = egui::Pos2::new(row_rect.left() + 28.0, row_rect.center().y);
                    let code = p.country_code.as_deref().unwrap_or("");
                    draw_country_flag(painter, flag_center, 15.0, code);

                    // Middle: Country name + subtle 1-line subtitle.
                    let name_max = ((row_w - 138.0) / 7.6).clamp(12.0, 34.0) as usize;
                    let sub_max = ((row_w - 138.0) / 6.0).clamp(14.0, 44.0) as usize;
                    let text_x = row_rect.left() + 54.0;
                    painter.text(
                        egui::Pos2::new(text_x, row_rect.center().y - 8.5),
                        egui::Align2::LEFT_CENTER,
                        truncate_chars(&p.name, name_max),
                        egui::FontId::new(
                            14.0,
                            egui::FontFamily::Name(if selected { ui_kit::FAMILY_SEMI } else { ui_kit::FAMILY_MED }.into()),
                        ),
                        TEXT_PRIMARY,
                    );

                    let sub_line = if let Some(s) = &p.subtitle {
                        truncate_chars(s, sub_max)
                    } else if !p.balancer_nodes.is_empty() {
                        format!("{} узлов · {} {}", p.balancer_nodes.len() + 1, p.protocol.label(), p.security.label())
                    } else {
                        format!("{} {}", p.protocol.label(), p.security.label())
                    };
                    painter.text(
                        egui::Pos2::new(text_x, row_rect.center().y + 10.5),
                        egui::Align2::LEFT_CENTER,
                        sub_line,
                        egui::FontId::new(11.5, egui::FontFamily::Proportional),
                        TEXT_MUTED,
                    );

                    // Right: live animated ping loader while measuring, or tabular monospace ping + active dot.
                    let right_x = row_rect.right() - 16.0;
                    if selected {
                        painter.circle_filled(egui::Pos2::new(right_x - 3.0, row_rect.center().y), 3.8, TEXT_PRIMARY);
                    }
                    let ping_x = if selected { right_x - 16.0 } else { right_x };
                    if self.pinging {
                        let spin_c = egui::Pos2::new(ping_x - 7.0, row_rect.center().y);
                        draw_ping_spinner(painter, spin_c, 5.5, anim_t, row_idx as f32 * 0.32);
                        painter.text(
                            egui::Pos2::new(ping_x - 18.0, row_rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            "пинг…",
                            egui::FontId::new(11.5, egui::FontFamily::Monospace),
                            TEXT_SECONDARY,
                        );
                    } else {
                        let ping_str = p
                            .last_ping_ms
                            .map(|ms| format!("{ms} ms"))
                            .unwrap_or_else(|| "—".to_string());
                        painter.text(
                            egui::Pos2::new(ping_x, row_rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            ping_str,
                            egui::FontId::new(12.0, egui::FontFamily::Monospace),
                            if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        );
                    }

                    if resp.clicked() {
                        let changed = self.state.active_profile_id.as_deref() != Some(p.id.as_str());
                        self.state.active_profile_id = Some(p.id.clone());
                        self.persist_state();
                        if changed && self.connected && !self.busy {
                            self.trigger_connect();
                        }
                    }
                    ui.add_space(6.0);
    }

    fn render_bypass(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(bold_text("Обход РФ и программы", 19.0, TEXT_PRIMARY));
                ui.label(body_text("Госуслуги, банки РФ и выбранные программы всегда работают напрямую без VPN", 12.5, TEXT_SECONDARY));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut smart = self.state.bypass_config.smart_ru_enabled;
                if toggle_switch(ui, &mut smart).changed() {
                    self.state.bypass_config.smart_ru_enabled = smart;
                    self.persist_state();
                }
                ui.label(med_text("Автообход РФ", 13.0, TEXT_PRIMARY));
            });
        });

        ui.add_space(14.0);

        // Background animation mode toggle (controls unfocused FPS vs frozen eco state).
        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 60.0).max(180.0));
                    ui.label(semi_text("Анимация орбит в фоне", 13.5, TEXT_PRIMARY));
                    ui.label(body_text(
                        "Выкл — орбиты замирают без фокуса (без лагов и лишнего CPU). Вкл — плавные 30 FPS всегда.",
                        12.0,
                        TEXT_MUTED,
                    ));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut bg_anim = self.state.animate_when_unfocused;
                    if toggle_switch(ui, &mut bg_anim).changed() {
                        self.state.animate_when_unfocused = bg_anim;
                        self.persist_state();
                    }
                });
            });
        });

        ui.add_space(10.0);

        let presets: Vec<_> = DEFAULT_RU_PRESETS.iter().take(4).collect();
        ui.columns(2, |cols| {
            for (idx, preset) in presets.iter().enumerate() {
                let col = &mut cols[idx % 2];
                surface_card().show(col, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width() - 56.0);
                            ui.label(semi_text(preset.title_ru, 13.5, TEXT_PRIMARY));
                            ui.label(body_text(preset.description_ru, 12.0, TEXT_MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut on = self.state.bypass_config.enabled_categories.contains(&preset.id);
                            if toggle_switch(ui, &mut on).changed() {
                                self.state.bypass_config.set_category(preset.id, on);
                                self.persist_state();
                            }
                        });
                    });
                });
                col.add_space(8.0);
            }
        });

        ui.add_space(4.0);

        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semi_text("Программы Linux без VPN", 14.0, TEXT_PRIMARY));
                pill_badge(ui, &self.state.bypass_config.excluded_linux_apps.len().to_string(), false);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(
                        ui,
                        if self.show_only_excluded { "Все программы" } else { "Только без VPN" },
                        None,
                        BtnKind::Secondary,
                        Vec2::new(0.0, 30.0),
                        true,
                    )
                    .clicked()
                    {
                        self.show_only_excluded = !self.show_only_excluded;
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                Frame::none()
                    .fill(BG_INPUT)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(10.0, 7.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                            draw_icon(ui.painter(), ir, IconKind::Search, TEXT_MUTED);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.app_search)
                                    .frame(false)
                                    .hint_text("Поиск программы…")
                                    .desired_width(220.0),
                            );
                        });
                    });

                Frame::none()
                    .fill(BG_INPUT)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(10.0, 7.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.custom_app_input)
                                .frame(false)
                                .hint_text("Процесс (firefox)")
                                .desired_width(180.0),
                        );
                    });
                if styled_button(ui, "Добавить", Some(IconKind::Plus), BtnKind::Secondary, Vec2::new(0.0, 32.0), true).clicked() {
                    let name = self.custom_app_input.trim().to_string();
                    if !name.is_empty() {
                        self.state.bypass_config.excluded_linux_apps.insert(name);
                        self.custom_app_input.clear();
                        self.persist_state();
                    }
                }
            });

            ui.add_space(8.0);
            let query = self.app_search.trim().to_lowercase();
            let apps = self.installed_apps.clone();
            egui::ScrollArea::vertical().max_height(185.0).show(ui, |ui| {
                for app in apps {
                    let excluded_now = self.state.bypass_config.excluded_linux_apps.contains(&app.binary);
                    if self.show_only_excluded && !excluded_now {
                        continue;
                    }
                    if !query.is_empty()
                        && !app.name.to_lowercase().contains(&query)
                        && !app.binary.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.label(med_text(&app.name, 13.0, TEXT_PRIMARY));
                        ui.label(mono_text(&app.binary, 11.0, TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut excluded = excluded_now;
                            if toggle_switch(ui, &mut excluded).changed() {
                                if excluded {
                                    self.state.bypass_config.excluded_linux_apps.insert(app.binary.clone());
                                } else {
                                    self.state.bypass_config.excluded_linux_apps.remove(&app.binary);
                                }
                                self.persist_state();
                            }
                        });
                    });
                    ui.separator();
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                Frame::none()
                    .fill(BG_INPUT)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(10.0, 7.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.custom_domain_input)
                                .frame(false)
                                .hint_text("Свой домен без VPN (mybank.ru)")
                                .desired_width(250.0),
                        );
                    });
                if styled_button(ui, "Добавить домен", Some(IconKind::Plus), BtnKind::Secondary, Vec2::new(0.0, 32.0), true).clicked() {
                    let dom = self.custom_domain_input.trim().to_string();
                    if !dom.is_empty() {
                        self.state.bypass_config.custom_bypass_domains.push(dom);
                        self.custom_domain_input.clear();
                        self.persist_state();
                    }
                }
            });
            if !self.state.bypass_config.custom_bypass_domains.is_empty() {
                ui.add_space(6.0);
                let domains = self.state.bypass_config.custom_bypass_domains.clone();
                ui.horizontal_wrapped(|ui| {
                    for dom in domains {
                        if styled_button(ui, &format!("{dom} ×"), None, BtnKind::Subtle, Vec2::new(0.0, 26.0), true).clicked() {
                            self.state.bypass_config.custom_bypass_domains.retain(|d| d != &dom);
                            self.persist_state();
                        }
                    }
                });
            }
        });
    }

    fn render_logs(&mut self, ui: &mut egui::Ui) {
        ui.label(bold_text("Журнал и настройки ядра", 19.0, TEXT_PRIMARY));
        ui.add_space(12.0);

        surface_card().show(ui, |ui| {
            ui.label(semi_text("Ядро маршрутизации", 13.5, TEXT_PRIMARY));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for pref in [
                    EnginePreference::Auto,
                    EnginePreference::NativeRust,
                    EnginePreference::SingBox,
                    EnginePreference::Xray,
                ] {
                    let selected = self.state.engine_pref == pref;
                    if styled_button(
                        ui,
                        pref.label_ru(),
                        None,
                        if selected { BtnKind::Primary } else { BtnKind::Secondary },
                        Vec2::new(0.0, 32.0),
                        true,
                    )
                    .clicked()
                    {
                        self.state.engine_pref = pref;
                        self.persist_state();
                    }
                }
            });

            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                let mut sp = self.state.system_proxy_enabled;
                if toggle_switch(ui, &mut sp).changed() {
                    self.state.system_proxy_enabled = sp;
                    self.persist_state();
                }
                ui.label(med_text("Системный прокси GNOME/KDE (резерв без TUN)", 12.5, TEXT_PRIMARY));

                ui.add_space(12.0);
                if styled_button(
                    ui,
                    if self.tun_cap_granted { "Права TUN активны" } else { "Выдать права TUN" },
                    Some(IconKind::Shield),
                    if self.tun_cap_granted { BtnKind::Subtle } else { BtnKind::Primary },
                    Vec2::new(0.0, 32.0),
                    !self.busy && !self.tun_cap_granted,
                )
                .clicked()
                {
                    self.trigger_grant_tun_cap();
                }

                if styled_button(ui, "Ссылки aida67://", Some(IconKind::Share), BtnKind::Secondary, Vec2::new(0.0, 32.0), true).clicked() {
                    let _ = Command::new("aida67-cli").arg("install-desktop").spawn();
                    self.set_toast("Обработчик ссылок aida67:// обновлён", false);
                }
            });

            if !self.state.subscriptions.is_empty() {
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(semi_text("Управление подписками", 13.0, TEXT_PRIMARY));
                ui.add_space(6.0);
                let subs = self.state.subscriptions.clone();
                for sub in subs {
                    ui.horizontal(|ui| {
                        ui.label(med_text(&sub.title, 12.5, TEXT_PRIMARY));
                        ui.label(mono_text(format!("{} лок.", sub.profile_ids.len()), 11.0, TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if styled_button(ui, "Удалить", Some(IconKind::Trash), BtnKind::Danger, Vec2::new(0.0, 28.0), true).clicked() {
                                self.state.remove_subscription(&sub.id);
                                self.persist_state();
                            }
                            if styled_button(ui, "Поделиться", Some(IconKind::Share), BtnKind::Secondary, Vec2::new(0.0, 28.0), true).clicked() {
                                self.share_target(Some(&sub.id));
                            }
                        });
                    });
                }
            }
        });

        ui.add_space(10.0);
        let logs = self.engine.logs();
        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semi_text("Логи движка", 13.5, TEXT_PRIMARY));
                if !self.active_endpoints.is_empty() {
                    ui.label(mono_text(&self.active_endpoints, 11.0, TEXT_MUTED));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(ui, "Очистить", Some(IconKind::Trash), BtnKind::Subtle, Vec2::new(0.0, 28.0), true).clicked() {
                        self.engine.telemetry().clear_logs();
                    }
                    if styled_button(ui, "Копировать", Some(IconKind::Copy), BtnKind::Secondary, Vec2::new(0.0, 28.0), true).clicked() {
                        let text = logs
                            .iter()
                            .map(|l| format!("[{}] {}", l.timestamp, l.message))
                            .collect::<Vec<_>>()
                            .join("\n");
                        copy_to_clipboard(&text);
                        self.set_toast("Логи скопированы", false);
                    }
                });
            });
            ui.add_space(8.0);
            Frame::none()
                .fill(BG_INPUT)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(9.0))
                .inner_margin(Margin::same(12.0))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .max_height(250.0)
                        .show(ui, |ui| {
                            if logs.is_empty() {
                                ui.label(mono_text("Ожидание подключения…", 11.5, TEXT_MUTED));
                            }
                            for line in logs {
                                let color = match line.level {
                                    LogLevel::Info => TEXT_SECONDARY,
                                    LogLevel::Warn | LogLevel::Error => TEXT_PRIMARY,
                                };
                                ui.label(mono_text(format!("[{}] {}", line.timestamp, line.message), 11.5, color));
                            }
                        });
                });
        });
    }

    fn trigger_speed_test(&mut self) {
        let Some(proxy_url) = self.active_http_proxy.clone() else {
            return;
        };
        self.speed_testing = true;
        let events = Arc::clone(&self.events);
        self.rt.spawn(async move {
            let summary = measure_tunnel_speed(&proxy_url)
                .await
                .unwrap_or_else(|| "таймаут замера".to_string());
            Self::push_event(&events, BgEvent::SpeedMeasured(summary));
        });
    }

    fn render_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, is_error, at)) = self.toast.as_ref() else {
            return;
        };
        if at.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        let border = if *is_error { TEXT_PRIMARY } else { BORDER_STRONG };
        let message = msg.clone();
        let max_w = (ctx.screen_rect().width() - 48.0).clamp(240.0, 460.0);
        egui::Area::new(egui::Id::new("aida67_toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -20.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(Color32::from_rgb(0x16, 0x16, 0x1A))
                    .stroke(Stroke::new(1.0_f32, border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(14.0, 10.0))
                    .show(ui, |ui| {
                        ui.set_max_width(max_w);
                        ui.horizontal(|ui| {
                            ui.label(med_text(message, 12.5, TEXT_PRIMARY));
                            if styled_button(ui, "×", None, BtnKind::Subtle, Vec2::new(22.0, 22.0), true).clicked() {
                                self.toast = None;
                            }
                        });
                    });
            });
    }
}

impl eframe::App for Aida67App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        let focused = ctx.input(|i| i.focused);
        let should_animate = self.busy
            || self.pinging
            || self.speed_testing
            || ((focused || self.state.animate_when_unfocused) && self.view == View::Home);
        if should_animate {
            self.last_anim_time = ctx.input(|i| i.time) as f32;
        }
        // Keep 30-40 FPS when animating (focused OR user enabled background animation);
        // otherwise freeze last_anim_time cleanly and refresh telemetry at 1 Hz with zero stutter.
        let repaint_ms = if self.busy || self.pinging || self.speed_testing {
            25
        } else if (focused || self.state.animate_when_unfocused) && self.view == View::Home {
            33
        } else if self.ping_cooldown_secs_left() > 0 || self.connected {
            1000
        } else {
            2000
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

        egui::TopBottomPanel::top("aida67_topbar")
            .exact_height(54.0)
            .frame(
                Frame::none()
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(20.0, 10.0))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| self.render_top_bar(ui));

        egui::CentralPanel::default()
            .frame(Frame::none().fill(BG_CANVAS).inner_margin(Margin::symmetric(22.0, 18.0)))
            .show(ctx, |ui| match self.view {
                View::Home => self.render_home(ui),
                View::Bypass => self.render_bypass(ui),
                View::Logs => self.render_logs(ui),
            });

        self.render_toast(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Ensure child sing-box and system proxy settings are always cleaned up on GUI exit.
        if self.connected && self.state.system_proxy_enabled {
            set_system_proxy(
                false,
                self.state.local_socks_port,
                self.state.local_http_port,
            );
        }
        self.rt.block_on(self.engine.stop());
    }
}

async fn measure_tunnel_speed(http_proxy_url: &str) -> Option<String> {
    let proxy = reqwest::Proxy::all(http_proxy_url).ok()?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;

    // Warm connection + measure real HTTP 204 round-trip latency.
    let _ = client.get("https://www.gstatic.com/generate_204").send().await.ok()?;
    let t_rtt = Instant::now();
    let _ = client.get("https://www.gstatic.com/generate_204").send().await.ok()?;
    let rtt_ms = t_rtt.elapsed().as_millis();

    // Measure 10 MB stream throughput through the active VPN tunnel.
    let t_dl = Instant::now();
    let resp = client
        .get("https://speed.cloudflare.com/__down?bytes=10000000")
        .send()
        .await
        .ok()?;
    let bytes = resp.bytes().await.ok()?;
    let secs = t_dl.elapsed().as_secs_f64().max(0.05);
    let mbps = (bytes.len() as f64 * 8.0) / (secs * 1_000_000.0);
    Some(format!("{mbps:.0} Мбит/с · {rtt_ms} мс"))
}

async fn probe_exit_ip(http_proxy_url: &str) -> Option<String> {
    let proxy = reqwest::Proxy::all(http_proxy_url).ok()?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(6))
        .build()
        .ok()?;
    let resp = client.get("https://api.ipify.org").send().await.ok()?;
    let text = resp.text().await.ok()?;
    let ip = text.trim();
    if !ip.is_empty() && ip.len() <= 45 {
        Some(ip.to_string())
    } else {
        None
    }
}

fn strip_cell(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(body_text(label, 11.0, TEXT_MUTED));
        ui.add_space(2.0);
        ui.label(mono_text(value, 13.0, TEXT_PRIMARY));
    });
}

fn load_icon_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, &img.into_raw());
    Some(ctx.load_texture("aida67_icon", color_img, egui::TextureOptions::LINEAR))
}

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() { format!("{collected}…") } else { collected }
}

fn copy_to_clipboard(text: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(text.to_string());
    }
    let _ = Command::new("wl-copy").arg(text).status();
}

fn read_clipboard() -> Option<String> {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(text) = cb.get_text() {
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
    }
    None
}

/// Applies or clears system proxy settings across GNOME/KDE (Linux) and WinINet Registry (Windows).
fn set_system_proxy(enable: bool, socks_port: u16, http_port: u16) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = socks_port;
        let reg_path = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        if enable {
            let _ = Command::new("reg")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["add", reg_path, "/v", "ProxyEnable", "/t", "REG_DWORD", "/d", "1", "/f"])
                .status();
            let _ = Command::new("reg")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["add", reg_path, "/v", "ProxyServer", "/t", "REG_SZ", "/d", &format!("127.0.0.1:{http_port}"), "/f"])
                .status();
            let _ = Command::new("reg")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["add", reg_path, "/v", "ProxyOverride", "/t", "REG_SZ", "/d", "localhost;127.*;10.*;192.168.*;*.ru;*.local;<local>", "/f"])
                .status();
        } else {
            let _ = Command::new("reg")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["add", reg_path, "/v", "ProxyEnable", "/t", "REG_DWORD", "/d", "0", "/f"])
                .status();
        }
        return;
    }
    #[cfg(not(target_os = "windows"))]
    if enable {
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy", "mode", "manual"]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.http", "host", "127.0.0.1"]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.http", "port", &http_port.to_string()]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.https", "host", "127.0.0.1"]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.https", "port", &http_port.to_string()]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.socks", "host", "127.0.0.1"]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.socks", "port", &socks_port.to_string()]).status();
        let _ = Command::new("kwriteconfig6").args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "ProxyType", "1"]).status();
        let _ = Command::new("kwriteconfig6").args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "httpProxy", &format!("http://127.0.0.1:{http_port}")]).status();
        let _ = Command::new("kwriteconfig6").args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "httpsProxy", &format!("http://127.0.0.1:{http_port}")]).status();
        let _ = Command::new("kwriteconfig6").args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "socksProxy", &format!("socks://127.0.0.1:{socks_port}")]).status();
    } else {
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy", "mode", "none"]).status();
        let _ = Command::new("kwriteconfig6").args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "ProxyType", "0"]).status();
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} ГБ", b / GB)
    } else if b >= MB {
        format!("{:.1} МБ", b / MB)
    } else if b >= KB {
        format!("{:.0} КБ", b / KB)
    } else {
        format!("{bytes} Б")
    }
}

fn format_bps(bps: u64) -> String {
    format!("{}/с", format_bytes(bps))
}

fn format_uptime(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(all(target_os = "windows", feature = "embed-singbox"))]
const EMBEDDED_SINGBOX_GZ: &[u8] = include_bytes!("../../../assets/sing-box-win64.exe.gz");

/// Extracts the embedded `sing-box.exe` into `%LOCALAPPDATA%\aida67\bin\sing-box.exe` on first launch
/// so Windows users can run a single standalone `AIDA67.exe` with zero archive extraction.
#[cfg(all(target_os = "windows", feature = "embed-singbox"))]
fn ensure_embedded_singbox() {
    use std::io::Read;
    let Ok(base) = std::env::var("LOCALAPPDATA") else {
        return;
    };
    let bin_dir = PathBuf::from(base).join("aida67").join("bin");
    let target = bin_dir.join("sing-box.exe");
    let marker = bin_dir.join("sing-box.version");
    const EXPECTED_VERSION: &str = "1.14.12";

    if target.is_file()
        && std::fs::read_to_string(&marker)
            .map(|s| s.trim() == EXPECTED_VERSION)
            .unwrap_or(false)
    {
        return;
    }

    if std::fs::create_dir_all(&bin_dir).is_err() {
        return;
    }
    let tmp = bin_dir.join("sing-box.exe.tmp");
    let mut decoder = flate2::read::GzDecoder::new(EMBEDDED_SINGBOX_GZ);
    let mut out_bytes = Vec::new();
    if decoder.read_to_end(&mut out_bytes).is_ok() && !out_bytes.is_empty() {
        if std::fs::write(&tmp, &out_bytes).is_ok() {
            let _ = std::fs::remove_file(&target);
            if std::fs::rename(&tmp, &target).is_ok() {
                let _ = std::fs::write(&marker, EXPECTED_VERSION);
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    #[cfg(all(target_os = "windows", feature = "embed-singbox"))]
    ensure_embedded_singbox();

    let startup_uri = std::env::args()
        .skip(1)
        .find(|a| a.starts_with("aida67://") || a.starts_with("happ://") || a.contains("#share="));

    #[cfg(target_os = "windows")]
    let gl_fallback = std::env::args().any(|a| a == "--gl-fallback");

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AIDA67")
        .with_inner_size([1020.0, 660.0])
        .with_min_inner_size([640.0, 520.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    #[cfg(target_os = "windows")]
    {
        // Prefer hardware DirectX 12 (`wgpu`) on real Windows PCs; automatically fall back to
        // bundled Mesa3D OpenGL 4.5 (`glow`) on VMs and RDP sessions without 3D GPU adapters.
        options.renderer = if gl_fallback {
            eframe::Renderer::Glow
        } else {
            eframe::Renderer::Wgpu
        };
    }

    let uri_for_app = startup_uri.clone();
    let result = eframe::run_native(
        "AIDA67",
        options,
        Box::new(move |cc| {
            let app = Aida67App::new(cc, uri_for_app.clone()).map_err(|e| {
                Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
                    as Box<dyn std::error::Error + Send + Sync>
            })?;
            Ok(Box::new(app))
        }),
    );

    #[cfg(target_os = "windows")]
    if let Err(ref err) = result {
        if !gl_fallback {
            // Re-exec in a fresh process with `--gl-fallback` to avoid winit's single-EventLoop limit.
            if let Ok(exe) = std::env::current_exe() {
                let mut cmd = Command::new(exe);
                cmd.arg("--gl-fallback");
                if let Some(uri) = startup_uri {
                    cmd.arg(uri);
                }
                if cmd.spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        let log_path = std::env::temp_dir().join("aida67-gui-error.log");
        let _ = std::fs::write(&log_path, format!("AIDA67 startup error:\n{err}\n"));
    }

    result
}

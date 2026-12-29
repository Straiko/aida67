//! Classic black-and-white Comet-style desktop client for AIDA67 VPN (`eframe`/`egui`).

mod apps;
mod ui_kit;

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aida67_core::{
    default_config_dir, encode_share_url, fetch_subscription, import_any, load_state,
    pick_fastest, ping_profiles, save_state, AppState, EnginePreference, ImportOutcome,
    RoutingMode, SharePayload, DEFAULT_RU_PRESETS,
};
use aida67_engine::{AidaEngine, EngineConfig, LogLevel};
use apps::{scan_installed_apps, DesktopApp};
use eframe::egui::{self, Color32, Frame, Margin, Rounding, Stroke, TextureHandle, Vec2};
use tokio::runtime::Runtime;
use ui_kit::{
    body_text, bold_text, comet_power_button, configure_fonts, configure_theme, draw_icon,
    med_text, mono_text, nav_item, pill_badge, segmented_control, semi_text, styled_button,
    surface_card, toggle_switch, BtnKind, IconKind, BG_CANVAS, BG_ELEVATED, BG_INPUT, BG_SIDEBAR,
    BG_SURFACE, BORDER_STRONG, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/aida67-256.png");
const SIDEBAR_WIDTH: f32 = 216.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Start,
    Servers,
    Bypass,
    Logs,
}

enum BgEvent {
    StateUpdated { state: AppState, toast: String },
    Error(String),
    Connected { backend: String, socks: String, http: String },
    Disconnected,
}

struct Aida67App {
    rt: Runtime,
    cfg_dir: PathBuf,
    state: AppState,
    engine: Arc<AidaEngine>,
    events: Arc<Mutex<Vec<BgEvent>>>,
    tab: Tab,
    connected: bool,
    busy: bool,
    active_backend: String,
    active_endpoints: String,
    import_input: String,
    server_search: String,
    app_search: String,
    custom_domain_input: String,
    custom_app_input: String,
    installed_apps: Vec<DesktopApp>,
    last_share_url: Option<String>,
    toast: Option<(String, bool, Instant)>, // (message, is_error, created_at)
    icon_tex: Option<TextureHandle>,
    show_only_excluded: bool,
}

impl Aida67App {
    fn new(cc: &eframe::CreationContext<'_>, startup_uri: Option<String>) -> anyhow::Result<Self> {
        configure_fonts(&cc.egui_ctx);
        configure_theme(&cc.egui_ctx);

        let icon_tex = load_icon_texture(&cc.egui_ctx);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;

        let cfg_dir = default_config_dir();
        let state = load_state(&cfg_dir).unwrap_or_default();
        let installed_apps = scan_installed_apps();

        let mut app = Self {
            rt,
            cfg_dir,
            state,
            engine: Arc::new(AidaEngine::new()),
            events: Arc::new(Mutex::new(Vec::new())),
            tab: Tab::Start,
            connected: false,
            busy: false,
            active_backend: "stopped".to_string(),
            active_endpoints: String::new(),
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
        };

        if let Some(uri) = startup_uri {
            app.tab = Tab::Servers;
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
            self.busy = false;
            match ev {
                BgEvent::StateUpdated { state, toast } => {
                    self.state = state;
                    self.set_toast(toast, false);
                }
                BgEvent::Error(msg) => {
                    self.set_toast(msg, true);
                }
                BgEvent::Connected { backend, socks, http } => {
                    self.connected = true;
                    self.active_backend = backend;
                    self.active_endpoints = format!("SOCKS5 {socks}  ·  HTTP {http}");
                    self.set_toast("Подключение установлено", false);
                }
                BgEvent::Disconnected => {
                    self.connected = false;
                    self.active_backend = "stopped".to_string();
                    self.active_endpoints.clear();
                    self.set_toast("Отключено", false);
                }
            }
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
                        "Добавлена подписка «{}» ({} серв.)",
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
                    let msg = format!("Добавлен сервер «{}»", profile.name);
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

    fn trigger_ping_all(&mut self) {
        if self.state.profiles.is_empty() {
            self.set_toast("Сначала добавьте подписку", true);
            return;
        }
        self.busy = true;
        let cfg_dir = self.cfg_dir.clone();
        let mut st = self.state.clone();
        let events = Arc::clone(&self.events);
        self.rt.spawn(async move {
            let reachable = ping_profiles(&mut st.profiles, Duration::from_secs(3)).await;
            let _ = save_state(&cfg_dir, &st);
            let total = st.profiles.len();
            Self::push_event(
                &events,
                BgEvent::StateUpdated {
                    state: st,
                    toast: format!("Доступно {reachable} из {total} серверов"),
                },
            );
        });
    }

    fn trigger_connect(&mut self) {
        let Some(profile) = self.state.active_profile().cloned() else {
            self.set_toast("Добавьте подписку во вкладке «Серверы»", true);
            self.tab = Tab::Servers;
            return;
        };
        self.busy = true;
        let engine = Arc::clone(&self.engine);
        let events = Arc::clone(&self.events);
        let sys_proxy = self.state.system_proxy_enabled;
        let cfg = EngineConfig {
            profile,
            routing_mode: self.state.routing_mode,
            bypass: self.state.bypass_config.clone(),
            preference: self.state.engine_pref,
            socks_port: self.state.local_socks_port,
            http_port: self.state.local_http_port,
            tun_fd: None,
            protect_fn: None,
        };
        self.rt.spawn(async move {
            match engine.start(cfg).await {
                Ok((socks, http, backend)) => {
                    if sys_proxy {
                        set_gnome_proxy(true, socks.port(), http.port());
                    }
                    Self::push_event(
                        &events,
                        BgEvent::Connected {
                            backend: backend.label().to_string(),
                            socks: socks.to_string(),
                            http: http.to_string(),
                        },
                    );
                }
                Err(e) => Self::push_event(&events, BgEvent::Error(e.to_string())),
            }
        });
    }

    fn trigger_disconnect(&mut self) {
        self.busy = true;
        let engine = Arc::clone(&self.engine);
        let events = Arc::clone(&self.events);
        let sys_proxy = self.state.system_proxy_enabled;
        self.rt.spawn(async move {
            if sys_proxy {
                set_gnome_proxy(false, 10808, 10809);
            }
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
                self.set_toast("Ссылка для обмена скопирована", false);
            }
            Err(e) => self.set_toast(format!("Ошибка ссылки: {e}"), true),
        }
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if let Some(tex) = &self.icon_tex {
                ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(34.0)).rounding(Rounding::same(8.0)));
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(bold_text("AIDA67", 17.0, TEXT_PRIMARY));
                ui.label(mono_text("v0.2.1", 10.5, TEXT_MUTED));
            });
        });

        ui.add_space(28.0);
        for (tab, label, icon) in [
            (Tab::Start, "Старт", IconKind::Start),
            (Tab::Servers, "Серверы", IconKind::Servers),
            (Tab::Bypass, "Обход РФ", IconKind::Shield),
            (Tab::Logs, "Журнал", IconKind::Logs),
        ] {
            if nav_item(ui, label, icon, self.tab == tab).clicked() {
                self.tab = tab;
            }
            ui.add_space(2.0);
        }

        let bottom_reserve = 112.0;
        let spacer_h = (ui.available_height() - bottom_reserve).max(20.0);
        ui.add_space(spacer_h);

        ui.separator();
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
            if self.connected {
                ui.painter().circle_filled(dot_r.center(), 3.8, TEXT_PRIMARY);
            } else {
                ui.painter().circle_stroke(dot_r.center(), 3.6, Stroke::new(1.2_f32, TEXT_MUTED));
            }
            let status_txt = if self.connected {
                "Подключено"
            } else if self.busy {
                "Подключение…"
            } else {
                "Ожидание"
            };
            ui.label(med_text(status_txt, 12.5, if self.connected { TEXT_PRIMARY } else { TEXT_SECONDARY }));
        });

        let active_name = self
            .state
            .active_profile()
            .map(|p| truncate_chars(&p.name, 22))
            .unwrap_or_else(|| "Сервер не выбран".to_string());
        ui.label(body_text(active_name, 12.0, TEXT_MUTED));

        ui.add_space(10.0);
        if styled_button(
            ui,
            "Поделиться",
            Some(IconKind::Share),
            BtnKind::Secondary,
            Vec2::new(ui.available_width(), 34.0),
            true,
        )
        .clicked()
        {
            self.share_target(None);
        }
    }

    fn render_start(&mut self, ui: &mut egui::Ui) {
        let snap = self.engine.snapshot();

        // Quiet editorial top bar.
        ui.horizontal(|ui| {
            ui.label(bold_text("AIDA67", 20.0, TEXT_PRIMARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pill_badge(
                    ui,
                    if self.connected { "В СЕТИ" } else { "ОЖИДАНИЕ" },
                    self.connected,
                );
                if self.state.bypass_config.smart_ru_enabled {
                    pill_badge(ui, "РФ НАПРЯМУЮ", false);
                }
            });
        });

        // Open, breathable Comet centerpiece stage.
        let stage_top = ((ui.available_height() - 470.0) * 0.42).max(18.0);
        ui.add_space(stage_top);

        ui.vertical_centered(|ui| {
            let dial = comet_power_button(ui, self.connected, self.busy);
            if dial.clicked() && !self.busy {
                if self.connected {
                    self.trigger_disconnect();
                } else {
                    self.trigger_connect();
                }
            }

            ui.add_space(14.0);

            if let Some(p) = self.state.active_profile() {
                ui.label(semi_text(&p.name, 19.0, TEXT_PRIMARY));
                ui.add_space(4.0);
                let ping = p
                    .last_ping_ms
                    .map(|ms| format!("{ms} ms"))
                    .unwrap_or_else(|| "—".to_string());
                let backend_label = if self.connected {
                    self.active_backend.as_str()
                } else if p.supports_native_rust() {
                    "pure-rust"
                } else {
                    "sing-box"
                };
                let nodes_info = if p.balancer_nodes.is_empty() {
                    String::new()
                } else {
                    format!("  ·  {} узл.", p.balancer_nodes.len() + 1)
                };
                ui.label(mono_text(
                    format!("{} {}{nodes_info}  ·  {ping}  ·  {backend_label}", p.protocol.label(), p.security.label()),
                    12.0,
                    TEXT_SECONDARY,
                ));
                if !self.active_endpoints.is_empty() {
                    ui.add_space(4.0);
                    ui.label(mono_text(&self.active_endpoints, 11.0, TEXT_MUTED));
                }
            } else {
                ui.label(semi_text("Подписка не добавлена", 18.0, TEXT_PRIMARY));
                ui.add_space(6.0);
                if styled_button(ui, "Добавить подписку", Some(IconKind::Plus), BtnKind::Primary, Vec2::new(200.0, 38.0), true).clicked() {
                    self.tab = Tab::Servers;
                }
            }

            ui.add_space(24.0);

            // Fixed-width single-row segmented control (never wraps).
            let current_idx = match self.state.routing_mode {
                RoutingMode::SmartBypass => 0,
                RoutingMode::Global => 1,
                RoutingMode::Direct => 2,
            };
            if let Some(new_idx) = segmented_control(ui, &["Умный обход", "Весь трафик", "Напрямую"], current_idx) {
                self.state.routing_mode = match new_idx {
                    0 => RoutingMode::SmartBypass,
                    1 => RoutingMode::Global,
                    _ => RoutingMode::Direct,
                };
                self.persist_state();
            }
        });

        // Push single monochrome telemetry strip cleanly toward bottom.
        let gap = (ui.available_height() - 102.0).max(26.0);
        ui.add_space(gap);

        Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(12.0))
            .inner_margin(Margin::symmetric(20.0, 14.0))
            .show(ui, |ui| {
                ui.columns(5, |cols| {
                    strip_cell(&mut cols[0], "Скачивание", &format_bps(snap.rx_bps));
                    strip_cell(&mut cols[1], "Отдача", &format_bps(snap.tx_bps));
                    strip_cell(
                        &mut cols[2],
                        "Трафик",
                        &format_bytes(snap.rx_bytes.saturating_add(snap.tx_bytes)),
                    );
                    strip_cell(&mut cols[3], "Аптайм", &format_uptime(snap.uptime_secs));
                    strip_cell(
                        &mut cols[4],
                        "Обход РФ",
                        &format!("{} дом.", self.state.bypass_config.active_domains().len()),
                    );
                });
            });
    }

    fn render_servers(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(bold_text("Серверы и подписки", 20.0, TEXT_PRIMARY));
                ui.label(body_text("Happ, Sing-box, Xray, Clash, VLESS / REALITY, Trojan, Shadowsocks", 12.5, TEXT_SECONDARY));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if styled_button(ui, "Авто-быстрый", Some(IconKind::Zap), BtnKind::Secondary, Vec2::new(0.0, 34.0), !self.state.profiles.is_empty()).clicked() {
                    if let Some(id) = pick_fastest(&self.state.profiles) {
                        self.state.active_profile_id = Some(id);
                        self.persist_state();
                        self.set_toast("Выбран сервер с лучшим пингом", false);
                    } else {
                        self.set_toast("Сначала нажмите «Пинг всех»", true);
                    }
                }
                if styled_button(ui, "Пинг всех", Some(IconKind::Refresh), BtnKind::Secondary, Vec2::new(0.0, 34.0), !self.busy && !self.state.profiles.is_empty()).clicked() {
                    self.trigger_ping_all();
                }
            });
        });

        ui.add_space(16.0);

        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                let input_w = (ui.available_width() - 248.0).max(200.0);
                Frame::none()
                    .fill(BG_INPUT)
                    .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                    .rounding(Rounding::same(9.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.import_input)
                                .frame(false)
                                .hint_text("https://…, happ://add/…, aida67://… или vless://…")
                                .desired_width(input_w - 24.0),
                        );
                    });

                if styled_button(ui, "Вставить", Some(IconKind::Paste), BtnKind::Secondary, Vec2::new(104.0, 36.0), true).clicked() {
                    if let Some(clip) = read_clipboard() {
                        self.import_input = clip;
                    }
                }
                if styled_button(
                    ui,
                    if self.busy { "Загрузка…" } else { "Добавить" },
                    Some(IconKind::Plus),
                    BtnKind::Primary,
                    Vec2::new(122.0, 36.0),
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

        ui.add_space(14.0);

        if self.state.subscriptions.is_empty() && self.state.profiles.is_empty() {
            surface_card().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(36.0);
                    ui.label(semi_text("Подписок пока нет", 17.0, TEXT_PRIMARY));
                    ui.add_space(6.0);
                    ui.label(body_text("Вставьте ссылку из буфера обмена — формат определится автоматически.", 13.0, TEXT_SECONDARY));
                    ui.add_space(18.0);
                    if styled_button(ui, "Вставить из буфера", Some(IconKind::Paste), BtnKind::Primary, Vec2::new(220.0, 40.0), !self.busy).clicked() {
                        if let Some(clip) = read_clipboard() {
                            self.trigger_import(clip);
                        } else {
                            self.set_toast("Буфер обмена пуст", true);
                        }
                    }
                    ui.add_space(36.0);
                });
            });
            return;
        }

        if !self.state.subscriptions.is_empty() {
            let subs = self.state.subscriptions.clone();
            for sub in subs {
                surface_card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(semi_text(&sub.title, 14.5, TEXT_PRIMARY));
                            let quota = match (sub.used_bytes(), sub.total_bytes) {
                                (Some(used), Some(total)) if total > 0 => {
                                    format!("{} лок.  ·  {} / {}", sub.profile_ids.len(), format_bytes(used), format_bytes(total))
                                }
                                _ => format!("{} локаций", sub.profile_ids.len()),
                            };
                            ui.label(mono_text(quota, 11.0, TEXT_MUTED));
                            if let Some(announce) = &sub.announce {
                                ui.add_space(2.0);
                                ui.label(body_text(truncate_chars(announce, 72), 11.5, TEXT_SECONDARY));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if styled_button(ui, "Удалить", Some(IconKind::Trash), BtnKind::Danger, Vec2::new(0.0, 32.0), true).clicked() {
                                self.state.remove_subscription(&sub.id);
                                self.persist_state();
                            }
                            if styled_button(ui, "Поделиться", Some(IconKind::Share), BtnKind::Secondary, Vec2::new(0.0, 32.0), true).clicked() {
                                self.share_target(Some(&sub.id));
                            }
                            if styled_button(ui, "Обновить", Some(IconKind::Refresh), BtnKind::Secondary, Vec2::new(0.0, 32.0), !self.busy).clicked() {
                                self.trigger_refresh_subscription(sub.id.clone(), sub.url.clone());
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
        }

        // Happ-style location search bar.
        Frame::none()
            .fill(BG_INPUT)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(9.0))
            .inner_margin(Margin::symmetric(12.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                    draw_icon(ui.painter(), ir, IconKind::Search, TEXT_MUTED);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.server_search)
                            .frame(false)
                            .hint_text("Поиск локации…")
                            .desired_width(ui.available_width()),
                    );
                });
            });
        ui.add_space(10.0);

        let q = self.server_search.trim().to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let profiles = self.state.profiles.clone();
            for p in profiles {
                if !q.is_empty()
                    && !p.name.to_lowercase().contains(&q)
                    && !p.country_code.as_deref().unwrap_or("").to_lowercase().contains(&q)
                    && !p.host.to_lowercase().contains(&q)
                {
                    continue;
                }
                let selected = self.state.active_profile_id.as_deref() == Some(p.id.as_str());
                let resp = Frame::none()
                    .fill(if selected { BG_ELEVATED } else { BG_SURFACE })
                    .stroke(Stroke::new(1.0_f32, if selected { TEXT_PRIMARY } else { BORDER_SUBTLE }))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(14.0, 11.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // Monochrome circular country / route code badge (34×34).
                            let code = p.country_code.as_deref().unwrap_or(p.protocol.label());
                            let short_code: String = code.chars().take(4).collect();
                            let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                            let painter = ui.painter();
                            if selected {
                                painter.circle_filled(badge_rect.center(), 17.0, TEXT_PRIMARY);
                            } else {
                                painter.circle_filled(badge_rect.center(), 17.0, BG_ELEVATED);
                                painter.circle_stroke(badge_rect.center(), 17.0, Stroke::new(1.0_f32, BORDER_STRONG));
                            }
                            painter.text(
                                badge_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                short_code,
                                egui::FontId::new(
                                    if code.len() > 2 { 8.5 } else { 11.0 },
                                    egui::FontFamily::Name(ui_kit::FAMILY_BOLD.into()),
                                ),
                                if selected { BG_CANVAS } else { TEXT_PRIMARY },
                            );

                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(med_text(&p.name, 14.5, TEXT_PRIMARY));
                                let sub_line = if let Some(s) = &p.subtitle {
                                    s.clone()
                                } else if !p.balancer_nodes.is_empty() {
                                    format!(
                                        "{} узлов  ·  {} {}",
                                        p.balancer_nodes.len() + 1,
                                        p.protocol.label(),
                                        p.security.label()
                                    )
                                } else {
                                    format!("{} {}", p.protocol.label(), p.security.label())
                                };
                                ui.label(body_text(sub_line, 11.5, TEXT_MUTED));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let ping_str = p
                                    .last_ping_ms
                                    .map(|ms| format!("{ms} ms"))
                                    .unwrap_or_else(|| "—".to_string());
                                ui.label(mono_text(ping_str, 12.0, if selected { TEXT_PRIMARY } else { TEXT_SECONDARY }));
                            });
                        });
                    })
                    .response;
                if resp.interact(egui::Sense::click()).clicked() {
                    self.state.active_profile_id = Some(p.id.clone());
                    self.persist_state();
                }
                ui.add_space(6.0);
            }
        });
    }

    fn render_bypass(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(bold_text("Обход РФ и программы", 20.0, TEXT_PRIMARY));
                ui.label(body_text("Госуслуги, банки и выбранные приложения всегда идут напрямую", 12.5, TEXT_SECONDARY));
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

        ui.add_space(16.0);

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
                col.add_space(10.0);
            }
        });

        ui.add_space(4.0);

        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semi_text("Программы Linux без VPN", 14.5, TEXT_PRIMARY));
                pill_badge(ui, &self.state.bypass_config.excluded_linux_apps.len().to_string(), false);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(
                        ui,
                        if self.show_only_excluded { "Все" } else { "Только без VPN" },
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
            ui.add_space(10.0);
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
                                    .desired_width(210.0),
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

            ui.add_space(10.0);
            let query = self.app_search.trim().to_lowercase();
            let apps = self.installed_apps.clone();
            egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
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

            ui.add_space(10.0);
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
                                .hint_text("Свой домен (mybank.ru)")
                                .desired_width(240.0),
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
        ui.label(bold_text("Журнал и настройки", 20.0, TEXT_PRIMARY));
        ui.add_space(14.0);

        surface_card().show(ui, |ui| {
            ui.label(semi_text("Ядро маршрутизации", 14.0, TEXT_PRIMARY));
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

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let mut sp = self.state.system_proxy_enabled;
                if toggle_switch(ui, &mut sp).changed() {
                    self.state.system_proxy_enabled = sp;
                    self.persist_state();
                }
                ui.label(med_text("Авто-системный прокси GNOME", 13.0, TEXT_PRIMARY));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(ui, "Ссылки aida67://", Some(IconKind::Share), BtnKind::Secondary, Vec2::new(0.0, 32.0), true).clicked() {
                        let _ = Command::new("aida67-cli").arg("install-desktop").spawn();
                        self.set_toast("Обработчик ссылок aida67:// обновлён", false);
                    }
                });
            });
        });

        ui.add_space(12.0);
        let logs = self.engine.logs();
        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semi_text("Логи движка", 14.0, TEXT_PRIMARY));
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
                        .max_height(300.0)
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
        // Keep toast strictly inside the right workspace, never overlapping the sidebar.
        let max_w = (ctx.screen_rect().width() - SIDEBAR_WIDTH - 48.0).clamp(240.0, 440.0);
        egui::Area::new(egui::Id::new("aida67_toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -22.0))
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
        ctx.request_repaint_after(Duration::from_millis(if self.busy || self.connected { 120 } else { 500 }));

        egui::SidePanel::left("sidebar")
            .exact_width(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(BG_SIDEBAR)
                    .inner_margin(Margin::symmetric(16.0, 18.0))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| self.render_sidebar(ui));

        egui::CentralPanel::default()
            .frame(Frame::none().fill(BG_CANVAS).inner_margin(Margin::symmetric(28.0, 24.0)))
            .show(ctx, |ui| match self.tab {
                Tab::Start => self.render_start(ui),
                Tab::Servers => self.render_servers(ui),
                Tab::Bypass => self.render_bypass(ui),
                Tab::Logs => self.render_logs(ui),
            });

        self.render_toast(ctx);
    }
}

fn strip_cell(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(body_text(label, 11.5, TEXT_MUTED));
        ui.add_space(3.0);
        ui.label(mono_text(value, 14.5, TEXT_PRIMARY));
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

fn set_gnome_proxy(enable: bool, socks_port: u16, http_port: u16) {
    if enable {
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy", "mode", "manual"]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.http", "host", "127.0.0.1"]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.http", "port", &http_port.to_string()]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.socks", "host", "127.0.0.1"]).status();
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy.socks", "port", &socks_port.to_string()]).status();
    } else {
        let _ = Command::new("gsettings").args(["set", "org.gnome.system.proxy", "mode", "none"]).status();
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

fn main() -> eframe::Result<()> {
    let startup_uri = std::env::args()
        .skip(1)
        .find(|a| a.starts_with("aida67://") || a.starts_with("happ://") || a.contains("#share="));

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AIDA67")
        .with_inner_size([1020.0, 660.0])
        .with_min_inner_size([840.0, 560.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "AIDA67",
        options,
        Box::new(move |cc| {
            let app = Aida67App::new(cc, startup_uri.clone()).map_err(|e| {
                Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
                    as Box<dyn std::error::Error + Send + Sync>
            })?;
            Ok(Box::new(app))
        }),
    )
}

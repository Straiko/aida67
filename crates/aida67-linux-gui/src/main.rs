//! Flagship AIDA67 SensorPanel dark desktop client for Linux (`eframe`/`egui`).

mod apps;
mod ui_kit;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aida67_core::{
    default_config_dir, encode_share_url, import_any, load_state, pick_fastest, ping_profiles,
    save_state, AppState, EnginePreference, ImportOutcome, Protocol, RoutingMode, SharePayload,
    DEFAULT_RU_PRESETS,
};
use aida67_engine::{AidaEngine, EngineConfig, LogLevel};
use apps::{scan_installed_apps, DesktopApp};
use eframe::egui::{self, Color32, Frame, Margin, Rounding, Stroke, TextureHandle, Vec2};
use tokio::runtime::Runtime;
use ui_kit::{
    balance_meter, body_text, bold_text, configure_fonts, configure_theme, draw_icon, mono_bold_text,
    mono_text, nav_item, pill_badge, power_dial, semi_text, styled_button, surface_card,
    throughput_chart, toggle_switch, BtnKind, IconKind, ACCENT_CYAN, ACCENT_SEVEN, ACCENT_SIX,
    BG_AMBER_SOFT, BG_CANVAS, BG_ELEVATED, BG_ERROR_SOFT, BG_INPUT, BG_OK_SOFT, BG_SIDEBAR,
    BG_SURFACE, BORDER_STRONG, BORDER_SUBTLE, STATUS_OK, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/aida67-256.png");
const HISTORY_LEN: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Servers,
    Bypass,
    LogsSettings,
}

enum ToastKind {
    Ok,
    Info,
    Error,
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
    app_search: String,
    custom_domain_input: String,
    custom_app_input: String,
    installed_apps: Vec<DesktopApp>,
    last_share_url: Option<String>,
    toast: Option<(String, ToastKind, Instant)>,
    icon_tex: Option<TextureHandle>,
    rx_history: VecDeque<u64>,
    tx_history: VecDeque<u64>,
    last_sample_at: Instant,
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
            tab: Tab::Dashboard,
            connected: false,
            busy: false,
            active_backend: "stopped".to_string(),
            active_endpoints: String::new(),
            import_input: String::new(),
            app_search: String::new(),
            custom_domain_input: String::new(),
            custom_app_input: String::new(),
            installed_apps,
            last_share_url: None,
            toast: None,
            icon_tex,
            rx_history: VecDeque::from(vec![0; HISTORY_LEN]),
            tx_history: VecDeque::from(vec![0; HISTORY_LEN]),
            last_sample_at: Instant::now(),
            show_only_excluded: false,
        };

        if let Some(uri) = startup_uri {
            app.tab = Tab::Servers;
            app.trigger_import(uri);
        }

        Ok(app)
    }

    fn set_toast(&mut self, msg: impl Into<String>, kind: ToastKind) {
        self.toast = Some((msg.into(), kind, Instant::now()));
    }

    fn persist_state(&mut self) {
        if let Err(e) = save_state(&self.cfg_dir, &self.state) {
            self.set_toast(format!("Не удалось сохранить: {e}"), ToastKind::Error);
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
                    self.set_toast(toast, ToastKind::Ok);
                }
                BgEvent::Error(msg) => {
                    self.set_toast(msg, ToastKind::Error);
                }
                BgEvent::Connected { backend, socks, http } => {
                    self.connected = true;
                    self.active_backend = backend;
                    self.active_endpoints = format!("SOCKS5 {socks}  •  HTTP {http}");
                    self.set_toast("AIDA67 подключён", ToastKind::Ok);
                }
                BgEvent::Disconnected => {
                    self.connected = false;
                    self.active_backend = "stopped".to_string();
                    self.active_endpoints.clear();
                    self.set_toast("Соединение закрыто", ToastKind::Info);
                }
            }
        }
    }

    fn sample_telemetry(&mut self, rx_bps: u64, tx_bps: u64) {
        if self.last_sample_at.elapsed() >= Duration::from_millis(750) {
            self.last_sample_at = Instant::now();
            if self.rx_history.len() >= HISTORY_LEN {
                self.rx_history.pop_front();
            }
            if self.tx_history.len() >= HISTORY_LEN {
                self.tx_history.pop_front();
            }
            self.rx_history.push_back(rx_bps);
            self.tx_history.push_back(tx_bps);
        }
    }

    fn trigger_import(&mut self, raw: String) {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            self.set_toast("Вставьте ссылку подписки или vless:// URI", ToastKind::Info);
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
                Err(e) => {
                    Self::push_event(&events, BgEvent::Error(format!("{e}")));
                }
            }
        });
    }

    fn trigger_ping_all(&mut self) {
        if self.state.profiles.is_empty() {
            self.set_toast("Сначала добавьте подписку или сервер", ToastKind::Info);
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
                    toast: format!("Пинг завершён: {reachable} из {total} доступно"),
                },
            );
        });
    }

    fn trigger_connect(&mut self) {
        let Some(profile) = self.state.active_profile().cloned() else {
            self.set_toast("Добавьте подписку во вкладке «Серверы»", ToastKind::Info);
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
                Err(e) => {
                    Self::push_event(&events, BgEvent::Error(e.to_string()));
                }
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
                self.set_toast("Подписка не найдена", ToastKind::Error);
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
            self.set_toast("Добавьте подписку, чтобы поделиться", ToastKind::Info);
            return;
        };

        match encode_share_url(&payload) {
            Ok(url) => {
                copy_to_clipboard(&url);
                self.last_share_url = Some(url);
                self.set_toast("Ссылка для обмена скопирована", ToastKind::Ok);
            }
            Err(e) => self.set_toast(format!("Ошибка ссылки: {e}"), ToastKind::Error),
        }
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui, rx_bps: u64, tx_bps: u64) {
        ui.add_space(6.0);
        // Brand emblem + crisp unified wordmark.
        ui.horizontal(|ui| {
            if let Some(tex) = &self.icon_tex {
                ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(40.0)).rounding(Rounding::same(10.0)));
            }
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(bold_text("AIDA", 20.0, TEXT_PRIMARY));
                    ui.label(bold_text("6", 20.0, ACCENT_SIX));
                    ui.label(bold_text("7", 20.0, ACCENT_SEVEN));
                });
                ui.label(mono_text("v0.1.1 • SensorPanel", 10.5, TEXT_MUTED));
            });
        });

        ui.add_space(22.0);

        let nav = [
            (Tab::Dashboard, "Старт", IconKind::Dashboard),
            (Tab::Servers, "Серверы", IconKind::Servers),
            (Tab::Bypass, "Обход РФ", IconKind::Shield),
            (Tab::LogsSettings, "Логи и ядро", IconKind::Logs),
        ];
        for (tab, label, icon) in nav {
            if nav_item(ui, label, icon, self.tab == tab).clicked() {
                self.tab = tab;
            }
            ui.add_space(2.0);
        }

        // Push status card cleanly to the bottom of the sidebar.
        let bottom_reserve = 148.0;
        let spacer_h = (ui.available_height() - bottom_reserve).max(16.0);
        ui.add_space(spacer_h);

        Frame::none()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .rounding(Rounding::same(12.0))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot_col, status_txt) = if self.connected {
                        (STATUS_OK, "ONLINE")
                    } else if self.busy {
                        (ACCENT_SEVEN, "SYNC")
                    } else {
                        (TEXT_MUTED, "STANDBY")
                    };
                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 4.2, dot_col);
                    ui.label(mono_bold_text(status_txt, 11.0, dot_col));
                });
                ui.add_space(4.0);
                let active_name = self
                    .state
                    .active_profile()
                    .map(|p| truncate_chars(&p.name, 20))
                    .unwrap_or_else(|| "Нет сервера".to_string());
                ui.label(semi_text(active_name, 13.0, TEXT_PRIMARY));
                ui.label(
                    mono_text(
                        format!("↓ {}  ↑ {}", format_bytes_short(rx_bps), format_bytes_short(tx_bps)),
                        11.0,
                        TEXT_MUTED,
                    ),
                );
                ui.add_space(8.0);
                if styled_button(
                    ui,
                    "Поделиться VPN",
                    Some(IconKind::Share),
                    BtnKind::Secondary,
                    Vec2::new(ui.available_width(), 34.0),
                    true,
                )
                .clicked()
                {
                    self.share_target(None);
                }
            });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui) {
        let snap = self.engine.snapshot();

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(bold_text("Панель управления", 22.0, TEXT_PRIMARY));
                ui.label(body_text("Айда в быстрый интернет — Госуслуги и банки РФ работают напрямую", 13.0, TEXT_SECONDARY));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.state.bypass_config.smart_ru_enabled {
                    pill_badge(ui, "РФ НАПРЯМУЮ", BG_AMBER_SOFT, ACCENT_SEVEN);
                }
                pill_badge(
                    ui,
                    &self.active_backend.to_uppercase(),
                    BG_ELEVATED,
                    if self.connected { STATUS_OK } else { TEXT_MUTED },
                );
            });
        });

        ui.add_space(18.0);

        ui.columns(2, |cols| {
            // Left: Power dial + active server + mode switcher.
            surface_card().show(&mut cols[0], |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    let dial = power_dial(ui, self.connected, self.busy);
                    if dial.clicked() && !self.busy {
                        if self.connected {
                            self.trigger_disconnect();
                        } else {
                            self.trigger_connect();
                        }
                    }
                    ui.add_space(14.0);

                    if let Some(p) = self.state.active_profile() {
                        ui.label(bold_text(&p.name, 16.0, TEXT_PRIMARY));
                        ui.add_space(4.0);
                        let ping_str = p
                            .last_ping_ms
                            .map(|ms| format!("{ms} ms"))
                            .unwrap_or_else(|| "—".to_string());
                        ui.label(mono_text(
                            format!("{} / {}  •  {}  •  {}", p.protocol.label(), p.security.label(), p.endpoint(), ping_str),
                            11.5,
                            TEXT_SECONDARY,
                        ));
                    } else {
                        ui.label(semi_text("Сервер не выбран", 15.0, TEXT_PRIMARY));
                        ui.add_space(2.0);
                        ui.label(body_text("Добавьте подписку или URI во вкладке «Серверы»", 12.5, TEXT_MUTED));
                        ui.add_space(10.0);
                        if styled_button(ui, "Добавить подписку", Some(IconKind::Plus), BtnKind::Primary, Vec2::new(200.0, 38.0), true).clicked() {
                            self.tab = Tab::Servers;
                        }
                    }

                    if !self.active_endpoints.is_empty() {
                        ui.add_space(8.0);
                        ui.label(mono_text(&self.active_endpoints, 11.0, ACCENT_CYAN));
                    }

                    ui.add_space(14.0);
                    // Routing mode pill bar.
                    ui.horizontal_wrapped(|ui| {
                        let modes = [
                            (RoutingMode::SmartBypass, "Умный обход"),
                            (RoutingMode::Global, "Весь трафик"),
                            (RoutingMode::Direct, "Напрямую"),
                        ];
                        for (mode, short_label) in modes {
                            let active = self.state.routing_mode == mode;
                            let kind = if active { BtnKind::Secondary } else { BtnKind::Subtle };
                            let btn = styled_button(ui, short_label, None, kind, Vec2::new(0.0, 32.0), true);
                            if btn.clicked() {
                                self.state.routing_mode = mode;
                                self.persist_state();
                            }
                        }
                    });
                });
            });

            // Right: Telemetry metrics + live throughput chart + 6/7 route balance.
            cols[1].vertical(|ui| {
                ui.columns(2, |m| {
                    metric_tile(&mut m[0], "Скачивание", &format_bps(snap.rx_bps), ACCENT_CYAN);
                    metric_tile(&mut m[1], "Отдача", &format_bps(snap.tx_bps), ACCENT_SEVEN);
                });
                ui.add_space(10.0);
                ui.columns(2, |m| {
                    metric_tile(
                        &mut m[0],
                        "Трафик сессии",
                        &format_bytes(snap.rx_bytes.saturating_add(snap.tx_bytes)),
                        TEXT_PRIMARY,
                    );
                    metric_tile(&mut m[1], "Аптайм", &format_uptime(snap.uptime_secs), STATUS_OK);
                });

                ui.add_space(10.0);
                surface_card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(semi_text("Пропускная способность", 13.5, TEXT_PRIMARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(mono_text("↑ TX", 11.0, ACCENT_SEVEN));
                            ui.label(mono_text("↓ RX", 11.0, ACCENT_CYAN));
                        });
                    });
                    ui.add_space(8.0);
                    let rx_vec: Vec<u64> = self.rx_history.iter().copied().collect();
                    let tx_vec: Vec<u64> = self.tx_history.iter().copied().collect();
                    throughput_chart(ui, &rx_vec, &tx_vec);
                });

                ui.add_space(10.0);
                surface_card().show(ui, |ui| {
                    balance_meter(
                        ui,
                        snap.proxy_hits,
                        snap.bypass_hits,
                        self.state.bypass_config.smart_ru_enabled,
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(body_text(
                            format!("В обходе: {} доменов, {} программ", self.state.bypass_config.active_domains().len(), self.state.bypass_config.excluded_linux_apps.len()),
                            12.0,
                            TEXT_MUTED,
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if styled_button(ui, "Настроить", None, BtnKind::Subtle, Vec2::new(0.0, 26.0), true).clicked() {
                                self.tab = Tab::Bypass;
                            }
                        });
                    });
                });
            });
        });

        if let Some(share_url) = self.last_share_url.clone() {
            ui.add_space(12.0);
            surface_card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(semi_text("Ссылка для друга скопирована:", 13.0, TEXT_PRIMARY));
                    ui.label(mono_text(truncate_chars(&share_url, 64), 11.5, ACCENT_CYAN));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if styled_button(ui, "Копия", Some(IconKind::Copy), BtnKind::Secondary, Vec2::new(0.0, 30.0), true).clicked() {
                            copy_to_clipboard(&share_url);
                            self.set_toast("Ссылка снова в буфере", ToastKind::Ok);
                        }
                    });
                });
            });
        }
    }

    fn render_servers(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(bold_text("Серверы и подписки", 22.0, TEXT_PRIMARY));
                ui.label(body_text("Поддержка Happ, Sing-box, Clash, VLESS/REALITY, Trojan, Shadowsocks и Hysteria2", 13.0, TEXT_SECONDARY));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if styled_button(ui, "Авто-быстрый", Some(IconKind::Zap), BtnKind::Secondary, Vec2::new(0.0, 36.0), !self.state.profiles.is_empty()).clicked() {
                    if let Some(id) = pick_fastest(&self.state.profiles) {
                        self.state.active_profile_id = Some(id);
                        self.persist_state();
                        self.set_toast("Выбран сервер с лучшим пингом", ToastKind::Ok);
                    } else {
                        self.set_toast("Сначала нажмите «Пинг всех»", ToastKind::Info);
                    }
                }
                if styled_button(ui, "Пинг всех", Some(IconKind::Refresh), BtnKind::Secondary, Vec2::new(0.0, 36.0), !self.busy && !self.state.profiles.is_empty()).clicked() {
                    self.trigger_ping_all();
                }
            });
        });

        ui.add_space(16.0);

        // Styled import bar.
        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                let input_w = (ui.available_width() - 252.0).max(200.0);
                Frame::none()
                    .fill(BG_INPUT)
                    .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(12.0, 9.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.import_input)
                                .frame(false)
                                .hint_text("https://…, happ://add/…, aida67://… или vless://…")
                                .desired_width(input_w - 24.0),
                        );
                    });

                if styled_button(ui, "Вставить", Some(IconKind::Paste), BtnKind::Secondary, Vec2::new(108.0, 38.0), true).clicked() {
                    if let Some(clip) = read_clipboard() {
                        self.import_input = clip;
                    }
                }
                if styled_button(
                    ui,
                    if self.busy { "Загрузка…" } else { "Добавить" },
                    Some(IconKind::Plus),
                    BtnKind::Primary,
                    Vec2::new(124.0, 38.0),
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

        // Rich empty state instead of blank void.
        if self.state.subscriptions.is_empty() && self.state.profiles.is_empty() {
            surface_card().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    if let Some(tex) = &self.icon_tex {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(64.0)).rounding(Rounding::same(16.0)));
                    }
                    ui.add_space(14.0);
                    ui.label(bold_text("Пока нет ни одной подписки", 18.0, TEXT_PRIMARY));
                    ui.add_space(6.0);
                    ui.label(body_text(
                        "Вставьте ссылку из Happ, Marzban, Remnawave или одиночный ключ — мы сами определим формат.",
                        13.5,
                        TEXT_SECONDARY,
                    ));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        let formats = ["VLESS", "REALITY", "Trojan", "Shadowsocks", "Hysteria2", "Sing-box", "Clash"];
                        let total_w = formats.len() as f32 * 82.0;
                        ui.add_space(((ui.available_width() - total_w) / 2.0).max(0.0));
                        for f in formats {
                            pill_badge(ui, f, BG_ELEVATED, TEXT_SECONDARY);
                        }
                    });
                    ui.add_space(18.0);
                    if styled_button(
                        ui,
                        "Вставить и добавить из буфера",
                        Some(IconKind::Paste),
                        BtnKind::Primary,
                        Vec2::new(260.0, 42.0),
                        !self.busy,
                    )
                    .clicked()
                    {
                        if let Some(clip) = read_clipboard() {
                            self.trigger_import(clip);
                        } else {
                            self.set_toast("Буфер обмена пуст", ToastKind::Info);
                        }
                    }
                    ui.add_space(26.0);
                });
            });
            return;
        }

        // Active subscriptions row.
        if !self.state.subscriptions.is_empty() {
            let subs = self.state.subscriptions.clone();
            for sub in subs {
                surface_card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(bold_text(&sub.title, 15.0, TEXT_PRIMARY));
                            let quota = match (sub.used_bytes(), sub.total_bytes) {
                                (Some(used), Some(total)) if total > 0 => {
                                    format!("{} серв.  •  {} / {}", sub.profile_ids.len(), format_bytes(used), format_bytes(total))
                                }
                                _ => format!("{} серверов", sub.profile_ids.len()),
                            };
                            ui.label(mono_text(quota, 11.5, TEXT_MUTED));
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
                                self.trigger_import(sub.url.clone());
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
        }

        // Server profile list.
        egui::ScrollArea::vertical().show(ui, |ui| {
            let profiles = self.state.profiles.clone();
            for p in profiles {
                let selected = self.state.active_profile_id.as_deref() == Some(p.id.as_str());
                let resp = Frame::none()
                    .fill(if selected { BG_ELEVATED } else { BG_SURFACE })
                    .stroke(Stroke::new(1.0_f32, if selected { ACCENT_CYAN } else { BORDER_SUBTLE }))
                    .rounding(Rounding::same(12.0))
                    .inner_margin(Margin::symmetric(14.0, 12.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let proto_color = match p.protocol {
                                Protocol::Vless => ACCENT_SIX,
                                Protocol::Trojan => ACCENT_SEVEN,
                                Protocol::Shadowsocks => ACCENT_CYAN,
                                _ => STATUS_OK,
                            };
                            pill_badge(ui, p.protocol.label(), BG_INPUT, proto_color);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.label(semi_text(&p.name, 14.0, TEXT_PRIMARY));
                                ui.label(mono_text(format!("{}  •  {}", p.endpoint(), p.security.label()), 11.0, TEXT_MUTED));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (ping_str, ping_col) = match p.last_ping_ms {
                                    Some(ms) if ms < 120 => (format!("{ms} ms"), STATUS_OK),
                                    Some(ms) if ms < 300 => (format!("{ms} ms"), ACCENT_SEVEN),
                                    Some(ms) => (format!("{ms} ms"), ACCENT_SIX),
                                    None => ("—".to_string(), TEXT_MUTED),
                                };
                                ui.label(mono_bold_text(ping_str, 12.0, ping_col));
                                if selected {
                                    pill_badge(ui, "ВЫБРАН", BG_OK_SOFT, STATUS_OK);
                                }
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
                ui.label(bold_text("Обход РФ и выбор программ", 22.0, TEXT_PRIMARY));
                ui.label(body_text("Госуслуги, банки и выбранные программы работают напрямую мимо VPN", 13.0, TEXT_SECONDARY));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut smart = self.state.bypass_config.smart_ru_enabled;
                if toggle_switch(ui, &mut smart, ACCENT_SEVEN).changed() {
                    self.state.bypass_config.smart_ru_enabled = smart;
                    self.persist_state();
                }
                ui.label(semi_text("Автообход РФ", 13.5, TEXT_PRIMARY));
            });
        });

        ui.add_space(16.0);

        // 2x2 grid of category toggle cards (flat, single border, zero nesting).
        let presets: Vec<_> = DEFAULT_RU_PRESETS.iter().take(4).collect();
        ui.columns(2, |cols| {
            for (idx, preset) in presets.iter().enumerate() {
                let col = &mut cols[idx % 2];
                surface_card().show(col, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width() - 56.0);
                            ui.label(semi_text(preset.title_ru, 14.0, TEXT_PRIMARY));
                            ui.label(body_text(preset.description_ru, 12.0, TEXT_MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut on = self.state.bypass_config.enabled_categories.contains(&preset.id);
                            if toggle_switch(ui, &mut on, ACCENT_SEVEN).changed() {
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

        // Installed Linux apps picker.
        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semi_text("Программы Linux без VPN", 15.0, TEXT_PRIMARY));
                pill_badge(
                    ui,
                    &self.state.bypass_config.excluded_linux_apps.len().to_string(),
                    BG_AMBER_SOFT,
                    ACCENT_SEVEN,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(
                        ui,
                        if self.show_only_excluded { "Показать все" } else { "Только без VPN" },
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
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                            draw_icon(ui.painter(), ir, IconKind::Search, TEXT_MUTED);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.app_search)
                                    .frame(false)
                                    .hint_text("Поиск установленной программы…")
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
                                .hint_text("Свой бинарник (например: firefox)")
                                .desired_width(200.0),
                        );
                    });
                if styled_button(ui, "Добавить", Some(IconKind::Plus), BtnKind::Secondary, Vec2::new(0.0, 34.0), true).clicked() {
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
            egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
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
                        ui.label(semi_text(&app.name, 13.5, TEXT_PRIMARY));
                        ui.label(mono_text(&app.binary, 11.0, TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut excluded = excluded_now;
                            if toggle_switch(ui, &mut excluded, ACCENT_SEVEN).changed() {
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
                                .hint_text("Свой домен без VPN (например: mybank.ru)")
                                .desired_width(250.0),
                        );
                    });
                if styled_button(ui, "Добавить домен", Some(IconKind::Plus), BtnKind::Secondary, Vec2::new(0.0, 34.0), true).clicked() {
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

    fn render_logs_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(bold_text("Логи и настройки ядра", 22.0, TEXT_PRIMARY));
        ui.add_space(14.0);

        surface_card().show(ui, |ui| {
            ui.label(semi_text("Движок маршрутизации", 14.5, TEXT_PRIMARY));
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
                        Vec2::new(0.0, 34.0),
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
                if toggle_switch(ui, &mut sp, ACCENT_CYAN).changed() {
                    self.state.system_proxy_enabled = sp;
                    self.persist_state();
                }
                ui.label(semi_text("Авто-системный прокси GNOME", 13.5, TEXT_PRIMARY));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(ui, "Зарегистрировать aida67://", Some(IconKind::Share), BtnKind::Secondary, Vec2::new(0.0, 32.0), true).clicked() {
                        let _ = Command::new("aida67-cli").arg("install-desktop").spawn();
                        self.set_toast("Обработчик ссылок aida67:// обновлён", ToastKind::Ok);
                    }
                });
            });
        });

        ui.add_space(12.0);
        let logs = self.engine.logs();
        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semi_text("Терминал движка", 14.5, TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_button(ui, "Очистить", Some(IconKind::Trash), BtnKind::Subtle, Vec2::new(0.0, 30.0), true).clicked() {
                        self.engine.telemetry().clear_logs();
                    }
                    if styled_button(ui, "Копировать", Some(IconKind::Copy), BtnKind::Secondary, Vec2::new(0.0, 30.0), true).clicked() {
                        let text = logs
                            .iter()
                            .map(|l| format!("[{}] {}", l.timestamp, l.message))
                            .collect::<Vec<_>>()
                            .join("\n");
                        copy_to_clipboard(&text);
                        self.set_toast("Логи скопированы", ToastKind::Ok);
                    }
                });
            });
            ui.add_space(8.0);
            Frame::none()
                .fill(BG_INPUT)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(10.0))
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
                                    LogLevel::Warn => ACCENT_SEVEN,
                                    LogLevel::Error => ACCENT_SIX,
                                };
                                ui.label(mono_text(format!("[{}] {}", line.timestamp, line.message), 11.5, color));
                            }
                        });
                });
        });
    }

    fn render_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, kind, at)) = self.toast.as_ref() else {
            return;
        };
        if at.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        let (bg, border, fg) = match kind {
            ToastKind::Ok => (BG_OK_SOFT, STATUS_OK, TEXT_PRIMARY),
            ToastKind::Info => (BG_ELEVATED, ACCENT_CYAN, TEXT_PRIMARY),
            ToastKind::Error => (BG_ERROR_SOFT, ACCENT_SIX, Color32::from_rgb(0xFF, 0xA8, 0xB0)),
        };
        let message = msg.clone();
        egui::Area::new(egui::Id::new("aida67_toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -22.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(14.0, 10.0))
                    .show(ui, |ui| {
                        ui.set_max_width(440.0);
                        ui.horizontal(|ui| {
                            ui.label(semi_text(message, 12.5, fg));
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
        let snap = self.engine.snapshot();
        self.sample_telemetry(snap.rx_bps, snap.tx_bps);
        ctx.request_repaint_after(Duration::from_millis(if self.busy || self.connected { 120 } else { 500 }));

        egui::SidePanel::left("sidebar")
            .exact_width(236.0)
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(BG_SIDEBAR)
                    .inner_margin(Margin::symmetric(16.0, 18.0))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                self.render_sidebar(ui, snap.rx_bps, snap.tx_bps);
            });

        egui::CentralPanel::default()
            .frame(Frame::none().fill(BG_CANVAS).inner_margin(Margin::symmetric(26.0, 24.0)))
            .show(ctx, |ui| match self.tab {
                Tab::Dashboard => self.render_dashboard(ui),
                Tab::Servers => self.render_servers(ui),
                Tab::Bypass => self.render_bypass(ui),
                Tab::LogsSettings => self.render_logs_settings(ui),
            });

        self.render_toast(ctx);
    }
}

fn metric_tile(ui: &mut egui::Ui, label: &str, value: &str, accent: Color32) {
    surface_card().show(ui, |ui| {
        ui.label(body_text(label, 12.0, TEXT_MUTED));
        ui.add_space(4.0);
        ui.label(mono_bold_text(value, 18.0, accent));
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
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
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

fn format_bytes_short(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1}М", b / MB)
    } else if b >= KB {
        format!("{:.0}К", b / KB)
    } else {
        format!("{bytes}Б")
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
        .with_title("AIDA67 VPN")
        .with_inner_size([1040.0, 680.0])
        .with_min_inner_size([840.0, 560.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "AIDA67 VPN",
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

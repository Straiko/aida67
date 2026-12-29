//! Native AIDA67 SensorPanel dark GUI for Linux built on `eframe`/`egui`.

mod apps;

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aida67_core::{
    default_config_dir, encode_share_url, import_any, load_state, pick_fastest, ping_profiles,
    save_state, AppState, EnginePreference, ImportOutcome, RoutingMode, SharePayload,
    DEFAULT_RU_PRESETS,
};
use aida67_engine::{AidaEngine, EngineConfig, LogLevel};
use apps::{scan_installed_apps, DesktopApp};
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, Frame, Margin, RichText, Rounding,
    Stroke, Vec2,
};
use tokio::runtime::Runtime;

const FONT_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/DejaVuSans.ttf");
const FONT_BOLD: &[u8] = include_bytes!("../../../assets/fonts/DejaVuSans-Bold.ttf");
const FONT_MONO: &[u8] = include_bytes!("../../../assets/fonts/DejaVuSansMono.ttf");
const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/aida67-256.png");

// AIDA67 SensorPanel color tokens.
const BG_ROOT: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x12);
const BG_CARD: Color32 = Color32::from_rgb(0x13, 0x17, 0x20);
const BG_ELEVATED: Color32 = Color32::from_rgb(0x19, 0x1F, 0x2C);
const BORDER: Color32 = Color32::from_rgb(0x26, 0x2E, 0x3F);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
const ACCENT_SIX: Color32 = Color32::from_rgb(0xE6, 0x39, 0x46); // VPN tunnel ("6")
const ACCENT_SEVEN: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B); // RU direct bypass ("7")
const ACCENT_CYAN: Color32 = Color32::from_rgb(0x22, 0xD3, 0xEE); // Balance / telemetry
const STATUS_OK: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Servers,
    Bypass,
    LogsSettings,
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
    toast: Option<(String, Color32, Instant)>,
}

impl Aida67App {
    fn new(cc: &eframe::CreationContext<'_>, startup_uri: Option<String>) -> anyhow::Result<Self> {
        configure_fonts(&cc.egui_ctx);
        configure_theme(&cc.egui_ctx);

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
        };

        if let Some(uri) = startup_uri {
            app.import_input = uri.clone();
            app.trigger_import(uri);
        }

        Ok(app)
    }

    fn set_toast(&mut self, msg: impl Into<String>, color: Color32) {
        self.toast = Some((msg.into(), color, Instant::now()));
    }

    fn persist_state(&mut self) {
        if let Err(e) = save_state(&self.cfg_dir, &self.state) {
            self.set_toast(format!("Ошибка сохранения: {e}"), ACCENT_SIX);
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
                    self.set_toast(toast, STATUS_OK);
                }
                BgEvent::Error(msg) => {
                    self.set_toast(msg, ACCENT_SIX);
                }
                BgEvent::Connected { backend, socks, http } => {
                    self.connected = true;
                    self.active_backend = backend;
                    self.active_endpoints = format!("SOCKS5 {socks}  |  HTTP {http}");
                    self.set_toast("AIDA67 подключён", STATUS_OK);
                }
                BgEvent::Disconnected => {
                    self.connected = false;
                    self.active_backend = "stopped".to_string();
                    self.active_endpoints.clear();
                    self.set_toast("Отключено", TEXT_MUTED);
                }
            }
        }
    }

    fn trigger_import(&mut self, raw: String) {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            self.set_toast("Вставьте ссылку подписки или vless:// URI", ACCENT_SEVEN);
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
                        "Подписка добавлена: {} ({} серверов)",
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
                    let msg = format!("Сервер добавлен: {}", profile.name);
                    st.add_standalone_profile(profile);
                    if let Err(e) = save_state(&cfg_dir, &st) {
                        Self::push_event(&events, BgEvent::Error(e.to_string()));
                        return;
                    }
                    Self::push_event(&events, BgEvent::StateUpdated { state: st, toast: msg });
                }
                Err(e) => {
                    Self::push_event(&events, BgEvent::Error(format!("Ошибка импорта: {e}")));
                }
            }
        });
    }

    fn trigger_ping_all(&mut self) {
        if self.state.profiles.is_empty() {
            self.set_toast("Нет серверов для пинга", ACCENT_SEVEN);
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
                    toast: format!("Пинг завершён: {reachable}/{total} доступно"),
                },
            );
        });
    }

    fn trigger_connect(&mut self) {
        let Some(profile) = self.state.active_profile().cloned() else {
            self.set_toast("Сначала добавьте подписку или сервер", ACCENT_SEVEN);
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
                self.set_toast("Подписка не найдена", ACCENT_SIX);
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
            self.set_toast("Добавьте подписку, чтобы поделиться", ACCENT_SEVEN);
            return;
        };

        match encode_share_url(&payload) {
            Ok(url) => {
                copy_to_clipboard(&url);
                self.last_share_url = Some(url);
                self.set_toast("Ссылка для обмена скопирована!", ACCENT_CYAN);
            }
            Err(e) => self.set_toast(format!("Ошибка ссылки: {e}"), ACCENT_SIX),
        }
    }

    fn render_header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("AIDA")
                    .strong()
                    .size(22.0)
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(-4.0);
            ui.label(
                RichText::new("6")
                    .strong()
                    .size(22.0)
                    .color(ACCENT_SIX),
            );
            ui.add_space(-4.0);
            ui.label(
                RichText::new("7")
                    .strong()
                    .size(22.0)
                    .color(ACCENT_SEVEN),
            );

            ui.add_space(16.0);
            let nav = [
                (Tab::Dashboard, "Старт"),
                (Tab::Servers, "Серверы"),
                (Tab::Bypass, "Обход РФ"),
                (Tab::LogsSettings, "Логи"),
            ];
            for (tab, label) in nav {
                let selected = self.tab == tab;
                let btn = egui::Button::new(
                    RichText::new(label)
                        .size(14.0)
                        .color(if selected { TEXT_PRIMARY } else { TEXT_MUTED }),
                )
                .fill(if selected { BG_ELEVATED } else { Color32::TRANSPARENT })
                .stroke(Stroke::new(1.0_f32, if selected { ACCENT_CYAN } else { BORDER }))
                .rounding(Rounding::same(8.0));
                if ui.add(btn).clicked() {
                    self.tab = tab;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (dot_color, label) = if self.connected {
                    (STATUS_OK, "ONLINE")
                } else {
                    (TEXT_MUTED, "STANDBY")
                };
                ui.label(RichText::new(label).monospace().size(12.0).color(dot_color));
                ui.label(RichText::new("●").color(dot_color));
            });
        });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui) {
        let snap = self.engine.snapshot();

        card_frame().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                // Signature 6/7 route-split telemetry badge.
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 270.0).max(0.0) / 2.0);
                    ui.label(RichText::new("6 VPN").strong().color(ACCENT_SIX).size(13.0));
                    ui.label(RichText::new("━━━━ ● ━━━━").color(ACCENT_CYAN).size(12.0));
                    ui.label(RichText::new("7 ОБХОД РФ").strong().color(ACCENT_SEVEN).size(13.0));
                });
                ui.add_space(12.0);

                let btn_text = if self.busy {
                    "ПОДОЖДИТЕ..."
                } else if self.connected {
                    "ОТКЛЮЧИТЬ"
                } else {
                    "АЙДА — ПОДКЛЮЧИТЬ"
                };
                let btn_fill = if self.connected { ACCENT_SIX } else { ACCENT_CYAN };
                let btn_fg = if self.connected { TEXT_PRIMARY } else { BG_ROOT };

                let connect_btn = egui::Button::new(
                    RichText::new(btn_text).strong().size(18.0).color(btn_fg),
                )
                .min_size(Vec2::new(280.0, 56.0))
                .fill(btn_fill)
                .rounding(Rounding::same(14.0));

                if ui.add_enabled(!self.busy, connect_btn).clicked() {
                    if self.connected {
                        self.trigger_disconnect();
                    } else {
                        self.trigger_connect();
                    }
                }

                ui.add_space(10.0);
                let active_label = self
                    .state
                    .active_profile()
                    .map(|p| {
                        let ping = p
                            .last_ping_ms
                            .map(|ms| format!("{ms} ms"))
                            .unwrap_or_else(|| "—".to_string());
                        format!("{}  •  {}  •  {}", p.name, p.protocol.label(), ping)
                    })
                    .unwrap_or_else(|| "Сервер не выбран — добавьте подписку во вкладке «Серверы»".to_string());
                ui.label(RichText::new(active_label).color(TEXT_MUTED).size(13.0));

                if !self.active_endpoints.is_empty() {
                    ui.label(
                        RichText::new(&self.active_endpoints)
                            .monospace()
                            .size(11.0)
                            .color(ACCENT_CYAN),
                    );
                }
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 360.0).max(0.0) / 2.0);
                    let share_btn = egui::Button::new(
                        RichText::new("Поделиться VPN").strong().color(TEXT_PRIMARY),
                    )
                    .min_size(Vec2::new(175.0, 36.0))
                    .fill(BG_ELEVATED)
                    .stroke(Stroke::new(1.0_f32, ACCENT_CYAN))
                    .rounding(Rounding::same(8.0));
                    if ui.add(share_btn).clicked() {
                        self.share_target(None);
                    }

                    let bypass_btn = egui::Button::new(
                        RichText::new(if self.state.bypass_config.smart_ru_enabled {
                            "Госуслуги: НАПРЯМУЮ"
                        } else {
                            "Госуслуги: ЧЕРЕЗ VPN"
                        })
                        .color(if self.state.bypass_config.smart_ru_enabled {
                            ACCENT_SEVEN
                        } else {
                            TEXT_MUTED
                        }),
                    )
                    .min_size(Vec2::new(175.0, 36.0))
                    .fill(BG_ELEVATED)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .rounding(Rounding::same(8.0));
                    if ui.add(bypass_btn).clicked() {
                        self.tab = Tab::Bypass;
                    }
                });

                if let Some(share_url) = &self.last_share_url {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(share_url)
                            .monospace()
                            .size(11.0)
                            .color(ACCENT_CYAN),
                    );
                }
                ui.add_space(4.0);
            });
        });

        ui.add_space(10.0);
        ui.columns(4, |cols| {
            metric_card(&mut cols[0], "↓ СКОРОСТЬ", &format_bps(snap.rx_bps), ACCENT_CYAN);
            metric_card(&mut cols[1], "↑ ОТДАЧА", &format_bps(snap.tx_bps), ACCENT_SEVEN);
            metric_card(
                &mut cols[2],
                "ТРАФИК",
                &format_bytes(snap.rx_bytes.saturating_add(snap.tx_bytes)),
                TEXT_PRIMARY,
            );
            metric_card(&mut cols[3], "АПТАЙМ", &format_uptime(snap.uptime_secs), STATUS_OK);
        });

        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Режим:").color(TEXT_MUTED));
                for mode in [RoutingMode::SmartBypass, RoutingMode::Global, RoutingMode::Direct] {
                    if ui
                        .selectable_label(self.state.routing_mode == mode, mode.label_ru())
                        .clicked()
                    {
                        self.state.routing_mode = mode;
                        self.persist_state();
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Движок: {}  |  Обходов РФ за сессию: {}  |  Через VPN: {}",
                    self.active_backend, snap.bypass_hits, snap.proxy_hits
                ))
                .monospace()
                .size(11.0)
                .color(TEXT_MUTED),
            );
        });
    }

    fn render_servers(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Добавить подписку или сервер").strong().size(15.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let edit = egui::TextEdit::singleline(&mut self.import_input)
                    .hint_text("https://... подписка, aida67://... или vless://...")
                    .desired_width(ui.available_width() - 210.0);
                ui.add(edit);

                if ui.button("Вставить").clicked() {
                    if let Some(clip) = read_clipboard() {
                        self.import_input = clip;
                    }
                }
                let add_btn = egui::Button::new(RichText::new("Добавить").color(BG_ROOT).strong())
                    .fill(ACCENT_CYAN);
                if ui.add_enabled(!self.busy, add_btn).clicked() {
                    let raw = self.import_input.clone();
                    self.import_input.clear();
                    self.trigger_import(raw);
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.busy, egui::Button::new("Пинг всех")).clicked() {
                    self.trigger_ping_all();
                }
                if ui.button("Выбрать самый быстрый").clicked() {
                    if let Some(id) = pick_fastest(&self.state.profiles) {
                        self.state.active_profile_id = Some(id);
                        self.persist_state();
                        self.set_toast("Выбран сервер с минимальным пингом", STATUS_OK);
                    } else {
                        self.set_toast("Сначала выполните пинг серверов", ACCENT_SEVEN);
                    }
                }
            });
        });

        ui.add_space(10.0);
        if !self.state.subscriptions.is_empty() {
            let subs = self.state.subscriptions.clone();
            for sub in subs {
                card_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&sub.title).strong().color(TEXT_PRIMARY));
                        ui.label(
                            RichText::new(format!("{} серверов", sub.profile_ids.len()))
                                .color(TEXT_MUTED)
                                .size(12.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Удалить").clicked() {
                                self.state.remove_subscription(&sub.id);
                                self.persist_state();
                            }
                            if ui.button("Поделиться").clicked() {
                                self.share_target(Some(&sub.id));
                            }
                            if ui.add_enabled(!self.busy, egui::Button::new("Обновить")).clicked() {
                                self.trigger_import(sub.url.clone());
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
        }

        ui.add_space(6.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            let profiles = self.state.profiles.clone();
            for p in profiles {
                let selected = self.state.active_profile_id.as_deref() == Some(p.id.as_str());
                Frame::none()
                    .fill(if selected { BG_ELEVATED } else { BG_CARD })
                    .stroke(Stroke::new(1.0_f32, if selected { ACCENT_CYAN } else { BORDER }))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let badge = format!(" {} ", p.protocol.label());
                            ui.label(
                                RichText::new(badge)
                                    .monospace()
                                    .size(11.0)
                                    .color(BG_ROOT)
                                    .background_color(ACCENT_SIX),
                            );
                            if ui.selectable_label(selected, RichText::new(&p.name).strong()).clicked()
                            {
                                self.state.active_profile_id = Some(p.id.clone());
                                self.persist_state();
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (ping_str, ping_col) = match p.last_ping_ms {
                                    Some(ms) if ms < 120 => (format!("{ms} ms"), STATUS_OK),
                                    Some(ms) if ms < 300 => (format!("{ms} ms"), ACCENT_SEVEN),
                                    Some(ms) => (format!("{ms} ms"), ACCENT_SIX),
                                    None => ("—".to_string(), TEXT_MUTED),
                                };
                                ui.label(RichText::new(ping_str).monospace().color(ping_col));
                                ui.label(
                                    RichText::new(p.security.label())
                                        .monospace()
                                        .size(10.0)
                                        .color(TEXT_MUTED),
                                );
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
    }

    fn render_bypass(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut smart = self.state.bypass_config.smart_ru_enabled;
                if ui
                    .checkbox(
                        &mut smart,
                        RichText::new("Автообход Госуслуг, банков и сервисов РФ (вкл. по умолчанию)")
                            .strong()
                            .size(15.0)
                            .color(ACCENT_SEVEN),
                    )
                    .changed()
                {
                    self.state.bypass_config.smart_ru_enabled = smart;
                    self.persist_state();
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for preset in DEFAULT_RU_PRESETS {
                    let mut on = self.state.bypass_config.enabled_categories.contains(&preset.id);
                    let label = format!("{}", preset.title_ru);
                    if ui.checkbox(&mut on, label).changed() {
                        self.state.bypass_config.set_category(preset.id, on);
                        self.persist_state();
                    }
                }
            });
        });

        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Программы без VPN (выбор в 1 клик)")
                    .strong()
                    .size(15.0),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.app_search)
                        .hint_text("Поиск программы...")
                        .desired_width(240.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.custom_app_input)
                        .hint_text("Свой процесс (например: firefox)")
                        .desired_width(220.0),
                );
                if ui.button("Добавить").clicked() {
                    let name = self.custom_app_input.trim().to_string();
                    if !name.is_empty() {
                        self.state.bypass_config.excluded_linux_apps.insert(name);
                        self.custom_app_input.clear();
                        self.persist_state();
                    }
                }
            });
            ui.add_space(6.0);

            let query = self.app_search.trim().to_lowercase();
            let apps = self.installed_apps.clone();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for app in apps {
                    if !query.is_empty()
                        && !app.name.to_lowercase().contains(&query)
                        && !app.binary.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    let mut excluded = self
                        .state
                        .bypass_config
                        .excluded_linux_apps
                        .contains(&app.binary);
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut excluded, RichText::new(&app.name).strong()).changed() {
                            if excluded {
                                self.state
                                    .bypass_config
                                    .excluded_linux_apps
                                    .insert(app.binary.clone());
                            } else {
                                self.state
                                    .bypass_config
                                    .excluded_linux_apps
                                    .remove(&app.binary);
                            }
                            self.persist_state();
                        }
                        ui.label(
                            RichText::new(&app.binary)
                                .monospace()
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                    });
                }
            });
        });

        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Свои домены без VPN").strong().size(14.0));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.custom_domain_input)
                        .hint_text("например: mybank.ru")
                        .desired_width(260.0),
                );
                if ui.button("Добавить домен").clicked() {
                    let dom = self.custom_domain_input.trim().to_string();
                    if !dom.is_empty() {
                        self.state.bypass_config.custom_bypass_domains.push(dom);
                        self.custom_domain_input.clear();
                        self.persist_state();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let domains = self.state.bypass_config.custom_bypass_domains.clone();
                for dom in domains {
                    if ui.small_button(format!("{dom} ×")).clicked() {
                        self.state
                            .bypass_config
                            .custom_bypass_domains
                            .retain(|d| d != &dom);
                        self.persist_state();
                    }
                }
            });
        });
    }

    fn render_logs_settings(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Движок:").color(TEXT_MUTED));
                for pref in [
                    EnginePreference::Auto,
                    EnginePreference::NativeRust,
                    EnginePreference::SingBox,
                    EnginePreference::Xray,
                ] {
                    if ui
                        .selectable_label(self.state.engine_pref == pref, pref.label_ru())
                        .clicked()
                    {
                        self.state.engine_pref = pref;
                        self.persist_state();
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let mut sp = self.state.system_proxy_enabled;
                if ui.checkbox(&mut sp, "Авто-системный прокси GNOME").changed() {
                    self.state.system_proxy_enabled = sp;
                    self.persist_state();
                }
                if ui.button("Зарегистрировать ссылки aida67://").clicked() {
                    let _ = Command::new("aida67-cli").arg("install-desktop").spawn();
                    self.set_toast("Выполнена регистрация обработчика aida67://", STATUS_OK);
                }
            });
        });

        ui.add_space(10.0);
        let logs = self.engine.logs();
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Журнал движка").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Очистить").clicked() {
                        self.engine.telemetry().clear_logs();
                    }
                    if ui.button("Копировать").clicked() {
                        let text = logs
                            .iter()
                            .map(|l| format!("[{}] {}", l.timestamp, l.message))
                            .collect::<Vec<_>>()
                            .join("\n");
                        copy_to_clipboard(&text);
                        self.set_toast("Логи скопированы", ACCENT_CYAN);
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .max_height(320.0)
                .show(ui, |ui| {
                    for line in logs {
                        let color = match line.level {
                            LogLevel::Info => TEXT_MUTED,
                            LogLevel::Warn => ACCENT_SEVEN,
                            LogLevel::Error => ACCENT_SIX,
                        };
                        ui.label(
                            RichText::new(format!("[{}] {}", line.timestamp, line.message))
                                .monospace()
                                .size(11.0)
                                .color(color),
                        );
                    }
                });
        });
    }
}

impl eframe::App for Aida67App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        ctx.request_repaint_after(Duration::from_millis(500));

        egui::TopBottomPanel::top("header")
            .frame(
                Frame::none()
                    .fill(BG_CARD)
                    .inner_margin(Margin::symmetric(16.0, 10.0))
                    .stroke(Stroke::new(1.0_f32, BORDER)),
            )
            .show(ctx, |ui| {
                self.render_header(ui);
            });

        egui::CentralPanel::default()
            .frame(Frame::none().fill(BG_ROOT).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                match self.tab {
                    Tab::Dashboard => self.render_dashboard(ui),
                    Tab::Servers => self.render_servers(ui),
                    Tab::Bypass => self.render_bypass(ui),
                    Tab::LogsSettings => self.render_logs_settings(ui),
                }

                if let Some((msg, color, at)) = self.toast.clone() {
                    if at.elapsed() < Duration::from_secs(4) {
                        ui.add_space(10.0);
                        Frame::none()
                            .fill(BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, color))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(12.0, 8.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).color(color).size(13.0));
                            });
                    }
                }
            });
    }
}

fn card_frame() -> Frame {
    Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(14.0))
}

fn metric_card(ui: &mut egui::Ui, label: &str, value: &str, accent: Color32) {
    card_frame().show(ui, |ui| {
        ui.label(RichText::new(label).size(11.0).color(TEXT_MUTED));
        ui.label(RichText::new(value).monospace().strong().size(16.0).color(accent));
    });
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("dejavu_regular".to_string(), FontData::from_static(FONT_REGULAR));
    fonts
        .font_data
        .insert("dejavu_bold".to_string(), FontData::from_static(FONT_BOLD));
    fonts
        .font_data
        .insert("dejavu_mono".to_string(), FontData::from_static(FONT_MONO));

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "dejavu_regular".to_string());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, "dejavu_mono".to_string());
    }
    ctx.set_fonts(fonts);
}

fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_ROOT;
    visuals.panel_fill = BG_ROOT;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x22, 0x2A, 0x3C);
    visuals.widgets.active.bg_fill = ACCENT_CYAN;
    visuals.selection.bg_fill = Color32::from_rgb(0x16, 0x4E, 0x63);
    ctx.set_visuals(visuals);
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
        .find(|a| a.starts_with("aida67://") || a.contains("#share="));

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AIDA67 VPN")
        .with_inner_size([920.0, 640.0])
        .with_min_inner_size([720.0, 520.0]);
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
            let app = Aida67App::new(cc, startup_uri.clone())
                .map_err(|e| Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string())) as Box<dyn std::error::Error + Send + Sync>)?;
            Ok(Box::new(app))
        }),
    )
}

//! Smart Russian bypass rules and per-app exclusion defaults.
//!
//! By default AIDA67 routes Gosuslugi, Russian banks, marketplaces, telecom portals,
//! and LAN addresses directly so essential local services keep working reliably.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};

use crate::models::RoutingMode;

/// Built-in bypass rule categories shown in the "Обход" screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BypassCategoryId {
    /// Gosuslugi, tax, courts, municipal and `.gov.ru` portals.
    Gov,
    /// Russian banks, Mir Pay, SBP, and NSPK.
    Banks,
    /// Ozon, Wildberries, Avito, Yandex, VK, and delivery services.
    Marketplaces,
    /// Russian mobile and broadband operators.
    Telecom,
    /// Local / private RFC1918 and loopback ranges.
    Lan,
}

impl BypassCategoryId {
    /// All built-in categories in UI display order.
    pub const ALL: [Self; 5] = [
        Self::Gov,
        Self::Banks,
        Self::Marketplaces,
        Self::Telecom,
        Self::Lan,
    ];

    /// Short string ID used over JNI and CLI flags.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gov => "gov",
            Self::Banks => "banks",
            Self::Marketplaces => "marketplaces",
            Self::Telecom => "telecom",
            Self::Lan => "lan",
        }
    }

    /// Parses a category identifier case-insensitively.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "gov" | "gosuslugi" => Some(Self::Gov),
            "banks" | "bank" => Some(Self::Banks),
            "marketplaces" | "market" | "services" => Some(Self::Marketplaces),
            "telecom" | "operators" => Some(Self::Telecom),
            "lan" | "local" => Some(Self::Lan),
            _ => None,
        }
    }

    /// Russian category title for UI.
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Gov => "Госуслуги и гос. сервисы",
            Self::Banks => "Банки РФ и СБП",
            Self::Marketplaces => "Маркетплейсы и сервисы РФ",
            Self::Telecom => "Операторы связи",
            Self::Lan => "Локальная сеть (LAN)",
        }
    }
}

/// Metadata for a well-known Russian Android app used for auto-exclusion and UI badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuAppPreset {
    /// Android package name.
    pub package: &'static str,
    /// Display name in Russian.
    pub title: &'static str,
    /// Parent category.
    pub category: BypassCategoryId,
}

/// Static preset descriptor for a bypass category.
#[derive(Debug, Clone, Copy)]
pub struct BypassCategoryPreset {
    /// Category identifier.
    pub id: BypassCategoryId,
    /// Russian UI label.
    pub title_ru: &'static str,
    /// Short description shown below the toggle.
    pub description_ru: &'static str,
    /// Domain suffixes matched directly without VPN.
    pub domains: &'static [&'static str],
    /// Android package names associated with this category.
    pub android_packages: &'static [&'static str],
}

/// Default Russian app presets included out of the box.
pub const RU_APP_PRESETS: &[RuAppPreset] = &[
    RuAppPreset { package: "ru.rostel", title: "Госуслуги", category: BypassCategoryId::Gov },
    RuAppPreset { package: "ru.gosuslugi.pos", title: "Госуслуги Решаем вместе", category: BypassCategoryId::Gov },
    RuAppPreset { package: "ru.gosuslugi.auto", title: "Госуслуги Авто", category: BypassCategoryId::Gov },
    RuAppPreset { package: "ru.gosuslugi.culture", title: "Госуслуги Культура", category: BypassCategoryId::Gov },
    RuAppPreset { package: "ru.nalog.lkfl", title: "Налоги ФЛ", category: BypassCategoryId::Gov },
    RuAppPreset { package: "ru.mos.app", title: "Моя Москва", category: BypassCategoryId::Gov },
    RuAppPreset { package: "ru.russianpost.client", title: "Почта России", category: BypassCategoryId::Gov },
    RuAppPreset { package: "ru.sberbankmobile", title: "СберБанк Онлайн", category: BypassCategoryId::Banks },
    RuAppPreset { package: "com.idamob.tinkoff.android", title: "Т-Банк (Тинькофф)", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.vtb24.mobilebanking.android", title: "ВТБ Онлайн", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.alfabank.mobile.android", title: "Альфа-Банк", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.gazprombank.android.mobilebank.app", title: "Газпромбанк", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.raiffeisennews", title: "Райффайзен Онлайн", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.sovcombank.halva", title: "Халва — Совкомбанк", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.nspk.mirpay", title: "Mir Pay", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.nspk.sbpay", title: "СБПэй", category: BypassCategoryId::Banks },
    RuAppPreset { package: "ru.ozon.app.android", title: "Ozon", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "com.wildberries.ru", title: "Wildberries", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "com.avito.android", title: "Авито", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "ru.yandex.taxi", title: "Яндекс Go", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "ru.yandex.yandexmaps", title: "Яндекс Карты", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "ru.dublgis.dgismobile", title: "2ГИС", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "ru.kinopoisk", title: "Кинопоиск", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "com.vkontakte.android", title: "ВКонтакте", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "ru.vk.vkvideo", title: "VK Видео", category: BypassCategoryId::Marketplaces },
    RuAppPreset { package: "ru.mts.mymts", title: "Мой МТС", category: BypassCategoryId::Telecom },
    RuAppPreset { package: "ru.megafon.mlk", title: "МегаФон", category: BypassCategoryId::Telecom },
    RuAppPreset { package: "ru.beeline.services", title: "Билайн", category: BypassCategoryId::Telecom },
    RuAppPreset { package: "ru.tele2.mytele2", title: "t2 (Tele2)", category: BypassCategoryId::Telecom },
];

/// Built-in category presets enabled on first launch.
pub const DEFAULT_RU_PRESETS: &[BypassCategoryPreset] = &[
    BypassCategoryPreset {
        id: BypassCategoryId::Gov,
        title_ru: "Госуслуги и гос. сервисы",
        description_ru: "Госуслуги, ФНС, Мос.ру, Почта России, домены .gov.ru и .рф",
        domains: &[
            "gosuslugi.ru",
            "esia.gosuslugi.ru",
            "gu-st.ru",
            "gov.ru",
            "nalog.gov.ru",
            "nalog.ru",
            "mos.ru",
            "pochta.ru",
            "pfr.gov.ru",
            "sfr.gov.ru",
            "fssp.gov.ru",
            "gibdd.ru",
            "rzd.ru",
            "xn--p1ai",
            "рф",
        ],
        android_packages: &[
            "ru.rostel",
            "ru.gosuslugi.pos",
            "ru.gosuslugi.auto",
            "ru.gosuslugi.culture",
            "ru.nalog.lkfl",
            "ru.mos.app",
            "ru.russianpost.client",
        ],
    },
    BypassCategoryPreset {
        id: BypassCategoryId::Banks,
        title_ru: "Банки РФ и СБП",
        description_ru: "Сбер, Т-Банк, ВТБ, Альфа, Газпромбанк, НСПК, Мир, СБП",
        domains: &[
            "sberbank.ru",
            "online.sberbank.ru",
            "sber.ru",
            "tbank.ru",
            "tinkoff.ru",
            "vtb.ru",
            "alfabank.ru",
            "gazprombank.ru",
            "raiffeisen.ru",
            "sovcombank.ru",
            "nspk.ru",
            "mironline.ru",
            "cbr.ru",
            "sbp.nspk.ru",
        ],
        android_packages: &[
            "ru.sberbankmobile",
            "com.idamob.tinkoff.android",
            "ru.vtb24.mobilebanking.android",
            "ru.alfabank.mobile.android",
            "ru.gazprombank.android.mobilebank.app",
            "ru.raiffeisennews",
            "ru.sovcombank.halva",
            "ru.nspk.mirpay",
            "ru.nspk.sbpay",
        ],
    },
    BypassCategoryPreset {
        id: BypassCategoryId::Marketplaces,
        title_ru: "Маркетплейсы и сервисы РФ",
        description_ru: "Ozon, Wildberries, Авито, Яндекс, 2ГИС, Кинопоиск, ВК",
        domains: &[
            "ozon.ru",
            "ozone.ru",
            "wildberries.ru",
            "wb.ru",
            "wbbasket.ru",
            "avito.ru",
            "yandex.ru",
            "ya.ru",
            "yandex.net",
            "yastatic.net",
            "kinopoisk.ru",
            "2gis.ru",
            "vk.com",
            "vkvideo.ru",
            "vkuser.net",
            "userapi.com",
            "mail.ru",
            "dzen.ru",
            "rutube.ru",
        ],
        android_packages: &[
            "ru.ozon.app.android",
            "com.wildberries.ru",
            "com.avito.android",
            "ru.yandex.taxi",
            "ru.yandex.yandexmaps",
            "ru.dublgis.dgismobile",
            "ru.kinopoisk",
            "com.vkontakte.android",
            "ru.vk.vkvideo",
        ],
    },
    BypassCategoryPreset {
        id: BypassCategoryId::Telecom,
        title_ru: "Операторы связи",
        description_ru: "МТС, МегаФон, Билайн, t2 (Tele2)",
        domains: &["mts.ru", "megafon.ru", "beeline.ru", "tele2.ru", "t2.ru", "yota.ru"],
        android_packages: &[
            "ru.mts.mymts",
            "ru.megafon.mlk",
            "ru.beeline.services",
            "ru.tele2.mytele2",
        ],
    },
    BypassCategoryPreset {
        id: BypassCategoryId::Lan,
        title_ru: "Локальная сеть (LAN)",
        description_ru: "Роутер, локальные адреса 192.168.x.x, 10.x.x.x, .local",
        domains: &["local", "localhost", "lan", "home.arpa"],
        android_packages: &[],
    },
];

/// Routing decision produced by [`BypassConfig::should_bypass`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BypassDecision {
    /// Traffic bypasses VPN and connects directly.
    Direct(&'static str),
    /// Traffic must be forwarded through the active VPN outbound.
    Proxy,
}

impl BypassDecision {
    /// Returns true if traffic should go directly without VPN.
    pub fn is_direct(&self) -> bool {
        matches!(self, Self::Direct(_))
    }
}

/// User-editable split-tunneling and smart bypass configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BypassConfig {
    /// Master toggle for automatic Russian service bypass (enabled by default).
    #[serde(default = "default_true")]
    pub smart_ru_enabled: bool,
    /// Enabled built-in categories (all enabled by default).
    #[serde(default = "default_enabled_categories")]
    pub enabled_categories: BTreeSet<BypassCategoryId>,
    /// Android package names excluded from the VPN tunnel (`addDisallowedApplication`).
    #[serde(default = "default_excluded_android_apps")]
    pub excluded_apps: BTreeSet<String>,
    /// Linux binary/process names excluded from VPN routing.
    #[serde(default)]
    pub excluded_linux_apps: BTreeSet<String>,
    /// Extra domain suffixes added by the user.
    #[serde(default)]
    pub custom_bypass_domains: Vec<String>,
    /// Extra IPv4/IPv6 CIDR blocks added by the user.
    #[serde(default)]
    pub custom_bypass_cidrs: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_enabled_categories() -> BTreeSet<BypassCategoryId> {
    BypassCategoryId::ALL.into_iter().collect()
}

fn default_excluded_android_apps() -> BTreeSet<String> {
    RU_APP_PRESETS.iter().map(|app| app.package.to_string()).collect()
}

impl Default for BypassConfig {
    fn default() -> Self {
        Self {
            smart_ru_enabled: true,
            enabled_categories: default_enabled_categories(),
            excluded_apps: default_excluded_android_apps(),
            excluded_linux_apps: BTreeSet::new(),
            custom_bypass_domains: Vec::new(),
            custom_bypass_cidrs: Vec::new(),
        }
    }
}

impl BypassConfig {
    /// Enables or disables a category and synchronizes its preset Android packages.
    pub fn set_category(&mut self, category: BypassCategoryId, enabled: bool) {
        if enabled {
            self.enabled_categories.insert(category);
            if let Some(preset) = DEFAULT_RU_PRESETS.iter().find(|p| p.id == category) {
                for pkg in preset.android_packages {
                    self.excluded_apps.insert((*pkg).to_string());
                }
            }
        } else {
            self.enabled_categories.remove(&category);
            if let Some(preset) = DEFAULT_RU_PRESETS.iter().find(|p| p.id == category) {
                for pkg in preset.android_packages {
                    self.excluded_apps.remove(*pkg);
                }
            }
        }
    }

    /// Re-applies all default Russian bypass categories and packages.
    pub fn reset_ru_defaults(&mut self) {
        self.smart_ru_enabled = true;
        self.enabled_categories = default_enabled_categories();
        for pkg in default_excluded_android_apps() {
            self.excluded_apps.insert(pkg);
        }
    }

    /// Collects all currently active bypass domain suffixes (for sing-box/xray export).
    pub fn active_domains(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.smart_ru_enabled {
            for preset in DEFAULT_RU_PRESETS {
                if self.enabled_categories.contains(&preset.id) {
                    for domain in preset.domains {
                        out.push((*domain).to_string());
                    }
                }
            }
        }
        for custom in &self.custom_bypass_domains {
            let trimmed = normalize_domain(custom);
            if !trimmed.is_empty() {
                out.push(trimmed);
            }
        }
        out
    }

    /// Evaluates whether a destination host/IP/process should bypass the VPN.
    pub fn should_bypass(
        &self,
        mode: RoutingMode,
        host: &str,
        ip: Option<IpAddr>,
        process_name: Option<&str>,
    ) -> BypassDecision {
        match mode {
            RoutingMode::Direct => return BypassDecision::Direct("routing_mode:direct"),
            RoutingMode::Global => {
                // Explicit per-app exclusions still apply even in Global mode so banking/Gov apps stay reachable.
                if self.is_linux_process_excluded(process_name) {
                    return BypassDecision::Direct("excluded_app");
                }
                if let Some(addr) = ip {
                    if is_lan_ip(addr) {
                        return BypassDecision::Direct("lan_ip");
                    }
                }
                return BypassDecision::Proxy;
            }
            RoutingMode::SmartBypass => {}
        }

        if self.is_linux_process_excluded(process_name) {
            return BypassDecision::Direct("excluded_app");
        }

        let normalized = normalize_domain(host);
        if let Some(parsed_ip) = ip.or_else(|| normalized.parse::<IpAddr>().ok()) {
            if self.enabled_categories.contains(&BypassCategoryId::Lan) && is_lan_ip(parsed_ip) {
                return BypassDecision::Direct("lan_ip");
            }
            if self
                .custom_bypass_cidrs
                .iter()
                .any(|cidr| ip_matches_cidr(parsed_ip, cidr))
            {
                return BypassDecision::Direct("custom_cidr");
            }
        }

        if self
            .custom_bypass_domains
            .iter()
            .any(|suffix| domain_matches(&normalized, suffix))
        {
            return BypassDecision::Direct("custom_domain");
        }

        if self.smart_ru_enabled {
            for preset in DEFAULT_RU_PRESETS {
                if !self.enabled_categories.contains(&preset.id) {
                    continue;
                }
                if preset.domains.iter().any(|suffix| domain_matches(&normalized, suffix)) {
                    return BypassDecision::Direct(preset.id.as_str());
                }
            }
        }

        BypassDecision::Proxy
    }

    fn is_linux_process_excluded(&self, process_name: Option<&str>) -> bool {
        let Some(raw) = process_name else {
            return false;
        };
        let candidate = raw.trim().to_ascii_lowercase();
        if candidate.is_empty() {
            return false;
        }
        self.excluded_linux_apps.iter().any(|entry| {
            let needle = entry.trim().to_ascii_lowercase();
            !needle.is_empty() && (candidate == needle || candidate.contains(&needle))
        })
    }
}

/// Normalizes a domain name or URL-like host fragment for suffix matching.
pub fn normalize_domain(input: &str) -> String {
    input
        .trim()
        .trim_end_matches('.')
        .trim_start_matches("*.")
        .trim_start_matches('.')
        .to_ascii_lowercase()
}

/// Returns true when `host` equals `suffix` or is a subdomain of `suffix`.
pub fn domain_matches(host: &str, suffix: &str) -> bool {
    let h = normalize_domain(host);
    let s = normalize_domain(suffix);
    if h.is_empty() || s.is_empty() {
        return false;
    }
    if h == s {
        return true;
    }
    h.ends_with(&format!(".{s}"))
}

/// Returns true for private, loopback, link-local, and multicast IP ranges.
pub fn is_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_lan_v4(v4),
        IpAddr::V6(v6) => is_lan_v6(v6),
    }
}

fn is_lan_v4(v4: Ipv4Addr) -> bool {
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
}

fn is_lan_v6(v6: Ipv6Addr) -> bool {
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (v6.segments()[0] & 0xFE00) == 0xFC00
        || (v6.segments()[0] & 0xFFC0) == 0xFE80
}

/// Checks whether `ip` belongs to a CIDR notation string (e.g. `192.168.0.0/16`).
pub fn ip_matches_cidr(ip: IpAddr, cidr: &str) -> bool {
    let Some((net_str, prefix_str)) = cidr.trim().split_once('/') else {
        return cidr.trim().parse::<IpAddr>().ok() == Some(ip);
    };
    let Ok(prefix) = prefix_str.parse::<u32>() else {
        return false;
    };
    match (ip, net_str.parse::<IpAddr>()) {
        (IpAddr::V4(addr), Ok(IpAddr::V4(net))) if prefix <= 32 => {
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            (u32::from(addr) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(addr), Ok(IpAddr::V6(net))) if prefix <= 128 => {
            let mask = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - prefix)
            };
            (u128::from(addr) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

/// Looks up the preset metadata for an Android package name, if known.
pub fn find_ru_app_preset(package_name: &str) -> Option<&'static RuAppPreset> {
    RU_APP_PRESETS.iter().find(|p| p.package == package_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_enables_gosuslugi_and_banks() {
        let cfg = BypassConfig::default();
        assert!(cfg.smart_ru_enabled);
        assert!(cfg.enabled_categories.contains(&BypassCategoryId::Gov));
        assert!(cfg.enabled_categories.contains(&BypassCategoryId::Banks));
        assert!(cfg.excluded_apps.contains("ru.rostel"));
        assert!(cfg.excluded_apps.contains("ru.sberbankmobile"));
        assert!(cfg.excluded_apps.contains("com.idamob.tinkoff.android"));
    }

    #[test]
    fn smart_bypass_routes_gosuslugi_direct_and_youtube_proxy() {
        let cfg = BypassConfig::default();
        assert_eq!(
            cfg.should_bypass(RoutingMode::SmartBypass, "esia.gosuslugi.ru", None, None),
            BypassDecision::Direct("gov")
        );
        assert_eq!(
            cfg.should_bypass(RoutingMode::SmartBypass, "online.sberbank.ru", None, None),
            BypassDecision::Direct("banks")
        );
        assert_eq!(
            cfg.should_bypass(RoutingMode::SmartBypass, "www.youtube.com", None, None),
            BypassDecision::Proxy
        );
    }

    #[test]
    fn smart_bypass_does_not_match_spoofed_suffix() {
        let cfg = BypassConfig::default();
        assert_eq!(
            cfg.should_bypass(RoutingMode::SmartBypass, "evilgosuslugi.ru", None, None),
            BypassDecision::Proxy
        );
    }

    #[test]
    fn global_mode_proxies_gosuslugi_unless_process_excluded() {
        let mut cfg = BypassConfig::default();
        cfg.excluded_linux_apps.insert("firefox".to_string());
        assert_eq!(
            cfg.should_bypass(RoutingMode::Global, "gosuslugi.ru", None, None),
            BypassDecision::Proxy
        );
        assert_eq!(
            cfg.should_bypass(RoutingMode::Global, "youtube.com", None, Some("firefox")),
            BypassDecision::Direct("excluded_app")
        );
    }

    #[test]
    fn custom_cidr_and_lan_detection_work() {
        let mut cfg = BypassConfig::default();
        cfg.custom_bypass_cidrs.push("185.15.58.0/24".to_string());
        assert!(cfg
            .should_bypass(
                RoutingMode::SmartBypass,
                "192.168.1.1",
                Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1))),
                None
            )
            .is_direct());
        assert_eq!(
            cfg.should_bypass(
                RoutingMode::SmartBypass,
                "185.15.58.10",
                Some(IpAddr::V4(Ipv4Addr::new(185, 15, 58, 10))),
                None
            ),
            BypassDecision::Direct("custom_cidr")
        );
    }

    #[test]
    fn disabling_category_removes_its_preset_packages() {
        let mut cfg = BypassConfig::default();
        cfg.set_category(BypassCategoryId::Gov, false);
        assert!(!cfg.excluded_apps.contains("ru.rostel"));
        assert!(cfg.excluded_apps.contains("ru.sberbankmobile"));
        assert_eq!(
            cfg.should_bypass(RoutingMode::SmartBypass, "gosuslugi.ru", None, None),
            BypassDecision::Proxy
        );
    }
}

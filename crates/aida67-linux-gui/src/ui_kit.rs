//! Custom SensorPanel design system & Painter-rendered widgets for AIDA67 Linux GUI.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Response, RichText, Rounding, Sense, Stroke, Ui, Vec2,
};

const FONT_EXO_REG: &[u8] = include_bytes!("../../../assets/fonts/Exo2-Regular.ttf");
const FONT_EXO_SEMI: &[u8] = include_bytes!("../../../assets/fonts/Exo2-SemiBold.ttf");
const FONT_EXO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Exo2-Bold.ttf");
const FONT_MONO_REG: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono.ttf");
const FONT_MONO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf");

// Refined dark SensorPanel palette (contrast >= 4.5:1 on surfaces).
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x09, 0x0B, 0x10);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(0x0E, 0x11, 0x18);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x13, 0x17, 0x22);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x19, 0x20, 0x2E);
pub const BG_INPUT: Color32 = Color32::from_rgb(0x0C, 0x0F, 0x16);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x21, 0x28, 0x38);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x30, 0x3B, 0x52);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA3, 0xB1, 0xC6);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x74, 0x83, 0x9C);

pub const ACCENT_SIX: Color32 = Color32::from_rgb(0xE6, 0x39, 0x46); // VPN ("6")
pub const ACCENT_SEVEN: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B); // RU Bypass ("7")
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(0x22, 0xD3, 0xEE); // Balance / primary
pub const ACCENT_CYAN_HOVER: Color32 = Color32::from_rgb(0x4E, 0xDF, 0xF5);
pub const STATUS_OK: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
pub const BG_ACTIVE_NAV: Color32 = Color32::from_rgb(0x17, 0x21, 0x32);
pub const BG_ERROR_SOFT: Color32 = Color32::from_rgb(0x26, 0x14, 0x18);
pub const BG_OK_SOFT: Color32 = Color32::from_rgb(0x10, 0x24, 0x1E);
pub const BG_AMBER_SOFT: Color32 = Color32::from_rgb(0x26, 0x1E, 0x10);

pub const FAMILY_SEMI: &str = "exo_semi";
pub const FAMILY_BOLD: &str = "exo_bold";
pub const FAMILY_MONO_BOLD: &str = "jb_mono_bold";

/// Loads static Exo 2 + JetBrains Mono font families with full Cyrillic and arrow coverage.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("exo_reg".to_string(), FontData::from_static(FONT_EXO_REG));
    fonts
        .font_data
        .insert("exo_semi".to_string(), FontData::from_static(FONT_EXO_SEMI));
    fonts
        .font_data
        .insert("exo_bold".to_string(), FontData::from_static(FONT_EXO_BOLD));
    fonts
        .font_data
        .insert("jb_mono".to_string(), FontData::from_static(FONT_MONO_REG));
    fonts
        .font_data
        .insert("jb_mono_bold".to_string(), FontData::from_static(FONT_MONO_BOLD));

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "exo_reg".to_string());
        // JetBrains Mono carries arrow glyphs (↓/↑) absent in Exo 2.
        prop.insert(1, "jb_mono".to_string());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, "jb_mono".to_string());
    }
    fonts.families.insert(
        FontFamily::Name(FAMILY_SEMI.into()),
        vec!["exo_semi".to_string(), "jb_mono".to_string()],
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_BOLD.into()),
        vec!["exo_bold".to_string(), "jb_mono_bold".to_string()],
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_MONO_BOLD.into()),
        vec!["jb_mono_bold".to_string()],
    );
    ctx.set_fonts(fonts);
}

/// Applies clean global dark theme metrics to `egui`.
pub fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_CANVAS;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0x22, 0xD3, 0xEE, 70);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.rounding = Rounding::same(8.0);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x22, 0x2B, 0x3E);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);
    visuals.widgets.active.bg_fill = ACCENT_CYAN;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, BG_CANVAS);
    visuals.widgets.active.rounding = Rounding::same(8.0);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;
    ctx.set_style(style);
}

pub fn bold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Name(FAMILY_BOLD.into())))
        .color(color)
}

pub fn semi_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Name(FAMILY_SEMI.into())))
        .color(color)
}

pub fn body_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Proportional))
        .color(color)
}

pub fn mono_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Monospace))
        .color(color)
}

pub fn mono_bold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Name(FAMILY_MONO_BOLD.into())))
        .color(color)
}

/// Authored single-weight stroke icons (zero emojis).
#[derive(Clone, Copy)]
pub enum IconKind {
    Dashboard,
    Servers,
    Shield,
    Logs,
    Share,
    Paste,
    Plus,
    Refresh,
    Zap,
    Trash,
    Search,
    Copy,
}

/// Draws a crisp 1.6px-stroke geometric vector icon centered in `rect`.
pub fn draw_icon(painter: &egui::Painter, rect: Rect, kind: IconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let stroke = Stroke::new(1.6_f32, color);

    match kind {
        IconKind::Dashboard => {
            painter.circle_stroke(c, r, stroke);
            let needle = Pos2::new(c.x + r * 0.55, c.y - r * 0.45);
            painter.line_segment([c, needle], stroke);
            painter.circle_filled(c, 1.8_f32, color);
        }
        IconKind::Servers => {
            for dy in [-r * 0.58, r * 0.58] {
                let row = Rect::from_center_size(Pos2::new(c.x, c.y + dy), Vec2::new(r * 2.0, r * 0.72));
                painter.rect_stroke(row, Rounding::same(2.5), stroke);
                painter.circle_filled(Pos2::new(row.left() + 4.5, row.center().y), 1.4_f32, color);
            }
        }
        IconKind::Shield => {
            let pts = vec![
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r * 0.85, c.y - r * 0.55),
                Pos2::new(c.x + r * 0.72, c.y + r * 0.25),
                Pos2::new(c.x, c.y + r),
                Pos2::new(c.x - r * 0.72, c.y + r * 0.25),
                Pos2::new(c.x - r * 0.85, c.y - r * 0.55),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment(
                [Pos2::new(c.x - r * 0.3, c.y), Pos2::new(c.x - r * 0.05, c.y + r * 0.28)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.05, c.y + r * 0.28), Pos2::new(c.x + r * 0.36, c.y - r * 0.22)],
                stroke,
            );
        }
        IconKind::Logs => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 2.0, r * 1.7));
            painter.rect_stroke(box_r, Rounding::same(2.5), stroke);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.55, c.y - r * 0.28), Pos2::new(c.x - r * 0.18, c.y)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.18, c.y), Pos2::new(c.x - r * 0.55, c.y + r * 0.28)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.05, c.y + r * 0.28), Pos2::new(c.x + r * 0.55, c.y + r * 0.28)],
                stroke,
            );
        }
        IconKind::Share => {
            let p1 = Pos2::new(c.x - r * 0.6, c.y);
            let p2 = Pos2::new(c.x + r * 0.55, c.y - r * 0.6);
            let p3 = Pos2::new(c.x + r * 0.55, c.y + r * 0.6);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p1, p3], stroke);
            for p in [p1, p2, p3] {
                painter.circle_filled(p, 2.3_f32, color);
            }
        }
        IconKind::Paste => {
            let board = Rect::from_center_size(Pos2::new(c.x, c.y + r * 0.12), Vec2::new(r * 1.5, r * 1.7));
            painter.rect_stroke(board, Rounding::same(2.0), stroke);
            let clip = Rect::from_center_size(Pos2::new(c.x, board.top()), Vec2::new(r * 0.72, r * 0.42));
            painter.rect_filled(clip, Rounding::same(1.5), color);
        }
        IconKind::Plus => {
            painter.line_segment([Pos2::new(c.x - r * 0.75, c.y), Pos2::new(c.x + r * 0.75, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.75), Pos2::new(c.x, c.y + r * 0.75)], stroke);
        }
        IconKind::Refresh => {
            draw_arc(painter, c, r * 0.85, -PI * 0.75, PI * 1.05, 18, stroke);
            let tip = Pos2::new(c.x + r * 0.62, c.y - r * 0.58);
            painter.line_segment([tip, Pos2::new(tip.x, tip.y + r * 0.45)], stroke);
            painter.line_segment([tip, Pos2::new(tip.x - r * 0.45, tip.y)], stroke);
        }
        IconKind::Zap => {
            let pts = vec![
                Pos2::new(c.x + r * 0.15, c.y - r),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.08),
                Pos2::new(c.x, c.y + r * 0.08),
                Pos2::new(c.x - r * 0.15, c.y + r),
                Pos2::new(c.x + r * 0.55, c.y - r * 0.08),
                Pos2::new(c.x, c.y - r * 0.08),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        IconKind::Trash => {
            painter.line_segment([Pos2::new(c.x - r * 0.75, c.y - r * 0.55), Pos2::new(c.x + r * 0.75, c.y - r * 0.55)], stroke);
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.55, c.y - r * 0.55),
                Pos2::new(c.x + r * 0.55, c.y + r * 0.8),
            );
            painter.rect_stroke(body, Rounding::same(2.0), stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.25, c.y - r * 0.85), Pos2::new(c.x + r * 0.25, c.y - r * 0.85)], stroke);
        }
        IconKind::Search => {
            let lens = Pos2::new(c.x - r * 0.15, c.y - r * 0.15);
            painter.circle_stroke(lens, r * 0.62, stroke);
            painter.line_segment(
                [Pos2::new(lens.x + r * 0.44, lens.y + r * 0.44), Pos2::new(c.x + r * 0.82, c.y + r * 0.82)],
                stroke,
            );
        }
        IconKind::Copy => {
            let back = Rect::from_center_size(Pos2::new(c.x - r * 0.2, c.y - r * 0.2), Vec2::new(r * 1.15, r * 1.3));
            let front = Rect::from_center_size(Pos2::new(c.x + r * 0.25, c.y + r * 0.25), Vec2::new(r * 1.15, r * 1.3));
            painter.rect_stroke(back, Rounding::same(2.0), stroke);
            painter.rect_filled(front, Rounding::same(2.0), BG_SURFACE);
            painter.rect_stroke(front, Rounding::same(2.0), stroke);
        }
    }
}

fn draw_arc(painter: &egui::Painter, center: Pos2, radius: f32, start: f32, end: f32, steps: usize, stroke: Stroke) {
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start + (end - start) * t;
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(pts, stroke));
}

#[derive(Clone, Copy)]
pub enum BtnKind {
    Primary,
    Secondary,
    Subtle,
    Danger,
}

/// Custom styled action button with optional leading vector icon and generous padding.
pub fn styled_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<IconKind>,
    kind: BtnKind,
    min_size: Vec2,
    enabled: bool,
) -> Response {
    let font = FontId::new(13.5, FontFamily::Name(FAMILY_SEMI.into()));
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), TEXT_PRIMARY);
    let icon_space = if icon.is_some() { 22.0 } else { 0.0 };
    let desired = Vec2::new(
        (galley.size().x + icon_space + 30.0).max(min_size.x),
        38.0_f32.max(min_size.y),
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (bg, border, fg) = match (kind, enabled, hovered, pressed) {
        (BtnKind::Primary, false, _, _) => (BG_ELEVATED, BORDER_SUBTLE, TEXT_MUTED),
        (BtnKind::Primary, true, _, true) => (Color32::from_rgb(0x16, 0xA8, 0xC2), ACCENT_CYAN, BG_CANVAS),
        (BtnKind::Primary, true, true, false) => (ACCENT_CYAN_HOVER, ACCENT_CYAN_HOVER, BG_CANVAS),
        (BtnKind::Primary, true, false, false) => (ACCENT_CYAN, ACCENT_CYAN, BG_CANVAS),
        (BtnKind::Secondary, false, _, _) => (BG_SURFACE, BORDER_SUBTLE, TEXT_MUTED),
        (BtnKind::Secondary, true, true, _) => (Color32::from_rgb(0x22, 0x2B, 0x3F), BORDER_STRONG, TEXT_PRIMARY),
        (BtnKind::Secondary, true, false, _) => (BG_ELEVATED, BORDER_SUBTLE, TEXT_PRIMARY),
        (BtnKind::Subtle, true, true, _) => (BG_ELEVATED, BORDER_SUBTLE, TEXT_PRIMARY),
        (BtnKind::Subtle, _, _, _) => (Color32::TRANSPARENT, Color32::TRANSPARENT, TEXT_SECONDARY),
        (BtnKind::Danger, true, true, _) => (BG_ERROR_SOFT, ACCENT_SIX, ACCENT_SIX),
        (BtnKind::Danger, _, _, _) => (BG_ELEVATED, BORDER_SUBTLE, TEXT_SECONDARY),
    };

    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(10.0), bg);
    if border != Color32::TRANSPARENT {
        p.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, border));
    }

    let total_w = galley.size().x + icon_space;
    let start_x = rect.center().x - total_w / 2.0;
    if let Some(ik) = icon {
        let icon_rect = Rect::from_center_size(Pos2::new(start_x + 8.0, rect.center().y), Vec2::splat(16.0));
        draw_icon(p, icon_rect, ik, fg);
    }
    p.text(
        Pos2::new(start_x + icon_space, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );

    if enabled {
        response
    } else {
        response.on_disabled_hover_text("Операция выполняется")
    }
}

/// Full-width sidebar navigation button with authored vector icon (no one-sided bar).
pub fn nav_item(ui: &mut Ui, label: &str, icon: IconKind, selected: bool) -> Response {
    let desired = Vec2::new(ui.available_width(), 42.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let bg = if selected {
        BG_ACTIVE_NAV
    } else if response.hovered() {
        BG_SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let border = if selected { BORDER_STRONG } else { Color32::TRANSPARENT };
    let fg = if selected {
        TEXT_PRIMARY
    } else if response.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    let icon_color = if selected { ACCENT_CYAN } else { fg };

    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(10.0), bg);
    if border != Color32::TRANSPARENT {
        p.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, border));
    }

    let icon_rect = Rect::from_center_size(Pos2::new(rect.left() + 22.0, rect.center().y), Vec2::splat(18.0));
    draw_icon(p, icon_rect, icon, icon_color);

    let font = FontId::new(14.0, FontFamily::Name(FAMILY_SEMI.into()));
    p.text(Pos2::new(rect.left() + 44.0, rect.center().y), Align2::LEFT_CENTER, label, font, fg);
    response
}

/// Smooth modern pill toggle switch (`44×24`).
pub fn toggle_switch(ui: &mut Ui, value: &mut bool, active_color: Color32) -> Response {
    let desired = Vec2::new(44.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }

    let anim = ui.ctx().animate_bool(response.id, *value);
    let track = if *value { active_color } else { Color32::from_rgb(0x27, 0x30, 0x42) };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(12.0), track);
    if !*value {
        p.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, BORDER_STRONG));
    }

    let thumb_x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), anim);
    p.circle_filled(Pos2::new(thumb_x, rect.center().y), 9.0, Color32::WHITE);
    response
}

/// Flagship 184×184 circular AIDA67 instrument dial with 36 ticks and power glyph.
pub fn power_dial(ui: &mut Ui, connected: bool, busy: bool) -> Response {
    let size = 188.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = !busy && response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let c = rect.center();
    let p = ui.painter();
    let ring_color = if busy {
        ACCENT_SEVEN
    } else if connected {
        STATUS_OK
    } else if hovered {
        ACCENT_CYAN
    } else {
        BORDER_STRONG
    };

    // Outer metallic instrument ring + recessed inner dial face.
    p.circle_filled(c, 92.0, Color32::from_rgb(0x10, 0x14, 0x1E));
    p.circle_stroke(c, 92.0, Stroke::new(1.5_f32, BORDER_SUBTLE));

    // 36 diagnostic ticks echoing the AIDA67 hexagonal bezel.
    for i in 0..36 {
        let angle = (i as f32 / 36.0) * TAU - FRAC_PI_2;
        let major = i % 3 == 0;
        let r0 = if major { 78.0 } else { 81.5 };
        let r1 = 87.0;
        let a = Pos2::new(c.x + r0 * angle.cos(), c.y + r0 * angle.sin());
        let b = Pos2::new(c.x + r1 * angle.cos(), c.y + r1 * angle.sin());
        let tick_color = if connected && i % 2 == 0 {
            STATUS_OK
        } else if major {
            Color32::from_rgb(0x47, 0x55, 0x69)
        } else {
            Color32::from_rgb(0x28, 0x31, 0x42)
        };
        p.line_segment([a, b], Stroke::new(if major { 1.8_f32 } else { 1.1_f32 }, tick_color));
    }

    // Active status arc.
    if connected || busy {
        let time = ui.input(|i| i.time) as f32;
        let start = if busy { time * 2.5 } else { -FRAC_PI_2 };
        let span = if busy { PI * 0.85 } else { TAU * 0.999 };
        draw_arc(p, c, 70.0, start, start + span, 48, Stroke::new(3.0_f32, ring_color));
    } else {
        p.circle_stroke(c, 70.0, Stroke::new(2.0_f32, ring_color));
    }

    let inner_fill = if connected {
        Color32::from_rgb(0x10, 0x24, 0x1E)
    } else if hovered {
        Color32::from_rgb(0x18, 0x22, 0x33)
    } else {
        BG_SURFACE
    };
    p.circle_filled(c, 64.0, inner_fill);

    // Vector power symbol inside center button.
    let glyph_center = Pos2::new(c.x, c.y - 8.0);
    let glyph_color = if busy {
        ACCENT_SEVEN
    } else if connected {
        STATUS_OK
    } else if hovered {
        ACCENT_CYAN
    } else {
        TEXT_PRIMARY
    };
    draw_arc(p, glyph_center, 18.0, -PI * 0.28, PI * 1.28, 28, Stroke::new(3.2_f32, glyph_color));
    p.line_segment(
        [Pos2::new(glyph_center.x, glyph_center.y - 23.0), Pos2::new(glyph_center.x, glyph_center.y - 4.0)],
        Stroke::new(3.2_f32, glyph_color),
    );

    let sub = if busy {
        "СТАРТ…"
    } else if connected {
        "ОТКЛЮЧИТЬ"
    } else {
        "ПОДКЛЮЧИТЬ"
    };
    p.text(
        Pos2::new(c.x, c.y + 28.0),
        Align2::CENTER_CENTER,
        sub,
        FontId::new(11.5, FontFamily::Name(FAMILY_BOLD.into())),
        glyph_color,
    );

    response
}

/// Visual 6 (VPN) ↔ 7 (RU Direct) balance gauge backed by live session counters.
pub fn balance_meter(ui: &mut Ui, proxy_hits: u64, bypass_hits: u64, smart_ru_on: bool) {
    let total = proxy_hits.saturating_add(bypass_hits);
    let ratio = if total == 0 {
        if smart_ru_on { 0.5 } else { 0.15 }
    } else {
        (bypass_hits as f32 / total as f32).clamp(0.12, 0.88)
    };

    ui.horizontal(|ui| {
        ui.label(bold_text("6", 14.0, ACCENT_SIX));
        ui.label(semi_text(format!("VPN  ({proxy_hits})"), 12.5, TEXT_SECONDARY));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(semi_text(format!("Обход РФ  ({bypass_hits})"), 12.5, TEXT_SECONDARY));
            ui.label(bold_text("7", 14.0, ACCENT_SEVEN));
        });
    });

    let desired = Vec2::new(ui.available_width(), 12.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter();
    let mid_y = rect.center().y;
    let rail = Rect::from_min_max(Pos2::new(rect.left(), mid_y - 3.0), Pos2::new(rect.right(), mid_y + 3.0));
    p.rect_filled(rail, Rounding::same(3.0), BG_INPUT);

    let split_x = egui::lerp(rect.left()..=rect.right(), ratio);
    let left_seg = Rect::from_min_max(rail.min, Pos2::new(split_x, rail.max.y));
    let right_seg = Rect::from_min_max(Pos2::new(split_x, rail.min.y), rail.max);
    p.rect_filled(left_seg, Rounding::same(3.0), ACCENT_SIX);
    p.rect_filled(right_seg, Rounding::same(3.0), if smart_ru_on { ACCENT_SEVEN } else { BORDER_STRONG });
    p.circle_filled(Pos2::new(split_x, mid_y), 6.0, ACCENT_CYAN);
    p.circle_stroke(Pos2::new(split_x, mid_y), 6.0, Stroke::new(1.5_f32, BG_SURFACE));
}

/// Live dual-series throughput chart (`rx` cyan, `tx` amber) in SensorPanel style.
pub fn throughput_chart(ui: &mut Ui, rx_history: &[u64], tx_history: &[u64]) {
    let desired = Vec2::new(ui.available_width(), 132.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter();

    p.rect_filled(rect, Rounding::same(10.0), BG_INPUT);
    p.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    let inner = rect.shrink2(Vec2::new(12.0, 14.0));
    for frac in [0.0_f32, 0.33, 0.66, 1.0] {
        let y = egui::lerp(inner.top()..=inner.bottom(), frac);
        p.line_segment(
            [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
            Stroke::new(1.0_f32, Color32::from_rgb(0x18, 0x1E, 0x2B)),
        );
    }

    let max_val = rx_history
        .iter()
        .chain(tx_history.iter())
        .copied()
        .max()
        .unwrap_or(1024)
        .max(1024) as f32;

    draw_series(p, inner, tx_history, max_val, ACCENT_SEVEN, Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 28));
    draw_series(p, inner, rx_history, max_val, ACCENT_CYAN, Color32::from_rgba_unmultiplied(0x22, 0xD3, 0xEE, 36));
}

fn draw_series(
    painter: &egui::Painter,
    rect: Rect,
    data: &[u64],
    max_val: f32,
    line_color: Color32,
    fill_color: Color32,
) {
    if data.len() < 2 {
        return;
    }
    let step_x = rect.width() / (data.len() - 1) as f32;
    let pts: Vec<Pos2> = data
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.left() + i as f32 * step_x;
            let norm = (*v as f32 / max_val).clamp(0.0, 1.0);
            let y = rect.bottom() - norm * rect.height();
            Pos2::new(x, y)
        })
        .collect();

    let mut mesh = egui::Mesh::default();
    for i in 0..(pts.len() - 1) {
        let a = pts[i];
        let b = pts[i + 1];
        let base_a = Pos2::new(a.x, rect.bottom());
        let base_b = Pos2::new(b.x, rect.bottom());
        let idx = mesh.vertices.len() as u32;
        mesh.colored_vertex(a, fill_color);
        mesh.colored_vertex(b, fill_color);
        mesh.colored_vertex(base_b, Color32::TRANSPARENT);
        mesh.colored_vertex(base_a, Color32::TRANSPARENT);
        mesh.add_triangle(idx, idx + 1, idx + 2);
        mesh.add_triangle(idx, idx + 2, idx + 3);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, line_color)));
}

/// Compact pill badge used for protocol tags and counters.
pub fn pill_badge(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(mono_bold_text(text, 10.5, fg));
        });
}

/// Standard SensorPanel surface card (clean single 1px border, 14px radius, generous padding).
pub fn surface_card() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::same(18.0))
}

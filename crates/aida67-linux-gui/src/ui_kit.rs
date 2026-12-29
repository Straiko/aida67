//! Classic monochrome Comet-inspired design system & Painter widgets for AIDA67 Linux GUI.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Response, RichText, Rounding, Sense, Stroke, Ui, Vec2,
};

const FONT_INTER_REG: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const FONT_INTER_MED: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
const FONT_INTER_SEMI: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const FONT_INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");
const FONT_MONO_REG: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono.ttf");
const FONT_MONO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf");

// Strict monochrome palette (classic black & white editorial minimalism).
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x09, 0x09, 0x0B);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x14, 0x14, 0x17);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x21);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x23, 0x23, 0x29);
pub const BG_INPUT: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0E);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x24, 0x24, 0x29);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x42);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFA);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x63, 0x63, 0x6E);
pub const INVERT_BG: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFA);
pub const INVERT_FG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0B);

pub const FAMILY_MED: &str = "inter_med";
pub const FAMILY_SEMI: &str = "inter_semi";
pub const FAMILY_BOLD: &str = "inter_bold";
pub const FAMILY_MONO_BOLD: &str = "jb_mono_bold";

/// Loads static Inter + JetBrains Mono fonts with full Cyrillic coverage.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("inter_reg".to_string(), FontData::from_static(FONT_INTER_REG));
    fonts.font_data.insert("inter_med".to_string(), FontData::from_static(FONT_INTER_MED));
    fonts.font_data.insert("inter_semi".to_string(), FontData::from_static(FONT_INTER_SEMI));
    fonts.font_data.insert("inter_bold".to_string(), FontData::from_static(FONT_INTER_BOLD));
    fonts.font_data.insert("jb_mono".to_string(), FontData::from_static(FONT_MONO_REG));
    fonts.font_data.insert("jb_mono_bold".to_string(), FontData::from_static(FONT_MONO_BOLD));

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "inter_reg".to_string());
        prop.insert(1, "jb_mono".to_string());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, "jb_mono".to_string());
    }
    fonts.families.insert(FontFamily::Name(FAMILY_MED.into()), vec!["inter_med".to_string(), "jb_mono".to_string()]);
    fonts.families.insert(FontFamily::Name(FAMILY_SEMI.into()), vec!["inter_semi".to_string(), "jb_mono".to_string()]);
    fonts.families.insert(FontFamily::Name(FAMILY_BOLD.into()), vec!["inter_bold".to_string(), "jb_mono_bold".to_string()]);
    fonts.families.insert(FontFamily::Name(FAMILY_MONO_BOLD.into()), vec!["jb_mono_bold".to_string()]);
    ctx.set_fonts(fonts);
}

/// Applies strict monochrome visuals and clean spacing defaults.
pub fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_CANVAS;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, 45);
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.rounding = Rounding::same(8.0);
    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);
    visuals.widgets.active.bg_fill = INVERT_BG;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, INVERT_FG);
    visuals.widgets.active.rounding = Rounding::same(8.0);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.scroll.floating = true;
    ctx.set_style(style);
}

pub fn bold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name(FAMILY_BOLD.into()))).color(color)
}

pub fn semi_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name(FAMILY_SEMI.into()))).color(color)
}

pub fn med_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name(FAMILY_MED.into()))).color(color)
}

pub fn body_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Proportional)).color(color)
}

pub fn mono_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Monospace)).color(color)
}

pub fn mono_bold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name(FAMILY_MONO_BOLD.into()))).color(color)
}

/// Thin monochrome geometric icons (uniform 1.45px stroke).
#[derive(Clone, Copy)]
pub enum IconKind {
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
    Back,
    Globe,
}

pub fn draw_icon(painter: &egui::Painter, rect: Rect, kind: IconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let stroke = Stroke::new(1.45_f32, color);

    match kind {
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
        }
        IconKind::Logs => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 2.0, r * 1.7));
            painter.rect_stroke(box_r, Rounding::same(2.0), stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.55, c.y - r * 0.28), Pos2::new(c.x - r * 0.16, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.16, c.y), Pos2::new(c.x - r * 0.55, c.y + r * 0.28)], stroke);
            painter.line_segment([Pos2::new(c.x + r * 0.08, c.y + r * 0.28), Pos2::new(c.x + r * 0.52, c.y + r * 0.28)], stroke);
        }
        IconKind::Share => {
            let p1 = Pos2::new(c.x - r * 0.58, c.y);
            let p2 = Pos2::new(c.x + r * 0.52, c.y - r * 0.58);
            let p3 = Pos2::new(c.x + r * 0.52, c.y + r * 0.58);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p1, p3], stroke);
            for p in [p1, p2, p3] {
                painter.circle_filled(p, 2.0_f32, color);
            }
        }
        IconKind::Paste => {
            let board = Rect::from_center_size(Pos2::new(c.x, c.y + r * 0.12), Vec2::new(r * 1.5, r * 1.7));
            painter.rect_stroke(board, Rounding::same(2.0), stroke);
            let clip = Rect::from_center_size(Pos2::new(c.x, board.top()), Vec2::new(r * 0.7, r * 0.38));
            painter.rect_filled(clip, Rounding::same(1.5), color);
        }
        IconKind::Plus => {
            painter.line_segment([Pos2::new(c.x - r * 0.72, c.y), Pos2::new(c.x + r * 0.72, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.72), Pos2::new(c.x, c.y + r * 0.72)], stroke);
        }
        IconKind::Refresh => {
            draw_arc(painter, c, r * 0.82, -PI * 0.75, PI * 1.05, 18, stroke);
            let tip = Pos2::new(c.x + r * 0.6, c.y - r * 0.56);
            painter.line_segment([tip, Pos2::new(tip.x, tip.y + r * 0.42)], stroke);
            painter.line_segment([tip, Pos2::new(tip.x - r * 0.42, tip.y)], stroke);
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
            painter.line_segment([Pos2::new(c.x - r * 0.75, c.y - r * 0.52), Pos2::new(c.x + r * 0.75, c.y - r * 0.52)], stroke);
            let body = Rect::from_min_max(Pos2::new(c.x - r * 0.52, c.y - r * 0.52), Pos2::new(c.x + r * 0.52, c.y + r * 0.8));
            painter.rect_stroke(body, Rounding::same(2.0), stroke);
        }
        IconKind::Search => {
            let lens = Pos2::new(c.x - r * 0.15, c.y - r * 0.15);
            painter.circle_stroke(lens, r * 0.6, stroke);
            painter.line_segment([Pos2::new(lens.x + r * 0.42, lens.y + r * 0.42), Pos2::new(c.x + r * 0.8, c.y + r * 0.8)], stroke);
        }
        IconKind::Copy => {
            let back = Rect::from_center_size(Pos2::new(c.x - r * 0.2, c.y - r * 0.2), Vec2::new(r * 1.15, r * 1.3));
            let front = Rect::from_center_size(Pos2::new(c.x + r * 0.24, c.y + r * 0.24), Vec2::new(r * 1.15, r * 1.3));
            painter.rect_stroke(back, Rounding::same(2.0), stroke);
            painter.rect_filled(front, Rounding::same(2.0), BG_SURFACE);
            painter.rect_stroke(front, Rounding::same(2.0), stroke);
        }
        IconKind::Back => {
            painter.line_segment([Pos2::new(c.x + r * 0.72, c.y), Pos2::new(c.x - r * 0.65, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y), Pos2::new(c.x - r * 0.12, c.y - r * 0.56)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y), Pos2::new(c.x - r * 0.12, c.y + r * 0.56)], stroke);
        }
        IconKind::Globe => {
            painter.circle_stroke(c, r * 0.88, stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.88, c.y), Pos2::new(c.x + r * 0.88, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.88), Pos2::new(c.x, c.y + r * 0.88)], stroke);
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
    /// Solid crisp white button with black ink.
    Primary,
    /// Matte surface button with subtle border.
    Secondary,
    /// Borderless quiet action.
    Subtle,
    /// Minimal outlined button for destructive actions.
    Danger,
}

pub fn styled_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<IconKind>,
    kind: BtnKind,
    min_size: Vec2,
    enabled: bool,
) -> Response {
    let font = FontId::new(13.0, FontFamily::Name(FAMILY_MED.into()));
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), TEXT_PRIMARY);
    let icon_space = if icon.is_some() { 20.0 } else { 0.0 };
    let desired = Vec2::new(
        (galley.size().x + icon_space + 26.0).max(min_size.x),
        36.0_f32.max(min_size.y),
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = enabled && response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (bg, border, fg) = match (kind, enabled, hovered) {
        (BtnKind::Primary, false, _) => (BG_ELEVATED, BORDER_SUBTLE, TEXT_MUTED),
        (BtnKind::Primary, true, true) => (Color32::from_rgb(0xE4, 0xE4, 0xE7), Color32::from_rgb(0xE4, 0xE4, 0xE7), INVERT_FG),
        (BtnKind::Primary, true, false) => (INVERT_BG, INVERT_BG, INVERT_FG),
        (BtnKind::Secondary, false, _) => (BG_SURFACE, BORDER_SUBTLE, TEXT_MUTED),
        (BtnKind::Secondary, true, true) => (BG_HOVER, BORDER_STRONG, TEXT_PRIMARY),
        (BtnKind::Secondary, true, false) => (BG_SURFACE, BORDER_SUBTLE, TEXT_PRIMARY),
        (BtnKind::Subtle, true, true) => (BG_ELEVATED, Color32::TRANSPARENT, TEXT_PRIMARY),
        (BtnKind::Subtle, _, _) => (Color32::TRANSPARENT, Color32::TRANSPARENT, TEXT_SECONDARY),
        (BtnKind::Danger, true, true) => (BG_ELEVATED, TEXT_PRIMARY, TEXT_PRIMARY),
        (BtnKind::Danger, _, _) => (BG_SURFACE, BORDER_SUBTLE, TEXT_SECONDARY),
    };

    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(9.0), bg);
    if border != Color32::TRANSPARENT {
        p.rect_stroke(rect, Rounding::same(9.0), Stroke::new(1.0_f32, border));
    }

    let total_w = galley.size().x + icon_space;
    let start_x = rect.center().x - total_w / 2.0;
    if let Some(ik) = icon {
        let icon_rect = Rect::from_center_size(Pos2::new(start_x + 7.0, rect.center().y), Vec2::splat(15.0));
        draw_icon(p, icon_rect, ik, fg);
    }
    p.text(Pos2::new(start_x + icon_space, rect.center().y), Align2::LEFT_CENTER, label, font, fg);
    response
}

/// Strict monochrome pill toggle (`#FAFAFA` track with black knob when ON).
pub fn toggle_switch(ui: &mut Ui, value: &mut bool) -> Response {
    let desired = Vec2::new(42.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let anim = ui.ctx().animate_bool(response.id, *value);
    let p = ui.painter();
    let track = if *value { INVERT_BG } else { BG_ELEVATED };
    let knob = if *value { INVERT_FG } else { TEXT_SECONDARY };
    p.rect_filled(rect, Rounding::same(11.0), track);
    if !*value {
        p.rect_stroke(rect, Rounding::same(11.0), Stroke::new(1.0_f32, BORDER_STRONG));
    }
    let knob_x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), anim);
    p.circle_filled(Pos2::new(knob_x, rect.center().y), 7.5, knob);
    response
}

/// Draws a crisp monochrome rotating mini-spinner at `center` for inline row ping loading states.
pub fn draw_ping_spinner(painter: &egui::Painter, center: Pos2, radius: f32, time: f32, phase: f32) {
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.25_f32, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, 38)),
    );
    let start = time * 4.6 + phase;
    draw_arc(
        painter,
        center,
        radius,
        start,
        start + PI * 0.85,
        14,
        Stroke::new(1.55_f32, TEXT_PRIMARY),
    );
}

/// Helper computing a point on a tilted ellipse around `center`.
fn ellipse_point(center: Pos2, rx: f32, ry: f32, rot: f32, angle: f32) -> Pos2 {
    let x = angle.cos() * rx;
    let y = angle.sin() * ry;
    let (sr, cr) = rot.sin_cos();
    Pos2::new(center.x + x * cr - y * sr, center.y + x * sr + y * cr)
}

/// Draws a graduated-opacity Comet trail + bright head particle orbiting along an ellipse.
fn draw_orbit_comet(
    painter: &egui::Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    rot: f32,
    head_angle: f32,
    direction: f32,
    max_alpha: u8,
) {
    let tail_segments = 16usize;
    let tail_span = 0.95_f32;
    for i in 0..tail_segments {
        let t0 = i as f32 / tail_segments as f32;
        let t1 = (i + 1) as f32 / tail_segments as f32;
        let a0 = head_angle - direction * tail_span * (1.0 - t0);
        let a1 = head_angle - direction * tail_span * (1.0 - t1);
        let p0 = ellipse_point(center, rx, ry, rot, a0);
        let p1 = ellipse_point(center, rx, ry, rot, a1);
        let alpha = ((t1 * t1) * f32::from(max_alpha)) as u8;
        let width = 0.8_f32 + t1 * 1.1_f32;
        painter.line_segment(
            [p0, p1],
            Stroke::new(width, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, alpha)),
        );
    }
    let head = ellipse_point(center, rx, ry, rot, head_angle);
    painter.circle_filled(
        head,
        3.6_f32,
        Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, max_alpha / 4),
    );
    painter.circle_filled(
        head,
        1.9_f32,
        Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, max_alpha),
    );
}

/// Comet-inspired animated orbital monochrome power button with generous outer padding
/// so rotating orbits never touch the column border or clip on narrow tiles.
pub fn comet_power_button(ui: &mut Ui, connected: bool, busy: bool, anim_time: f32) -> Response {
    let base_w = 384.0_f32;
    let base_h = 206.0_f32;
    let scale = (ui.available_width().min(base_w) / base_w).clamp(0.65, 1.0);
    let stage = Vec2::new(base_w * scale, base_h * scale);
    let (stage_rect, _) = ui.allocate_exact_size(stage, Sense::hover());
    // Snap center to whole logical pixels to minimize sub-pixel AA seams on OpenGL drivers.
    let center = Pos2::new(stage_rect.center().x.round(), stage_rect.center().y.round());
    let p = ui.painter();
    let t = anim_time;

    let speed = if busy {
        2.35_f32
    } else if connected {
        1.05_f32
    } else {
        0.52_f32
    };

    // Orbit A: gently precessing tilted ellipse with generous margin inside stage_rect.
    // Drawn with open wrapped `Shape::line` to avoid `closed_line` join artifacts on egui_glow.
    let rot_a = -0.21_f32 + 0.13_f32 * (t * 0.48 * speed).sin();
    let rx_a = 140.0_f32 * scale;
    let ry_a = 49.0_f32 * scale;
    let orbit_a: Vec<Pos2> = (0..=72)
        .map(|i| ellipse_point(center, rx_a, ry_a, rot_a, i as f32 / 72.0 * TAU))
        .collect();
    let base_alpha_a = if connected { 36 } else { 24 };
    p.add(egui::Shape::line(
        orbit_a,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, base_alpha_a)),
    ));
    draw_orbit_comet(
        p,
        center,
        rx_a,
        ry_a,
        rot_a,
        t * 0.95 * speed,
        1.0,
        if connected || busy { 215 } else { 145 },
    );

    // Orbit B: counter-precessing ellipse with counter-rotating Comet streak.
    let rot_b = 0.31_f32 - 0.13_f32 * (t * 0.39 * speed).cos();
    let rx_b = 114.0_f32 * scale;
    let ry_b = 67.0_f32 * scale;
    let orbit_b: Vec<Pos2> = (0..=72)
        .map(|i| ellipse_point(center, rx_b, ry_b, rot_b, i as f32 / 72.0 * TAU))
        .collect();
    let base_alpha_b = if connected { 26 } else { 16 };
    p.add(egui::Shape::line(
        orbit_b,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, base_alpha_b)),
    ));
    draw_orbit_comet(
        p,
        center,
        rx_b,
        ry_b,
        rot_b,
        -t * 0.72 * speed + 2.1,
        -1.0,
        if connected || busy { 175 } else { 110 },
    );

    // Inner full-360 rotating segmented orbital ring hugging the power button.
    let ring_r = 77.5_f32 * scale;
    let ring_rot = t * 0.65 * speed;
    let ring_alpha = if connected { 110 } else if busy { 160 } else { 52 };
    for k in 0..3 {
        let base = ring_rot + (k as f32) * (TAU / 3.0);
        draw_arc(
            p,
            center,
            ring_r,
            base,
            base + PI * 0.42,
            18,
            Stroke::new(1.15_f32, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, ring_alpha)),
        );
    }

    // Clickable circular button.
    let btn_rect = Rect::from_center_size(center, Vec2::splat(140.0 * scale));
    let response = ui.interact(btn_rect, ui.id().with("comet_power"), Sense::click());
    let hovered = !busy && response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let radius = 66.0 * scale;
    if connected {
        p.circle_filled(center, radius, INVERT_BG);
    } else {
        let fill = if hovered { BG_ELEVATED } else { BG_SURFACE };
        let stroke_col = if busy || hovered { TEXT_PRIMARY } else { BORDER_STRONG };
        p.circle_filled(center, radius, fill);
        p.circle_stroke(center, radius, Stroke::new(if hovered { 1.6_f32 } else { 1.2_f32 }, stroke_col));
    }

    if busy {
        draw_arc(
            p,
            center,
            73.5 * scale,
            t * 3.4,
            t * 3.4 + PI * 0.72,
            28,
            Stroke::new(1.8_f32, TEXT_PRIMARY),
        );
    }

    let fg = if connected { INVERT_FG } else { TEXT_PRIMARY };
    let gc = Pos2::new(center.x, center.y - 10.0 * scale);
    draw_arc(p, gc, 15.5 * scale, -PI * 0.28, PI * 1.28, 28, Stroke::new(2.3_f32 * scale.max(0.82), fg));
    p.line_segment(
        [Pos2::new(gc.x, gc.y - 18.5 * scale), Pos2::new(gc.x, gc.y - 3.0 * scale)],
        Stroke::new(2.3_f32 * scale.max(0.82), fg),
    );

    let label = if busy {
        "Подключение…"
    } else if connected {
        "Отключить"
    } else {
        "Подключить"
    };
    p.text(
        Pos2::new(center.x, center.y + 23.5 * scale),
        Align2::CENTER_CENTER,
        label,
        FontId::new((12.0 * scale).max(10.5), FontFamily::Name(FAMILY_SEMI.into())),
        fg,
    );
    response
}

/// Fixed-width single-row segmented control (never wraps across lines).
pub fn segmented_control(ui: &mut Ui, options: &[&str], active_idx: usize, total_w: f32) -> Option<usize> {
    let height = 36.0_f32;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(outer, Rounding::same(10.0), BG_SURFACE);
    p.rect_stroke(outer, Rounding::same(10.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    let seg_w = (total_w - 6.0) / options.len() as f32;
    let mut clicked = None;
    for (i, label) in options.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(outer.left() + 3.0 + i as f32 * seg_w, outer.top() + 3.0),
            Vec2::new(seg_w, height - 6.0),
        );
        let resp = ui.interact(seg_rect, ui.id().with(("seg", i)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let is_active = i == active_idx;
        if is_active {
            p.rect_filled(seg_rect, Rounding::same(7.0), INVERT_BG);
        } else if resp.hovered() {
            p.rect_filled(seg_rect, Rounding::same(7.0), BG_ELEVATED);
        }
        let fg = if is_active { INVERT_FG } else if resp.hovered() { TEXT_PRIMARY } else { TEXT_SECONDARY };
        p.text(
            seg_rect.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::new(12.5, FontFamily::Name(if is_active { FAMILY_SEMI } else { FAMILY_MED }.into())),
            fg,
        );
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

pub fn pill_badge(ui: &mut Ui, text: &str, inverted: bool) {
    let (bg, border, fg) = if inverted {
        (INVERT_BG, INVERT_BG, INVERT_FG)
    } else {
        (BG_ELEVATED, BORDER_SUBTLE, TEXT_SECONDARY)
    };
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 2.5))
        .show(ui, |ui| {
            ui.label(mono_bold_text(text, 10.5, fg));
        });
}

pub fn surface_card() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(12.0))
        .inner_margin(egui::Margin::same(18.0))
}

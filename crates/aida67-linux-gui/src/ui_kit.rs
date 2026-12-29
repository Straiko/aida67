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
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0F);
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
    Start,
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

pub fn draw_icon(painter: &egui::Painter, rect: Rect, kind: IconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let stroke = Stroke::new(1.45_f32, color);

    match kind {
        IconKind::Start => {
            painter.circle_stroke(c, r, stroke);
            painter.circle_filled(c, 1.9_f32, color);
        }
        IconKind::Servers => {
            for dy in [-r * 0.56, r * 0.56] {
                let row = Rect::from_center_size(Pos2::new(c.x, c.y + dy), Vec2::new(r * 2.0, r * 0.72));
                painter.rect_stroke(row, Rounding::same(2.0), stroke);
                painter.circle_filled(Pos2::new(row.left() + 4.5, row.center().y), 1.3_f32, color);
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

pub fn nav_item(ui: &mut Ui, label: &str, icon: IconKind, selected: bool) -> Response {
    let desired = Vec2::new(ui.available_width(), 40.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if selected {
        BG_ELEVATED
    } else if response.hovered() {
        BG_SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let fg = if selected || response.hovered() { TEXT_PRIMARY } else { TEXT_SECONDARY };
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(9.0), bg);
    if selected {
        p.rect_stroke(rect, Rounding::same(9.0), Stroke::new(1.0_f32, BORDER_STRONG));
    }
    let ir = Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0));
    draw_icon(p, ir, icon, fg);
    p.text(
        Pos2::new(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.5, FontFamily::Name(if selected { FAMILY_SEMI } else { FAMILY_MED }.into())),
        fg,
    );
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

/// Comet-inspired orbital monochrome power button centered on its open stage.
pub fn comet_power_button(ui: &mut Ui, connected: bool, busy: bool) -> Response {
    let stage = Vec2::new(420.0, 210.0);
    let (stage_rect, _) = ui.allocate_exact_size(stage, Sense::hover());
    let center = stage_rect.center();
    let p = ui.painter();

    // Subtle thin parabolic orbital arcs (signature Comet presentation motif).
    let orbit_a: Vec<Pos2> = (0..=64)
        .map(|i| {
            let t = i as f32 / 64.0 * TAU;
            let x = t.cos() * 192.0;
            let y = t.sin() * 64.0;
            let rot = -0.22_f32;
            Pos2::new(center.x + x * rot.cos() - y * rot.sin(), center.y + x * rot.sin() + y * rot.cos())
        })
        .collect();
    p.add(egui::Shape::closed_line(orbit_a, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, 24))));

    let orbit_b: Vec<Pos2> = (0..=64)
        .map(|i| {
            let t = i as f32 / 64.0 * TAU;
            let x = t.cos() * 148.0;
            let y = t.sin() * 92.0;
            let rot = 0.34_f32;
            Pos2::new(center.x + x * rot.cos() - y * rot.sin(), center.y + x * rot.sin() + y * rot.cos())
        })
        .collect();
    p.add(egui::Shape::closed_line(orbit_b, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, 14))));

    // Clickable circular button (156px diameter).
    let btn_rect = Rect::from_center_size(center, Vec2::splat(156.0));
    let response = ui.interact(btn_rect, ui.id().with("comet_power"), Sense::click());
    let hovered = !busy && response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let radius = 74.0;
    if connected {
        // High-contrast inverted white disk when connected.
        p.circle_stroke(center, 83.0, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, 90)));
        p.circle_filled(center, radius, INVERT_BG);
    } else {
        let fill = if hovered { BG_ELEVATED } else { BG_SURFACE };
        let stroke_col = if busy || hovered { TEXT_PRIMARY } else { BORDER_STRONG };
        p.circle_filled(center, radius, fill);
        p.circle_stroke(center, radius, Stroke::new(if hovered { 1.6_f32 } else { 1.2_f32 }, stroke_col));
    }

    if busy {
        let t = ui.input(|i| i.time) as f32;
        draw_arc(p, center, 83.0, t * 3.0, t * 3.0 + PI * 0.65, 32, Stroke::new(1.6_f32, TEXT_PRIMARY));
    }

    let fg = if connected { INVERT_FG } else { TEXT_PRIMARY };
    let gc = Pos2::new(center.x, center.y - 10.0);
    draw_arc(p, gc, 17.0, -PI * 0.28, PI * 1.28, 28, Stroke::new(2.4_f32, fg));
    p.line_segment([Pos2::new(gc.x, gc.y - 21.0), Pos2::new(gc.x, gc.y - 3.0)], Stroke::new(2.4_f32, fg));

    let label = if busy {
        "Подключение…"
    } else if connected {
        "Отключить"
    } else {
        "Подключить"
    };
    p.text(
        Pos2::new(center.x, center.y + 27.0),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12.5, FontFamily::Name(FAMILY_SEMI.into())),
        fg,
    );
    response
}

/// Fixed-width single-row segmented control (never wraps across lines).
pub fn segmented_control(ui: &mut Ui, options: &[&str], active_idx: usize) -> Option<usize> {
    let total_w = 408.0_f32;
    let height = 38.0_f32;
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

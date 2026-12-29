//! Vector-painted colored circular country flags for AIDA67 Linux GUI.
//!
//! Uses exact arc-bounded convex polygons so every horizontal/vertical stripe and canton
//! clips cleanly inside the circle with anti-aliased edges and zero bitmap artifacts.

use std::f32::consts::{PI, TAU};

use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Pos2, Shape, Stroke};

use crate::ui_kit::{BG_ELEVATED, FAMILY_BOLD, TEXT_PRIMARY};

const RIM_STROKE_COLOR: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 44);

/// Draws a crisp colored circular flag (or route badge for `AUTO`/`LTE`) centered at `center`.
pub fn draw_country_flag(painter: &egui::Painter, center: Pos2, radius: f32, code: &str) {
    let upper = code.trim().to_ascii_uppercase();
    match upper.as_str() {
        "PL" => {
            circle_hband(painter, center, radius, -1.0, 0.0, Color32::from_rgb(0xFA, 0xFA, 0xFA));
            circle_hband(painter, center, radius, 0.0, 1.0, Color32::from_rgb(0xDC, 0x14, 0x3C));
        }
        "NL" => {
            h_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0xAE, 0x1C, 0x28),
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
                Color32::from_rgb(0x21, 0x46, 0x8B),
            );
        }
        "DE" => {
            h_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0x14, 0x14, 0x16),
                Color32::from_rgb(0xDD, 0x00, 0x00),
                Color32::from_rgb(0xFF, 0xCE, 0x00),
            );
        }
        "RU" => {
            h_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
                Color32::from_rgb(0x00, 0x39, 0xA6),
                Color32::from_rgb(0xD5, 0x2B, 0x1E),
            );
        }
        "RO" => {
            v_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0x00, 0x2B, 0x7F),
                Color32::from_rgb(0xFC, 0xD1, 0x16),
                Color32::from_rgb(0xCE, 0x11, 0x26),
            );
        }
        "MD" => {
            v_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0x00, 0x46, 0xAE),
                Color32::from_rgb(0xFF, 0xD2, 0x00),
                Color32::from_rgb(0xCC, 0x09, 0x2F),
            );
            // Emblem crest in the center stripe.
            let e = radius * 0.24;
            let pts = vec![
                Pos2::new(center.x, center.y - e),
                Pos2::new(center.x + e * 0.72, center.y),
                Pos2::new(center.x, center.y + e),
                Pos2::new(center.x - e * 0.72, center.y),
            ];
            painter.add(Shape::convex_polygon(pts, Color32::from_rgb(0x8C, 0x52, 0x20), Stroke::NONE));
        }
        "FI" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0xFA, 0xFA, 0xFA));
            let blue = Color32::from_rgb(0x00, 0x35, 0x80);
            circle_hband(painter, center, radius, -0.18, 0.18, blue);
            circle_vband(painter, center, radius, -0.42, -0.06, blue);
        }
        "SE" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0x00, 0x6A, 0xA7));
            let yellow = Color32::from_rgb(0xFE, 0xCC, 0x00);
            circle_hband(painter, center, radius, -0.16, 0.16, yellow);
            circle_vband(painter, center, radius, -0.40, -0.08, yellow);
        }
        "JP" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0xFA, 0xFA, 0xFA));
            painter.circle_filled(center, radius * 0.44, Color32::from_rgb(0xBC, 0x00, 0x2D));
        }
        "US" => {
            let red = Color32::from_rgb(0xB2, 0x22, 0x34);
            let white = Color32::from_rgb(0xFA, 0xFA, 0xFA);
            let stripes = 9;
            for i in 0..stripes {
                let y0 = -1.0 + 2.0 * (i as f32 / stripes as f32);
                let y1 = -1.0 + 2.0 * ((i + 1) as f32 / stripes as f32);
                circle_hband(painter, center, radius, y0, y1, if i % 2 == 0 { red } else { white });
            }
            circle_quadrant_tl(painter, center, radius, 0.08, 0.06, Color32::from_rgb(0x3C, 0x3B, 0x6E));
            for row in 0..3 {
                for col in 0..3 {
                    let sx = center.x - radius * (0.58 - col as f32 * 0.22);
                    let sy = center.y - radius * (0.52 - row as f32 * 0.22);
                    if (sx - center.x).hypot(sy - center.y) < radius * 0.86 {
                        painter.circle_filled(Pos2::new(sx, sy), (radius * 0.065).max(1.0), white);
                    }
                }
            }
        }
        "AE" => {
            h_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0x00, 0x73, 0x2F),
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
                Color32::from_rgb(0x14, 0x14, 0x16),
            );
            circle_vband(painter, center, radius, -1.0, -0.36, Color32::from_rgb(0xD9, 0x1C, 0x24));
        }
        "KZ" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0x00, 0xAF, 0xCA));
            let gold = Color32::from_rgb(0xFE, 0xC5, 0x0C);
            let sun_c = Pos2::new(center.x, center.y - radius * 0.06);
            painter.circle_filled(sun_c, radius * 0.26, gold);
            // Stylized steppe eagle wings underneath sun.
            let wing = vec![
                Pos2::new(center.x - radius * 0.42, center.y + radius * 0.28),
                Pos2::new(center.x, center.y + radius * 0.40),
                Pos2::new(center.x + radius * 0.42, center.y + radius * 0.28),
            ];
            painter.add(Shape::line(wing, Stroke::new((radius * 0.11).max(1.4), gold)));
        }
        "TR" => {
            let red = Color32::from_rgb(0xE3, 0x0A, 0x17);
            let white = Color32::from_rgb(0xFA, 0xFA, 0xFA);
            painter.circle_filled(center, radius, red);
            painter.circle_filled(Pos2::new(center.x - radius * 0.14, center.y), radius * 0.36, white);
            painter.circle_filled(Pos2::new(center.x - radius * 0.04, center.y), radius * 0.29, red);
            draw_star(painter, Pos2::new(center.x + radius * 0.30, center.y), radius * 0.18, white);
        }
        "AR" => {
            h_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0x74, 0xAC, 0xDF),
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
                Color32::from_rgb(0x74, 0xAC, 0xDF),
            );
            painter.circle_filled(center, radius * 0.20, Color32::from_rgb(0xF6, 0xB4, 0x0E));
        }
        "EU" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0x00, 0x33, 0x99));
            let gold = Color32::from_rgb(0xFF, 0xCC, 0x00);
            let ring_r = radius * 0.62;
            let dot_r = (radius * 0.085).max(1.2);
            for i in 0..12 {
                let a = (i as f32 / 12.0) * TAU - PI * 0.5;
                let p = Pos2::new(center.x + ring_r * a.cos(), center.y + ring_r * a.sin());
                painter.circle_filled(p, dot_r, gold);
            }
        }
        "UA" => {
            circle_hband(painter, center, radius, -1.0, 0.0, Color32::from_rgb(0x00, 0x57, 0xB7));
            circle_hband(painter, center, radius, 0.0, 1.0, Color32::from_rgb(0xFF, 0xD7, 0x00));
        }
        "FR" => {
            v_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0x00, 0x23, 0x95),
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
                Color32::from_rgb(0xED, 0x29, 0x39),
            );
        }
        "GB" | "UK" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0x01, 0x21, 0x69));
            let white = Color32::from_rgb(0xFA, 0xFA, 0xFA);
            let red = Color32::from_rgb(0xC8, 0x10, 0x2E);
            let d = radius * 0.68;
            painter.line_segment([Pos2::new(center.x - d, center.y - d), Pos2::new(center.x + d, center.y + d)], Stroke::new(radius * 0.24, white));
            painter.line_segment([Pos2::new(center.x + d, center.y - d), Pos2::new(center.x - d, center.y + d)], Stroke::new(radius * 0.24, white));
            painter.line_segment([Pos2::new(center.x - d, center.y - d), Pos2::new(center.x + d, center.y + d)], Stroke::new(radius * 0.11, red));
            painter.line_segment([Pos2::new(center.x + d, center.y - d), Pos2::new(center.x - d, center.y + d)], Stroke::new(radius * 0.11, red));
            circle_hband(painter, center, radius, -0.22, 0.22, white);
            circle_vband(painter, center, radius, -0.22, 0.22, white);
            circle_hband(painter, center, radius, -0.13, 0.13, red);
            circle_vband(painter, center, radius, -0.13, 0.13, red);
        }
        "CH" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0xD5, 0x2B, 0x1E));
            let w = radius * 0.22;
            let l = radius * 0.54;
            painter.rect_filled(
                egui::Rect::from_center_size(center, egui::Vec2::new(l * 2.0, w * 2.0)),
                1.0,
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
            );
            painter.rect_filled(
                egui::Rect::from_center_size(center, egui::Vec2::new(w * 2.0, l * 2.0)),
                1.0,
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
            );
        }
        "SG" => {
            circle_hband(painter, center, radius, -1.0, 0.0, Color32::from_rgb(0xEF, 0x33, 0x40));
            circle_hband(painter, center, radius, 0.0, 1.0, Color32::from_rgb(0xFA, 0xFA, 0xFA));
            painter.circle_filled(Pos2::new(center.x - radius * 0.22, center.y - radius * 0.42), radius * 0.22, Color32::from_rgb(0xFA, 0xFA, 0xFA));
            painter.circle_filled(Pos2::new(center.x - radius * 0.14, center.y - radius * 0.42), radius * 0.18, Color32::from_rgb(0xEF, 0x33, 0x40));
        }
        "CA" => {
            v_tricolor(
                painter,
                center,
                radius,
                Color32::from_rgb(0xD8, 0x06, 0x21),
                Color32::from_rgb(0xFA, 0xFA, 0xFA),
                Color32::from_rgb(0xD8, 0x06, 0x21),
            );
            draw_star(painter, center, radius * 0.26, Color32::from_rgb(0xD8, 0x06, 0x21));
        }
        "AUTO" => {
            painter.circle_filled(center, radius, Color32::from_rgb(0x2B, 0x7A, 0xE8));
            draw_star(painter, center, radius * 0.48, Color32::from_rgb(0xFA, 0xFA, 0xFA));
        }
        "LTE" => {
            // Cellular signal icon for mobile whitelist routes.
            painter.circle_filled(center, radius, Color32::from_rgb(0x24, 0x24, 0x2D));
            let white = Color32::from_rgb(0xFA, 0xFA, 0xFA);
            let bar_w = (radius * 0.16).max(2.0);
            let base_y = center.y + radius * 0.42;
            for i in 0..4 {
                let x = center.x - radius * 0.44 + i as f32 * (bar_w + radius * 0.11);
                let h = radius * (0.24 + i as f32 * 0.20);
                let r = egui::Rect::from_min_max(Pos2::new(x, base_y - h), Pos2::new(x + bar_w, base_y));
                painter.rect_filled(r, 1.0, white);
            }
        }
        _ => {
            painter.circle_filled(center, radius, BG_ELEVATED);
            let short: String = upper.chars().take(3).collect();
            let text = if short.is_empty() { "?" } else { short.as_str() };
            painter.text(
                center,
                Align2::CENTER_CENTER,
                text,
                FontId::new((radius * 0.62).max(9.0), FontFamily::Name(FAMILY_BOLD.into())),
                TEXT_PRIMARY,
            );
        }
    }

    // Crisp outer rim ensures white flag segments never bleed into dark card surfaces.
    painter.circle_stroke(center, radius, Stroke::new(1.0_f32, RIM_STROKE_COLOR));
}

fn h_tricolor(painter: &egui::Painter, c: Pos2, r: f32, top: Color32, mid: Color32, bot: Color32) {
    circle_hband(painter, c, r, -1.0, -1.0 / 3.0, top);
    circle_hband(painter, c, r, -1.0 / 3.0, 1.0 / 3.0, mid);
    circle_hband(painter, c, r, 1.0 / 3.0, 1.0, bot);
}

fn v_tricolor(painter: &egui::Painter, c: Pos2, r: f32, left: Color32, mid: Color32, right: Color32) {
    circle_vband(painter, c, r, -1.0, -1.0 / 3.0, left);
    circle_vband(painter, c, r, -1.0 / 3.0, 1.0 / 3.0, mid);
    circle_vband(painter, c, r, 1.0 / 3.0, 1.0, right);
}

/// Fills a horizontal slice `[y0, y1]` (normalized `-1..=1`) clipped exactly to the circle.
fn circle_hband(painter: &egui::Painter, c: Pos2, r: f32, y0: f32, y1: f32, color: Color32) {
    let y0 = y0.clamp(-1.0, 1.0);
    let y1 = y1.clamp(-1.0, 1.0);
    if y1 <= y0 {
        return;
    }
    let a0 = y0.asin();
    let a1 = y1.asin();
    let steps = 14usize;
    let mut pts = Vec::with_capacity((steps + 1) * 2);
    for i in 0..=steps {
        let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
        pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    for i in (0..=steps).rev() {
        let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
        pts.push(Pos2::new(c.x - r * a.cos(), c.y + r * a.sin()));
    }
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Fills a vertical slice `[x0, x1]` (normalized `-1..=1`) clipped exactly to the circle.
fn circle_vband(painter: &egui::Painter, c: Pos2, r: f32, x0: f32, x1: f32, color: Color32) {
    let x0 = x0.clamp(-1.0, 1.0);
    let x1 = x1.clamp(-1.0, 1.0);
    if x1 <= x0 {
        return;
    }
    let t0 = x0.acos(); // PI at -1, 0 at +1
    let t1 = x1.acos();
    let steps = 14usize;
    let mut pts = Vec::with_capacity((steps + 1) * 2);
    // Top arc left -> right (angle goes PI -> 0, y = -sin)
    for i in 0..=steps {
        let a = t0 + (t1 - t0) * (i as f32 / steps as f32);
        pts.push(Pos2::new(c.x + r * a.cos(), c.y - r * a.sin()));
    }
    // Bottom arc right -> left (y = +sin)
    for i in (0..=steps).rev() {
        let a = t0 + (t1 - t0) * (i as f32 / steps as f32);
        pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Fills top-left canton (`x <= x_max`, `y <= y_max`) clipped exactly to the circle.
fn circle_quadrant_tl(painter: &egui::Painter, c: Pos2, r: f32, x_max: f32, y_max: f32, color: Color32) {
    let x_max = x_max.clamp(-0.99, 0.99);
    let y_max = y_max.clamp(-0.99, 0.99);
    let top_y = -(1.0 - x_max * x_max).sqrt();
    let left_x = -(1.0 - y_max * y_max).sqrt();
    let start_ang = y_max.atan2(left_x); // near PI
    let end_ang = top_y.atan2(x_max); // near -PI/2
    // Normalize sweep clockwise in screen coords (increasing angle from PI to 3*PI/2).
    let a_start = if start_ang < 0.0 { start_ang + TAU } else { start_ang };
    let a_end = if end_ang < 0.0 { end_ang + TAU } else { end_ang };
    let steps = 16usize;
    let mut pts = Vec::with_capacity(steps + 3);
    pts.push(Pos2::new(c.x + r * x_max, c.y + r * y_max));
    for i in 0..=steps {
        let a = a_start + (a_end - a_start) * (i as f32 / steps as f32);
        pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Draws a filled 5-point star centered at `center`.
fn draw_star(painter: &egui::Painter, center: Pos2, outer_r: f32, color: Color32) {
    let inner_r = outer_r * 0.42;
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        let a = -PI * 0.5 + (i as f32) * (PI / 5.0);
        pts.push(Pos2::new(center.x + r * a.cos(), center.y + r * a.sin()));
    }
    // Triangulate from center so egui renders a concave 5-point star crisply.
    for i in 0..10 {
        let p1 = pts[i];
        let p2 = pts[(i + 1) % 10];
        painter.add(Shape::convex_polygon(vec![center, p1, p2], color, Stroke::NONE));
    }
}

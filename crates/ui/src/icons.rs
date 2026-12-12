//! Small line icons drawn with the painter. egui's built-in fonts don't carry symbols such as
//! ⟳ ☰ ▦ ⋯ ✕ ↗ (they render as empty boxes), and vector shapes stay crisp at any DPI.

use egui::{Color32, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Refresh,
    List,
    Grid,
    More,
    Close,
    ArrowUpRight,
}

/// Paints `icon` centred in `rect`, using a box of `size` points.
pub fn paint(ui: &Ui, icon: Icon, rect: Rect, size: f32, color: Color32) {
    let painter = ui.painter();
    let c = rect.center();
    let h = size / 2.0;
    let stroke = Stroke::new(1.6, color);
    match icon {
        Icon::Refresh => {
            // 300° arc with an arrowhead at its end.
            let r = h * 0.8;
            let start = -60f32.to_radians();
            let points: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = start + (i as f32 / 24.0) * 300f32.to_radians();
                    c + vec2(a.cos(), a.sin()) * r
                })
                .collect();
            let end = *points.last().unwrap_or(&c);
            painter.add(egui::Shape::line(points, stroke));
            let tip = 300f32.to_radians() + start;
            let tangent = vec2(-tip.sin(), tip.cos());
            let normal = vec2(tip.cos(), tip.sin());
            let head = h * 0.45;
            painter.line_segment([end, end - tangent * head + normal * head * 0.6], stroke);
            painter.line_segment([end, end - tangent * head - normal * head * 0.6], stroke);
        }
        Icon::List => {
            for dy in [-0.6, 0.0, 0.6] {
                let y = c.y + dy * h;
                painter.line_segment([pos2(c.x - h, y), pos2(c.x + h, y)], stroke);
            }
        }
        Icon::Grid => {
            let s = h * 0.8;
            let gap = h * 0.2;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = c + vec2(dx * gap, dy * gap);
                let other = corner + vec2(dx * s, dy * s);
                painter.rect_filled(Rect::from_two_pos(corner, other), 0.0, color);
            }
        }
        Icon::More => {
            for dx in [-0.6, 0.0, 0.6] {
                painter.circle_filled(c + vec2(dx * h, 0.0), 1.8, color);
            }
        }
        Icon::Close => {
            let d = h * 0.7;
            painter.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
            painter.line_segment([c + vec2(-d, d), c + vec2(d, -d)], stroke);
        }
        Icon::ArrowUpRight => {
            let d = h * 0.6;
            let tip = c + vec2(d, -d);
            painter.line_segment([c + vec2(-d, d), tip], stroke);
            painter.line_segment([tip, tip - vec2(d * 1.2, 0.0)], stroke);
            painter.line_segment([tip, tip + vec2(0.0, d * 1.2)], stroke);
        }
    }
}

/// A square button with an icon. `selected` draws it filled (view toggles); `framed` adds a border.
pub fn button(ui: &mut Ui, icon: Icon, side: f32, selected: bool, framed: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let (fill, fg) = if selected {
        (theme::BUTTON_SOLID, theme::BUTTON_SOLID_TEXT)
    } else if response.hovered() {
        (theme::SURFACE_HOVER, theme::TEXT)
    } else {
        (Color32::TRANSPARENT, theme::TEXT)
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    if framed && !selected {
        ui.painter().rect_stroke(rect, 0.0, theme::border(), egui::StrokeKind::Inside);
    }
    paint(ui, icon, rect, (side * 0.42).max(10.0), fg);
    response
}

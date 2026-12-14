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
    ChevronLeft,
    ChevronRight,
    ArrowUpRight,
    Settings,
    Minimize,
    Maximize,
    /// Two overlapping squares: un-maximize.
    Restore,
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
        Icon::ChevronLeft | Icon::ChevronRight => {
            let d = h * 0.45;
            let dir = if icon == Icon::ChevronLeft { 1.0 } else { -1.0 };
            painter.line_segment([c + vec2(dir * d, -2.0 * d), c + vec2(-dir * d, 0.0)], stroke);
            painter.line_segment([c + vec2(-dir * d, 0.0), c + vec2(dir * d, 2.0 * d)], stroke);
        }
        Icon::Settings => {
            // Gear: a ring with eight teeth and a hub.
            painter.circle_stroke(c, h * 0.55, stroke);
            painter.circle_stroke(c, h * 0.2, stroke);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = vec2(a.cos(), a.sin());
                painter.line_segment([c + dir * h * 0.55, c + dir * h * 0.9], Stroke::new(2.4, color));
            }
        }
        Icon::Minimize => {
            painter.line_segment([c + vec2(-h * 0.5, 0.0), c + vec2(h * 0.5, 0.0)], Stroke::new(1.0, color));
        }
        Icon::Maximize => {
            let r = Rect::from_center_size(c, Vec2::splat(h));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }
        Icon::Restore => {
            let s = h * 0.8;
            let front = Rect::from_min_size(c + vec2(-h * 0.5, -h * 0.3), Vec2::splat(s));
            painter.rect_stroke(front, 0.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
            let back = front.translate(vec2(h * 0.25, -h * 0.25));
            painter.line_segment([back.left_top(), back.right_top()], Stroke::new(1.0, color));
            painter.line_segment([back.right_top(), back.right_bottom()], Stroke::new(1.0, color));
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
    let t = ui.ctx().animate_bool_with_time(response.id.with("hover"), response.hovered(), theme::HOVER_FADE);
    let (fill, fg) = if selected {
        (theme::BUTTON_SOLID, theme::BUTTON_SOLID_TEXT)
    } else {
        (Color32::TRANSPARENT.lerp_to_gamma(theme::SURFACE_HOVER, t), theme::TEXT)
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    if framed && !selected {
        ui.painter().rect_stroke(rect, 0.0, theme::border(), egui::StrokeKind::Inside);
    }
    paint(ui, icon, rect, (side * 0.42).max(10.0), fg);
    response
}

//! Colours and text styles. The only place colour values live (design-system.md → Tokens).

use egui::{Color32, FontFamily, FontId, RichText, Stroke, TextStyle, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x1E, 0x1F, 0x22);
pub const SURFACE: Color32 = Color32::from_rgb(0x25, 0x27, 0x2B);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x2C, 0x2E, 0x33);
pub const BORDER: Color32 = Color32::from_rgb(0x3A, 0x3D, 0x42);
pub const TEXT: Color32 = Color32::from_rgb(0xE8, 0xE9, 0xEB);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x9A, 0x9F, 0xA6);
pub const ACCENT: Color32 = Color32::from_rgb(0x2F, 0x7B, 0xEF);
pub const BANNER_BG: Color32 = Color32::from_rgb(0x1B, 0x2B, 0x45);
pub const BADGE_UPDATE: Color32 = Color32::from_rgb(0xF2, 0xC9, 0x4C);
pub const BADGE_INSTALLED: Color32 = Color32::from_rgb(0xB8, 0xBC, 0xC2);
pub const BUTTON_SOLID: Color32 = Color32::from_rgb(0xE6, 0xE7, 0xE9);
pub const BUTTON_SOLID_TEXT: Color32 = Color32::from_rgb(0x1A, 0x1B, 0x1E);
pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x5B, 0x5B);

pub fn border() -> Stroke {
    Stroke::new(1.0, BORDER)
}

/// Dark visuals with square corners and thin borders.
pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = border();
    visuals.extreme_bg_color = Color32::from_rgb(0x17, 0x18, 0x1A);
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = ACCENT;
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.corner_radius = 0.into();
    }
    visuals.widgets.inactive.bg_stroke = border();
    visuals.widgets.inactive.weak_bg_fill = SURFACE;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.window_corner_radius = 0.into();
    visuals.menu_corner_radius = 0.into();
    // Dark only for now: pin the theme so a light system setting doesn't switch styles.
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals);

    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Button, FontId::new(12.0, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Small, FontId::new(11.0, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Monospace, FontId::new(15.0, FontFamily::Monospace));
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
    });
}

/// Uppercase, letter-spaced label text (buttons, badges, chips).
pub fn caps(text: &str, size: f32) -> RichText {
    RichText::new(text.to_uppercase()).size(size).strong().extra_letter_spacing(1.6)
}

pub fn mono(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Monospace))
}

/// An app's catalog colour.
pub fn app_color(rgb: suite_core::Rgb) -> Color32 {
    let [r, g, b] = rgb.0;
    Color32::from_rgb(r, g, b)
}

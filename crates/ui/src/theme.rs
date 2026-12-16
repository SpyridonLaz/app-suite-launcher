//! Colours, fonts and text styles. The only place colour values live (design-system.md → Tokens).
//!
//! Palette, faces and sizes follow ArtCraft Launcher 0.20.8 (`storytold/craft-launcher`,
//! MIT/Apache-2.0): Inter for text, Archivo (wide) for app names, Geist Mono for labels.
//! The fonts are OFL-1.1; their licences sit next to them in `assets/fonts`.

use std::sync::Arc;

use egui::epaint::text::VariationCoords;
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, FontTweak, RichText, Stroke, TextStyle, Visuals};

const fn hex(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// The ink colour at `alpha` (0–255): muted text and hairlines are see-through ink.
const fn ink_alpha(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(0xF2, 0xF1, 0xEE, alpha)
}

/// Window canvas, cards and dialogs.
pub const BG: Color32 = hex(0x121316);
/// Badges, wells, fields and hovered controls.
pub const SUNKEN: Color32 = hex(0x060607);
pub const SURFACE: Color32 = BG;
pub const SURFACE_HOVER: Color32 = SUNKEN;
/// Hairlines.
pub const BORDER: Color32 = ink_alpha(38);
/// Outlined buttons and stronger rules.
pub const BORDER_STRONG: Color32 = ink_alpha(102);
pub const TEXT: Color32 = hex(0xF2F1EE);
pub const TEXT_STRONG: Color32 = Color32::WHITE;
pub const TEXT_MUTED: Color32 = ink_alpha(153);
pub const TEXT_FAINT: Color32 = ink_alpha(97);
/// The brand blue for surfaces, and for text and icons.
pub const ACCENT: Color32 = hex(0x2D81FF);
pub const ACCENT_INK: Color32 = hex(0x74AAFF);
/// The launcher icon's blue (`assets/icon/make_icon.py` ACCENT): the F's middle arm in the wordmark.
pub const LOGO_BLUE: Color32 = hex(0x3B82F6);
pub const BANNER_BG: Color32 = hex(0x14213A);
pub const BADGE_UPDATE: Color32 = hex(0xFFC14D);
pub const BADGE_INSTALLED: Color32 = TEXT_MUTED;
/// Primary buttons and the hover inversion of outlined ones.
pub const BUTTON_SOLID: Color32 = Color32::WHITE;
pub const BUTTON_SOLID_TEXT: Color32 = hex(0x0B0B0C);
pub const DANGER: Color32 = hex(0xFF6259);
pub const GOOD: Color32 = hex(0x3FD6B8);
/// Close button hover in the title bar (the Windows red).
pub const CLOSE_HOVER: Color32 = hex(0xE81123);

/// Seconds for hover fades (buttons, rows).
pub const HOVER_FADE: f32 = 0.16;
/// Seconds for a card's colour wash, top rule and icon rise (ArtCraft's "wipe").
pub const CARD_FADE: f32 = 0.3;

/// Size and letter spacing of upper-case mono labels (ArtCraft's `.hud-label`).
pub const HUD_SIZE: f32 = 11.0;
pub const HUD_SPACING: f32 = HUD_SIZE * 0.15;
/// Letter spacing of button labels.
pub const BUTTON_SPACING: f32 = HUD_SIZE * 0.12;
/// Height of buttons and fields.
pub const CONTROL_H: f32 = 34.0;

pub fn border() -> Stroke {
    Stroke::new(1.0, BORDER)
}

/// Inter 500.
pub fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}

/// Inter 600.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Archivo 620, widened: app names and headings.
pub fn display() -> FontFamily {
    FontFamily::Name("display".into())
}

/// Geist Mono 500: labels and badges.
pub fn mono_medium() -> FontFamily {
    FontFamily::Name("mono".into())
}

/// Geist Mono 700: button labels.
pub fn mono_bold() -> FontFamily {
    FontFamily::Name("mono-bold".into())
}

/// The bundled faces, each a weight (and width) of a variable font, in front of egui's
/// fallbacks for characters they lack.
pub fn font_definitions() -> FontDefinitions {
    const INTER: &[u8] = include_bytes!("../assets/fonts/Inter-Variable.ttf");
    const ARCHIVO: &[u8] = include_bytes!("../assets/fonts/Archivo-Variable.ttf");
    const GEIST_MONO: &[u8] = include_bytes!("../assets/fonts/GeistMono-Variable.ttf");
    type Face<'a> = (&'a str, &'static [u8], &'a [([u8; 4], f32)], FontFamily);
    let faces: [Face<'_>; 7] = [
        ("Inter", INTER, &[(*b"wght", 400.0), (*b"opsz", 14.0)], FontFamily::Proportional),
        ("Inter-Medium", INTER, &[(*b"wght", 500.0), (*b"opsz", 14.0)], medium()),
        ("Inter-SemiBold", INTER, &[(*b"wght", 600.0), (*b"opsz", 14.0)], semibold()),
        ("Archivo-Display", ARCHIVO, &[(*b"wght", 620.0), (*b"wdth", 118.0)], display()),
        ("GeistMono", GEIST_MONO, &[(*b"wght", 400.0)], FontFamily::Monospace),
        ("GeistMono-Medium", GEIST_MONO, &[(*b"wght", 500.0)], mono_medium()),
        ("GeistMono-Bold", GEIST_MONO, &[(*b"wght", 700.0)], mono_bold()),
    ];
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes, coords, family) in faces {
        let tweak = FontTweak {
            coords: VariationCoords::new(coords.iter().copied()),
            subpixel_binning: Some(false),
            ..Default::default()
        };
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes).tweak(tweak)));
        let mut stack = vec![name.to_owned()];
        // Archivo lacks some symbols Inter has (↗, for one): Inter fills in before egui's faces.
        if family == display() {
            stack.push("Inter".to_owned());
        }
        stack.extend(fallback.iter().cloned());
        fonts.families.insert(family, stack);
    }
    fonts
}

/// Dark visuals with square corners and hairline borders, and the bundled fonts.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());

    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = BG;
    v.window_stroke = Stroke::new(1.0, BORDER_STRONG);
    v.extreme_bg_color = SUNKEN;
    v.text_edit_bg_color = Some(SUNKEN);
    v.faint_bg_color = SUNKEN;
    v.code_bg_color = SUNKEN;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT_INK;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.warn_fg_color = BADGE_UPDATE;
    v.error_fg_color = DANGER;
    v.window_corner_radius = 0.into();
    v.menu_corner_radius = 0.into();
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) };
    v.popup_shadow = v.window_shadow;
    for (w, fill, stroke, fg) in [
        (&mut v.widgets.noninteractive, BG, BORDER, TEXT_MUTED),
        (&mut v.widgets.inactive, BG, BORDER, TEXT),
        (&mut v.widgets.hovered, SUNKEN, BORDER_STRONG, TEXT_STRONG),
        (&mut v.widgets.active, SUNKEN, BORDER_STRONG, TEXT_STRONG),
        (&mut v.widgets.open, SUNKEN, BORDER_STRONG, TEXT_STRONG),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.corner_radius = 0.into();
        w.fg_stroke = Stroke::new(1.0, fg);
        // Hover is shown with colour fades (view.rs), not by growing the widget.
        w.expansion = 0.0;
    }
    // Dark only for now: pin the theme so a light system setting doesn't switch styles.
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);

    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(24.0, display())),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.5, medium())),
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.icon_spacing = 10.0;
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.menu_margin = egui::Margin::same(4);
        style.interaction.tooltip_delay = 0.5;
    });
}

/// Upper-case, letter-spaced mono label text (badges, links, strip labels).
pub fn caps(text: &str, size: f32) -> RichText {
    RichText::new(text.to_uppercase()).font(FontId::new(size, mono_medium())).extra_letter_spacing(size * 0.15)
}

/// Upper-case bold mono button label.
pub fn button_caps(text: &str) -> RichText {
    RichText::new(text.to_uppercase()).font(FontId::new(HUD_SIZE, mono_bold())).extra_letter_spacing(BUTTON_SPACING)
}

pub fn mono(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Monospace))
}

/// A name or heading in the wide display face, tracked in slightly.
pub fn display_text(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, display())).extra_letter_spacing(-0.03 * size)
}

/// Splits a one-word CamelCase name before its last word: `BitBurrow` → (`Bit`, `Burrow`). A name
/// with spaces or without a lower→upper step stays whole: (`name`, ``).
pub fn name_split(name: &str) -> (&str, &str) {
    if name.chars().any(char::is_whitespace) {
        return (name, "");
    }
    let mut cut = None;
    let mut prev: Option<char> = None;
    for (i, c) in name.char_indices() {
        if c.is_uppercase() && prev.is_some_and(char::is_lowercase) {
            cut = Some(i);
        }
        prev = Some(c);
    }
    match cut {
        Some(i) => name.split_at(i),
        None => (name, ""),
    }
}

/// An app's name in the display face, like `display_text`, with its last CamelCase word
/// (`Forge`, `Burrow`) in the app's colour.
pub fn app_name(name: &str, size: f32, base: Color32, accent: Color32) -> egui::text::LayoutJob {
    let (head, tail) = name_split(name);
    let format = |color| egui::TextFormat {
        font_id: FontId::new(size, display()),
        extra_letter_spacing: -0.03 * size,
        color,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(head, 0.0, format(base));
    if !tail.is_empty() {
        job.append(tail, 0.0, format(accent));
    }
    job
}

/// An app's resolved accent.
pub fn app_color(rgb: suite_core::Rgb) -> Color32 {
    let [r, g, b] = rgb.0;
    Color32::from_rgb(r, g, b)
}

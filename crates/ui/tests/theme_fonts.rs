//! Palette, bundled fonts and text helpers in `suite_ui::theme`.
//! (`view.rs` card drawing is private UI painting and has no testable seam.)

use egui::{Align, Color32, Context, FontFamily, FontSelection, RawInput, RichText, Style, WidgetText};
use suite_ui::theme;

const SAMPLE: &str = "GitGoing BY SPYRIDONLAZ v0.1.0 → ↗ … Last updated: Dec 12, 2026";

const FACES: [&str; 7] =
    ["Inter", "Inter-Medium", "Inter-SemiBold", "Archivo-Display", "GeistMono", "GeistMono-Medium", "GeistMono-Bold"];

fn families() -> Vec<(FontFamily, &'static str)> {
    vec![
        (FontFamily::Proportional, "Inter"),
        (theme::medium(), "Inter-Medium"),
        (theme::semibold(), "Inter-SemiBold"),
        (theme::display(), "Archivo-Display"),
        (FontFamily::Monospace, "GeistMono"),
        (theme::mono_medium(), "GeistMono-Medium"),
        (theme::mono_bold(), "GeistMono-Bold"),
    ]
}

fn unmul(c: Color32) -> [u8; 4] {
    c.to_srgba_unmultiplied()
}

fn job_of(text: RichText) -> std::sync::Arc<egui::text::LayoutJob> {
    WidgetText::from(text).into_layout_job(&Style::default(), FontSelection::Default, Align::Min)
}

// ---- font definitions ----

#[test]
fn font_definitions_contain_all_seven_faces_and_egui_defaults() {
    let defaults = egui::FontDefinitions::default();
    let fonts = theme::font_definitions();
    for face in FACES {
        assert!(fonts.font_data.contains_key(face), "missing face {face}");
    }
    for name in defaults.font_data.keys() {
        assert!(fonts.font_data.contains_key(name), "egui default {name} dropped");
    }
    assert_eq!(fonts.font_data.len(), defaults.font_data.len() + FACES.len());
}

#[test]
fn every_family_starts_with_its_face_and_ends_with_egui_fallbacks() {
    let fallback = egui::FontDefinitions::default().families[&FontFamily::Proportional].clone();
    let fonts = theme::font_definitions();
    for (family, face) in families() {
        let stack = fonts.families.get(&family).unwrap_or_else(|| panic!("no family {family:?}"));
        assert_eq!(stack[0], face, "{family:?}");
        // Display additionally falls back to Inter (Archivo lacks symbols such as the arrow).
        let mut expected = Vec::new();
        if family == theme::display() {
            expected.push("Inter".to_owned());
        }
        expected.extend(fallback.iter().cloned());
        assert_eq!(&stack[1..], expected.as_slice(), "{family:?}");
    }
}

#[test]
fn named_family_helpers_use_expected_names() {
    assert_eq!(theme::medium(), FontFamily::Name("medium".into()));
    assert_eq!(theme::semibold(), FontFamily::Name("semibold".into()));
    assert_eq!(theme::display(), FontFamily::Name("display".into()));
    assert_eq!(theme::mono_medium(), FontFamily::Name("mono".into()));
    assert_eq!(theme::mono_bold(), FontFamily::Name("mono-bold".into()));
}

#[test]
fn bundled_font_files_are_non_empty() {
    let fonts = theme::font_definitions();
    for face in FACES {
        let data = &fonts.font_data[face];
        assert!((*data.font).as_ref().len() > 10_000, "{face} suspiciously small");
    }
}

#[test]
fn faces_of_one_variable_font_differ_by_weight_coords() {
    let fonts = theme::font_definitions();
    let a = &fonts.font_data["Inter"].tweak.coords;
    let b = &fonts.font_data["Inter-SemiBold"].tweak.coords;
    assert_ne!(a, b);
}

// ---- apply ----

fn applied_ctx() -> Context {
    let ctx = Context::default();
    theme::apply(&ctx);
    let mut out = ctx.run_ui(RawInput::default(), |_| {});
    out.textures_delta.clear();
    ctx
}

#[test]
fn every_family_has_glyphs_for_representative_text_after_apply() {
    let ctx = applied_ctx();
    let mut problems = Vec::new();
    for (family, face) in families() {
        let id = egui::FontId::new(14.0, family);
        let missing: String = SAMPLE.chars().filter(|c| !ctx.fonts_mut(|f| f.has_glyph(&id, *c))).collect();
        if !missing.is_empty() {
            problems.push(format!("{face} lacks {missing:?}"));
        }
    }
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn apply_sets_heading_to_display_and_button_to_medium() {
    let ctx = applied_ctx();
    let style = ctx.style_of(egui::Theme::Dark);
    assert_eq!(style.text_styles[&egui::TextStyle::Heading].family, theme::display());
    assert_eq!(style.text_styles[&egui::TextStyle::Button].family, theme::medium());
    assert_eq!(style.text_styles[&egui::TextStyle::Body].family, FontFamily::Proportional);
    assert_eq!(style.text_styles[&egui::TextStyle::Monospace].family, FontFamily::Monospace);
}

#[test]
fn apply_uses_theme_palette_for_dark_visuals() {
    let ctx = applied_ctx();
    let v = ctx.style_of(egui::Theme::Dark).visuals.clone();
    assert_eq!(v.panel_fill, theme::BG);
    assert_eq!(v.extreme_bg_color, theme::SUNKEN);
    assert_eq!(v.override_text_color, Some(theme::TEXT));
    assert_eq!(v.selection.bg_fill, theme::ACCENT);
}

// ---- text helpers ----

#[test]
fn caps_uppercases_in_mono_medium_with_spaced_letters() {
    let job = job_of(theme::caps("Update available", 10.0));
    assert_eq!(job.text, "UPDATE AVAILABLE");
    let fmt = &job.sections[0].format;
    assert_eq!(fmt.font_id.family, theme::mono_medium());
    assert_eq!(fmt.font_id.size, 10.0);
    assert!((fmt.extra_letter_spacing - 1.5).abs() < 1e-5);
}

#[test]
fn caps_of_empty_text_is_empty() {
    assert_eq!(theme::caps("", 11.0).text(), "");
}

#[test]
fn button_caps_uppercases_in_mono_bold_at_hud_size() {
    let job = job_of(theme::button_caps("Install"));
    assert_eq!(job.text, "INSTALL");
    let fmt = &job.sections[0].format;
    assert_eq!(fmt.font_id.family, theme::mono_bold());
    assert_eq!(fmt.font_id.size, 11.0);
    assert!((fmt.extra_letter_spacing - theme::BUTTON_SPACING).abs() < 1e-5);
}

#[test]
fn display_text_keeps_case_in_display_family_with_negative_tracking() {
    let job = job_of(theme::display_text("GitGoing", 20.0));
    assert_eq!(job.text, "GitGoing");
    let fmt = &job.sections[0].format;
    assert_eq!(fmt.font_id.family, theme::display());
    assert_eq!(fmt.font_id.size, 20.0);
    assert!((fmt.extra_letter_spacing + 0.6).abs() < 1e-5);
}

#[test]
fn mono_uses_plain_monospace_family() {
    let job = job_of(theme::mono("v1", 12.0));
    assert_eq!(job.sections[0].format.font_id.family, FontFamily::Monospace);
}

// ---- palette ----

#[test]
fn ink_constants_are_translucent_text_colour_with_stated_alphas() {
    let [r, g, b, _] = unmul(theme::TEXT);
    assert_eq!([r, g, b], [0xF2, 0xF1, 0xEE]);
    for (name, c, alpha) in [
        ("TEXT_MUTED", theme::TEXT_MUTED, 153),
        ("TEXT_FAINT", theme::TEXT_FAINT, 97),
        ("BORDER", theme::BORDER, 38),
        ("BORDER_STRONG", theme::BORDER_STRONG, 102),
    ] {
        // Colour32 stores premultiplied bytes, so the rgb round-trips to within the premultiply rounding (~255/alpha).
        let [cr, cg, cb, ca] = unmul(c);
        assert_eq!(ca, alpha, "{name} alpha");
        for (got, want) in [(cr, r), (cg, g), (cb, b)] {
            assert!(u32::from(got.abs_diff(want)) <= 255 / u32::from(alpha) + 1, "{name}: {got} vs {want}");
        }
    }
}

#[test]
fn solid_palette_values_match_artcraft() {
    assert_eq!(unmul(theme::BG), [0x12, 0x13, 0x16, 255]);
    assert_eq!(unmul(theme::SUNKEN), [0x06, 0x06, 0x07, 255]);
    assert_eq!(unmul(theme::TEXT), [0xF2, 0xF1, 0xEE, 255]);
    assert_eq!(unmul(theme::ACCENT), [0x2D, 0x81, 0xFF, 255]);
    assert_eq!(unmul(theme::ACCENT_INK), [0x74, 0xAA, 0xFF, 255]);
}

#[test]
fn installed_badge_matches_muted_text() {
    assert_eq!(theme::BADGE_INSTALLED, theme::TEXT_MUTED);
}

#[test]
fn border_stroke_is_one_px_hairline() {
    let s = theme::border();
    assert_eq!(s.width, 1.0);
    assert_eq!(s.color, theme::BORDER);
}

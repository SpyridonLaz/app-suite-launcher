// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// 64x64 RGBA from `assets/icon/make_icon.py`; the exe's own icon comes from `build.rs`.
const WINDOW_ICON: &[u8] = include_bytes!("../../../assets/icon/icon-64.rgba");

fn main() -> eframe::Result {
    let icon = eframe::egui::IconData { rgba: WINDOW_ICON.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("App Suite Launcher")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 500.0])
            // The launcher draws its own title bar (view.rs → title_bar), like ArtCraft's.
            .with_decorations(false)
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native("App Suite Launcher", options, Box::new(|cc| Ok(Box::new(suite_ui::LauncherApp::new(cc)))))
}

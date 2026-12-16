// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;
use suite_native::shell::{self, Instance};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// 64x64 RGBA from `assets/icon/make_icon.py`; the exe's own icon comes from `build.rs`.
const WINDOW_ICON: &[u8] = include_bytes!("../../../assets/icon/icon-64.rgba");
const NAME: &str = "Forge Launcher";
/// Never change: names the folder of the saved UI settings (see `with_app_id` below).
const STORAGE_ID: &str = "App Suite Launcher";

fn main() -> eframe::Result {
    // One launcher at a time: a second launch shows the running one and exits.
    let data_dir = suite_native::Paths::from_env()
        .map_or_else(|| std::env::temp_dir().join("AppSuite"), |p| p.root().to_path_buf());
    let restarted = std::env::args().any(|a| a == shell::RESTARTED_FLAG);
    let claim = match shell::claim(&data_dir, restarted.then_some(shell::RESTART_WAIT)) {
        Instance::First(claim) => claim,
        Instance::AlreadyRunning => return Ok(()),
    };

    let icon = egui::IconData { rgba: WINDOW_ICON.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(NAME)
            // eframe keeps the UI settings (view, pins, hidden apps, launch options) in
            // %APPDATA%\<app id>\data. The id keeps the pre-rename name so they survive the rename.
            .with_app_id(STORAGE_ID)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 500.0])
            // The launcher draws its own title bar (view.rs → title_bar), like ArtCraft's.
            .with_decorations(false)
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        NAME,
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            claim.listen_for_show({
                let ctx = ctx.clone();
                move || show(&ctx)
            });
            let quit = Arc::new(AtomicBool::new(false));
            // Without a tray icon, closing the window quits as before.
            let tray = build_tray(&ctx, &quit).ok();
            let app = suite_ui::LauncherApp::with_tray(cc, tray.is_some().then(|| Arc::clone(&quit)));
            Ok(Box::new(WithTray { app, _tray: tray, _claim: claim }))
        }),
    )
}

/// The launcher plus what must live exactly as long as it: the tray icon (removed when dropped)
/// and the single-instance lock.
struct WithTray {
    app: suite_ui::LauncherApp,
    _tray: Option<TrayIcon>,
    _claim: shell::Claim,
}

impl eframe::App for WithTray {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.app.save(storage);
    }
}

/// Brings the window back from the tray (or from minimized) and to the front.
fn show(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

/// Tray icon: left click or "Open" shows the window, "Quit" really exits.
fn build_tray(ctx: &egui::Context, quit: &Arc<AtomicBool>) -> Result<TrayIcon, String> {
    let open_item = MenuItem::new(format!("Open {NAME}"), true, None);
    let quit_item = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open_item, &PredefinedMenuItem::separator(), &quit_item]).map_err(|e| e.to_string())?;
    let icon = tray_icon::Icon::from_rgba(WINDOW_ICON.to_vec(), 64, 64).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_tooltip(NAME)
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())?;

    let clicked = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        let show_it = matches!(
            event,
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
        );
        if show_it {
            show(&clicked);
        }
    }));

    let (open_id, quit_id) = (open_item.id().clone(), quit_item.id().clone());
    let menu_ctx = ctx.clone();
    let quit = Arc::clone(quit);
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if event.id == open_id {
            show(&menu_ctx);
        } else if event.id == quit_id {
            quit.store(true, Ordering::SeqCst);
            // Shown first, so the close is handled by a running frame.
            show(&menu_ctx);
            menu_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    })));
    Ok(tray)
}

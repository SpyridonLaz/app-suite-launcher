//! Drawing only: reads `LauncherApp`, pushes `Action`s, never mutates app state directly
//! (except the search text, view and hidden toggles, and dialog state).

use egui::{
    Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, ProgressBar, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, vec2,
};

use crate::icons::{self, Icon};
use crate::model::{Job, LibraryPrefs, Row, Status, display_order, updatable_count};
use crate::theme::{self, caps, mono};
use crate::{Account, Action, Dialog, LauncherApp, UpdateState, ViewMode};

const ROW_HEIGHT: f32 = 80.0;
const ICON_SIZE: f32 = 44.0;
const COL_STATUS: f32 = 170.0;
const COL_VERSION: f32 = 190.0;
const COL_DATE: f32 = 130.0;
const COL_PUBLISHER: f32 = 110.0;
const COL_ACTIONS: f32 = 250.0;
const CARD_WIDTH: f32 = 300.0;
const CARD_HEIGHT: f32 = 190.0;

pub(crate) fn draw(root: &mut Ui, app: &mut LauncherApp, actions: &mut Vec<Action>) {
    let ctx = root.ctx().clone();
    title_bar(root, app, actions);
    if app.launcher_update.is_some() {
        banner(root, app, actions);
    }
    egui::Panel::bottom("status").frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(16, 6))).show(
        root,
        |ui| {
            ui.label(RichText::new(&app.status_line).small().color(theme::TEXT_MUTED));
        },
    );
    egui::CentralPanel::default().frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(16, 12))).show(
        root,
        |ui| {
            toolbar(ui, app, actions);
            ui.add_space(10.0);
            let visible = display_order(&app.rows, &app.prefs, app.show_hidden, &app.search);
            if visible.is_empty() {
                let text = if app.loading {
                    "Loading the app list…"
                } else if app.rows.is_empty() {
                    "The app list is empty."
                } else if app.search.trim().is_empty() {
                    "All apps are hidden."
                } else {
                    "No apps match your search."
                };
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(text).color(theme::TEXT_MUTED)));
                return;
            }
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match app.view {
                ViewMode::List => {
                    for &i in &visible {
                        list_row(ui, &app.rows[i], &app.prefs, actions);
                    }
                }
                ViewMode::Grid => grid(ui, &app.rows, &app.prefs, &visible, actions),
            });
        },
    );
    dialogs(&ctx, app, actions);
}

fn title_bar(root: &mut Ui, app: &LauncherApp, actions: &mut Vec<Action>) {
    egui::Panel::top("title")
        .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(16, 10)).stroke(theme::border()))
        .show(root, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("APP SUITE").size(20.0).strong().extra_letter_spacing(2.0));
                ui.add_space(12.0);
                ui.label(caps("Launcher", 11.0).color(theme::TEXT_MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| account(ui, &app.account, actions));
            });
        });
}

/// Sign-in state, right side of the title bar (laid out right to left).
fn account(ui: &mut Ui, account: &Account, actions: &mut Vec<Action>) {
    match account {
        Account::SignedOut => {
            let button = ui
                .add(Button::new(caps("Sign in with GitHub", 11.0)).fill(Color32::TRANSPARENT).min_size(vec2(0.0, 30.0)))
                .on_hover_text("Optional. Signed out you see public apps; signed in you also see private apps your account can read.");
            if button.clicked() {
                actions.push(Action::SignIn);
            }
            ui.label(RichText::new("Public apps").small().color(theme::TEXT_MUTED));
        }
        Account::Pending { code, uri } => {
            if ui.add(Button::new(caps("Cancel", 11.0)).fill(Color32::TRANSPARENT)).clicked() {
                actions.push(Action::CancelSignIn);
            }
            if ui.add(Button::new(caps("Open page", 11.0)).fill(Color32::TRANSPARENT)).clicked()
                && uri.starts_with("https://github.com/")
            {
                actions.push(Action::OpenUrl(uri.clone()));
            }
            ui.label(mono(code.clone(), 15.0).color(theme::ACCENT));
            ui.label(RichText::new("Enter this code on GitHub (copied):").small().color(theme::TEXT_MUTED));
        }
        Account::SignedIn(login) => {
            if ui.add(Button::new(caps("Sign out", 11.0)).fill(Color32::TRANSPARENT)).clicked() {
                actions.push(Action::SignOut);
            }
            let who = if login.is_empty() { "Signed in".to_owned() } else { format!("Signed in as {login}") };
            ui.label(RichText::new(who).small().color(theme::TEXT_MUTED));
        }
    }
}

fn banner(root: &mut Ui, app: &mut LauncherApp, actions: &mut Vec<Action>) {
    let Some(update) = app.launcher_update.clone() else { return };
    let version = update.version.to_string();
    egui::Panel::top("banner")
        .frame(
            Frame::new()
                .fill(theme::BANNER_BG)
                .stroke(Stroke::new(1.0, theme::ACCENT))
                .inner_margin(Margin::symmetric(16, 10))
                .outer_margin(Margin { left: 16, right: 16, top: 12, bottom: 0 }),
        )
        .show(root, |ui| {
            ui.horizontal(|ui| {
                chip(ui, "Update", theme::ACCENT, Color32::WHITE);
                let text = match &update.state {
                    UpdateState::Available => format!("App Suite Launcher {version} is available."),
                    UpdateState::Working(f) => format!("Updating to {version}… {:.0}%", f * 100.0),
                    UpdateState::Ready(_) => {
                        format!("{version} is installed. It starts next time you open the launcher.")
                    }
                    UpdateState::Failed(_) => format!("Couldn't update to {version}."),
                };
                ui.label(RichText::new(text).size(15.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Once working or ready there's nothing to dismiss: the swap is under way or done.
                    let settled = matches!(update.state, UpdateState::Working(_) | UpdateState::Ready(_));
                    if !settled && icons::button(ui, Icon::Close, 32.0, false, false).on_hover_text("Dismiss").clicked()
                    {
                        app.launcher_update = None;
                    }
                    match &update.state {
                        UpdateState::Available => {
                            if solid_button(ui, "Update", 0.0).clicked() {
                                actions.push(Action::LauncherUpdate);
                            }
                        }
                        UpdateState::Working(f) => {
                            ui.add(egui::ProgressBar::new(*f).desired_width(160.0));
                        }
                        UpdateState::Ready(_) => {
                            let busy = app.queue_busy();
                            let restart = ui.add_enabled_ui(!busy, |ui| solid_button(ui, "Restart now", 0.0)).inner;
                            if restart.on_disabled_hover_text("Wait for the running install to finish").clicked() {
                                actions.push(Action::RestartLauncher);
                            }
                        }
                        UpdateState::Failed(error) => {
                            if solid_button(ui, "Try again", 0.0).on_hover_text(error.as_str()).clicked() {
                                actions.push(Action::LauncherUpdate);
                            }
                            if outline_button(ui, "Release page", 0.0).clicked() {
                                actions.push(Action::OpenUrl(crate::LAUNCHER_RELEASES.to_owned()));
                            }
                        }
                    }
                    let (arrow_rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    icons::paint(ui, Icon::ArrowUpRight, arrow_rect, 10.0, theme::TEXT_MUTED);
                    if ui.add(Button::new(caps("What's new", 11.0).color(theme::TEXT_MUTED)).frame(false)).clicked() {
                        actions.push(Action::ShowNotes("app-suite-launcher".to_owned()));
                    }
                });
            });
        });
}

fn toolbar(ui: &mut Ui, app: &mut LauncherApp, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        if icons::button(ui, Icon::Refresh, 36.0, false, true).on_hover_text("Check for updates").clicked() {
            actions.push(Action::Refresh);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let list = icons::button(ui, Icon::List, 36.0, app.view == ViewMode::List, true).on_hover_text("List view");
            if list.clicked() {
                app.view = ViewMode::List;
            }
            let grid = icons::button(ui, Icon::Grid, 36.0, app.view == ViewMode::Grid, true).on_hover_text("Grid view");
            if grid.clicked() {
                app.view = ViewMode::Grid;
            }
            ui.add(
                TextEdit::singleline(&mut app.search)
                    .hint_text("Search apps")
                    .desired_width(240.0)
                    .margin(vec2(10.0, 9.0)),
            );
            let count = updatable_count(&app.rows);
            let update_all = ui.add_enabled(
                count > 0,
                Button::new(caps(&format!("Update all ({count})"), 12.0).color(theme::BUTTON_SOLID_TEXT))
                    .fill(theme::BUTTON_SOLID)
                    .min_size(vec2(0.0, 36.0)),
            );
            if update_all.clicked() {
                actions.push(Action::QueueAllUpdates);
            }
            let hidden = app.prefs.hidden_count(&app.rows);
            if hidden > 0 || app.show_hidden {
                let (fill, text) = if app.show_hidden {
                    (theme::BUTTON_SOLID, theme::BUTTON_SOLID_TEXT)
                } else {
                    (Color32::TRANSPARENT, theme::TEXT_MUTED)
                };
                let toggle = ui
                    .add(
                        Button::new(caps(&format!("Hidden ({hidden})"), 11.0).color(text))
                            .fill(fill)
                            .min_size(vec2(0.0, 36.0)),
                    )
                    .on_hover_text(if app.show_hidden { "Stop showing hidden apps" } else { "Show hidden apps" });
                if toggle.clicked() {
                    app.show_hidden = !app.show_hidden;
                }
            }
        });
    });
}

/// Hidden apps (shown via "Hidden (n)") are drawn faded; the fade is scoped to the one row.
fn faded_if_hidden<R>(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        if prefs.is_hidden(&row.app.id) {
            ui.multiply_opacity(0.45);
        }
        add(ui)
    })
    .inner
}

fn list_row(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>) {
    faded_if_hidden(ui, row, prefs, |ui| list_row_inner(ui, row, prefs, actions));
}

fn list_row_inner(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::SURFACE);
    }
    ui.painter().hline(rect.x_range(), rect.top(), theme::border());

    let fixed = COL_STATUS + COL_VERSION + COL_DATE + COL_PUBLISHER + COL_ACTIONS;
    let name_width = (width - fixed).max(220.0);
    let mut x = rect.left();
    let mut column = |w: f32| {
        let r = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w, ROW_HEIGHT));
        x += w;
        r.shrink2(vec2(6.0, 0.0))
    };
    let name_rect = column(name_width);
    let status_rect = column(COL_STATUS);
    let version_rect = column(COL_VERSION);
    let date_rect = column(COL_DATE);
    let publisher_rect = column(COL_PUBLISHER);
    let actions_rect = column(COL_ACTIONS);

    cell(ui, name_rect, |ui| {
        app_icon(ui, row);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(18.0);
            app_title(ui, row, prefs);
            ui.label(RichText::new(&row.app.tagline).color(theme::TEXT_MUTED));
        });
    });
    cell(ui, status_rect, |ui| status_badge(ui, row.status()));
    cell(ui, version_rect, |ui| version_label(ui, row));
    cell(ui, date_rect, |ui| {
        ui.label(RichText::new(&row.released).size(15.0));
    });
    cell(ui, publisher_rect, |ui| {
        ui.label(RichText::new(&row.app.publisher).size(15.0).color(theme::TEXT_MUTED));
    });
    cell(ui, actions_rect, |ui| row_actions(ui, row, prefs, actions, COL_ACTIONS - 60.0));
}

/// Name in the app's colour, with a PINNED / HIDDEN marker.
fn app_title(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&row.app.name).size(17.0).strong().color(theme::app_color(row.app.color)));
        if prefs.is_pinned(&row.app.id) {
            ui.label(caps("Pinned", 9.0).color(theme::TEXT_MUTED));
        }
        if prefs.is_hidden(&row.app.id) {
            ui.label(caps("Hidden", 9.0).color(theme::TEXT_MUTED));
        }
    });
}

fn cell(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), add);
}

fn app_icon(ui: &mut Ui, row: &Row) {
    let (rect, _) = ui.allocate_exact_size(vec2(ICON_SIZE, ICON_SIZE), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), theme::app_color(row.app.color));
    let initial = row.app.name.chars().next().unwrap_or('?').to_uppercase().to_string();
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        initial,
        FontId::proportional(22.0),
        theme::BUTTON_SOLID_TEXT,
    );
}

fn status_badge(ui: &mut Ui, status: Status) {
    let color = match status {
        Status::UpdateAvailable => theme::BADGE_UPDATE,
        Status::Installing(_) | Status::Waiting => theme::ACCENT,
        Status::NoAccess | Status::Error => theme::DANGER,
        _ => theme::BADGE_INSTALLED,
    };
    // Painted at its own size: a Frame here would stretch to the row height.
    let galley = ui.painter().layout_no_wrap(status.label().to_uppercase(), FontId::proportional(10.0), color);
    let padding = vec2(7.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + padding * 2.0, Sense::hover());
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, color.gamma_multiply(0.5)), egui::StrokeKind::Inside);
    ui.painter().galley(rect.min + padding, galley, color);
}

fn version_label(ui: &mut Ui, row: &Row) {
    let accent = theme::app_color(row.app.color);
    match (&row.installed, &row.latest) {
        (Some(i), Some(l)) if l > i => {
            ui.label(mono(i.to_string(), 15.0));
            ui.label(mono("→", 15.0).color(theme::TEXT_MUTED));
            ui.label(mono(l.to_string(), 15.0).color(accent));
        }
        (Some(i), _) => {
            ui.label(mono(i.to_string(), 15.0));
        }
        (None, Some(l)) => {
            ui.label(mono(l.to_string(), 15.0).color(accent));
        }
        (None, None) => {
            ui.label(mono("—", 15.0).color(theme::TEXT_MUTED));
        }
    }
}

/// Buttons, or progress while a job runs. `width` is the space before the ⋯ menu.
fn row_actions(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>, width: f32) {
    let id = &row.app.id;
    match row.job {
        Some(job) => {
            let (text, progress) = match job {
                Job::Waiting => ("Waiting for another app…", 0.0),
                Job::Running { progress } => ("Installing…", progress),
            };
            ui.vertical(|ui| {
                ui.add_space(22.0);
                ui.label(RichText::new(text).color(theme::TEXT_MUTED));
                ui.add(ProgressBar::new(progress).desired_width(width - 8.0).desired_height(3.0).fill(theme::ACCENT));
            });
            if icons::button(ui, Icon::Close, 36.0, false, true).on_hover_text("Cancel").clicked() {
                actions.push(Action::Cancel(id.clone()));
            }
        }
        None => {
            match row.status() {
                Status::Installed => {
                    if outline_button(ui, "Open", width).clicked() {
                        actions.push(Action::Open(id.clone()));
                    }
                }
                Status::UpdateAvailable => {
                    if outline_button(ui, "Open", width / 2.0 - 4.0).clicked() {
                        actions.push(Action::Open(id.clone()));
                    }
                    if solid_button(ui, "Update", width / 2.0 - 4.0).clicked() {
                        actions.push(Action::Queue(id.clone()));
                    }
                }
                Status::NotInstalled => {
                    if solid_button(ui, "Install", width).clicked() {
                        actions.push(Action::Queue(id.clone()));
                    }
                }
                status @ (Status::Unavailable
                | Status::Waiting
                | Status::Installing(_)
                | Status::Checking
                | Status::NoAccess
                | Status::Error) => {
                    let hint = match status {
                        Status::NoAccess => "Private or missing repo. Sign in with an account that can read it.",
                        Status::Error => "Couldn't load releases. Try the refresh button.",
                        _ => "No installable release yet.",
                    };
                    ui.add_enabled(false, Button::new(caps(status.label(), 12.0)).min_size(vec2(width, 36.0)))
                        .on_disabled_hover_text(hint);
                }
            }
            more_menu(ui, row, prefs, actions);
        }
    }
}

/// The ⋯ menu, laid out like ArtCraft Launcher's.
fn more_menu(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>) {
    let id = &row.app.id;
    let installed = row.installed.is_some();
    let idle = row.job.is_none();
    let button = icons::button(ui, Icon::More, 36.0, false, true).on_hover_text("More");
    egui::Popup::menu(&button).show(|ui| {
        ui.set_min_width(210.0);
        let mut item = |ui: &mut Ui, label: RichText, enabled: bool, action: Action| {
            if ui.add_enabled(enabled, Button::new(label)).clicked() {
                actions.push(action);
                ui.close();
            }
        };
        let text = |t: &str| RichText::new(t).size(14.0);
        item(ui, text("Choose version"), !row.releases.is_empty() && idle, Action::ChooseVersion(id.clone()));
        item(ui, text("Release notes"), row.notes().is_some(), Action::ShowNotes(id.clone()));
        item(ui, text("Download again"), installed && idle, Action::Reinstall(id.clone()));
        item(ui, text("Open"), installed && idle, Action::Open(id.clone()));
        item(ui, text("Launch options…"), true, Action::EditLaunchOptions(id.clone()));
        item(ui, text("Show in Explorer"), installed, Action::ShowInExplorer(id.clone()));
        ui.separator();
        item(ui, text("Uninstall…").color(theme::DANGER), installed && idle, Action::AskUninstall(id.clone()));
        ui.separator();
        match &row.app.website {
            Some(url) => item(ui, text("Website"), true, Action::OpenUrl(url.clone())),
            None => {
                ui.add_enabled(false, Button::new(text("Website"))).on_disabled_hover_text("No website in the catalog");
            }
        }
        item(ui, text("GitHub repository"), true, Action::OpenUrl(format!("https://github.com/{}", row.app.repo)));
        item(ui, text("All releases"), true, Action::OpenUrl(format!("https://github.com/{}/releases", row.app.repo)));
        ui.separator();
        let pin = if prefs.is_pinned(id) { "Unpin" } else { "Pin to top" };
        item(ui, text(pin), true, Action::TogglePin(id.clone()));
        ui.separator();
        let hide = if prefs.is_hidden(id) { "Show App" } else { "Hide App" };
        item(ui, text(hide), true, Action::ToggleHidden(id.clone()));
    });
}

fn solid_button(ui: &mut Ui, text: &str, width: f32) -> egui::Response {
    ui.add(
        Button::new(caps(text, 12.0).color(theme::BUTTON_SOLID_TEXT))
            .fill(theme::BUTTON_SOLID)
            .min_size(vec2(width, 36.0)),
    )
}

fn outline_button(ui: &mut Ui, text: &str, width: f32) -> egui::Response {
    ui.add(
        Button::new(caps(text, 12.0))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, theme::TEXT_MUTED))
            .min_size(vec2(width, 36.0)),
    )
}

fn chip(ui: &mut Ui, text: &str, fill: Color32, color: Color32) {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| ui.label(caps(text, 11.0).color(color)));
}

fn grid(ui: &mut Ui, rows: &[Row], prefs: &LibraryPrefs, visible: &[usize], actions: &mut Vec<Action>) {
    // Explicit rows: `horizontal_wrapped` doesn't wrap framed cards and centres them unevenly.
    const GAP: f32 = 12.0;
    let columns = (((ui.available_width() + GAP) / (CARD_WIDTH + GAP)).floor() as usize).max(1);
    for chunk in visible.chunks(columns) {
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            for &i in chunk {
                card(ui, &rows[i], prefs, actions);
            }
        });
        ui.add_space(GAP);
    }
}

fn card(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>) {
    faded_if_hidden(ui, row, prefs, |ui| card_inner(ui, row, prefs, actions));
}

fn card_inner(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>) {
    Frame::new().fill(theme::SURFACE).stroke(theme::border()).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(CARD_WIDTH - 28.0);
        ui.set_height(CARD_HEIGHT - 28.0);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                app_icon(ui, row);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| status_badge(ui, row.status()));
            });
            ui.add_space(6.0);
            app_title(ui, row, prefs);
            ui.label(RichText::new(&row.app.tagline).color(theme::TEXT_MUTED));
            ui.horizontal(|ui| {
                version_label(ui, row);
                ui.label(RichText::new(format!("· {}", row.app.publisher)).color(theme::TEXT_MUTED));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| row_actions(ui, row, prefs, actions, CARD_WIDTH - 90.0));
        });
    });
}

/// The open dialog, if any: release notes, uninstall confirmation, or launch options.
fn dialogs(ctx: &egui::Context, app: &mut LauncherApp, actions: &mut Vec<Action>) {
    let Some(dialog) = app.dialog.clone() else { return };
    let name = |id: &str| app.rows.iter().find(|r| r.app.id == id).map(|r| r.app.name.clone());
    let mut keep_open = true;
    let window = |title: String| {
        egui::Window::new(title).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
    };
    match dialog {
        Dialog::Notes(id) => {
            let (title, version, notes) = match app.rows.iter().find(|r| r.app.id == id) {
                Some(row) => {
                    let info = row.notes();
                    (
                        row.app.name.clone(),
                        info.map(|i| i.version.to_string()).unwrap_or_default(),
                        info.map(|i| i.notes.clone()).unwrap_or_default(),
                    )
                }
                None => match &app.launcher_update {
                    Some(u) => ("App Suite Launcher".to_owned(), u.version.to_string(), u.notes.clone()),
                    None => ("App Suite Launcher".to_owned(), String::new(), String::new()),
                },
            };
            window(format!("Release notes — {title} {version}")).open(&mut keep_open).show(ctx, |ui| {
                ui.set_width(520.0);
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    if notes.trim().is_empty() {
                        ui.label(RichText::new("This release has no notes.").color(theme::TEXT_MUTED));
                    } else {
                        ui.label(notes.trim());
                    }
                });
            });
        }
        Dialog::Versions(id) => {
            let Some(row) = app.rows.iter().find(|r| r.app.id == id) else {
                app.dialog = None;
                return;
            };
            let idle = row.job.is_none();
            let mut chosen = false;
            window(format!("Choose version — {}", row.app.name)).open(&mut keep_open).show(ctx, |ui| {
                ui.set_width(460.0);
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for release in &row.releases {
                        ui.horizontal(|ui| {
                            ui.label(mono(release.version.to_string(), 15.0));
                            if release.prerelease {
                                ui.label(caps("Pre-release", 9.0).color(theme::BADGE_UPDATE));
                            }
                            if row.installed.as_ref() == Some(&release.version) {
                                ui.label(caps("Installed", 9.0).color(theme::BADGE_INSTALLED));
                            }
                            ui.label(RichText::new(&release.published).color(theme::TEXT_MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let enabled = idle && release.installable;
                                let button = ui
                                    .add_enabled(enabled, Button::new(caps("Install", 11.0)).min_size(vec2(80.0, 28.0)))
                                    .on_disabled_hover_text(
                                        "This release has no package for this app, or no SHA256SUMS.txt.",
                                    );
                                if button.clicked() {
                                    actions.push(Action::QueueVersion(id.clone(), release.version.clone()));
                                    chosen = true;
                                }
                            });
                        });
                    }
                });
            });
            if chosen {
                keep_open = false;
            }
        }
        Dialog::ConfirmUninstall(id) => {
            let title = name(&id).unwrap_or_else(|| id.clone());
            window(format!("Uninstall {title}?")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label("Removes the app's folder.");
                ui.label(RichText::new("Your settings and files in %APPDATA% are kept.").color(theme::TEXT_MUTED));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let uninstall = Button::new(caps("Uninstall", 12.0).color(Color32::WHITE))
                        .fill(theme::DANGER)
                        .min_size(vec2(120.0, 34.0));
                    if ui.add(uninstall).clicked() {
                        actions.push(Action::Uninstall(id.clone()));
                        keep_open = false;
                    }
                    if outline_button(ui, "Cancel", 100.0).clicked() {
                        keep_open = false;
                    }
                });
            });
        }
        Dialog::LaunchOptions { id, mut text } => {
            let title = name(&id).unwrap_or_else(|| id.clone());
            let mut save = false;
            window(format!("Launch options — {title}")).open(&mut keep_open).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label("Extra command-line arguments passed when the app opens:");
                ui.add(TextEdit::singleline(&mut text).hint_text("e.g. --fullscreen").desired_width(f32::INFINITY));
                ui.add_space(8.0);
                if solid_button(ui, "Save", 100.0).clicked() {
                    save = true;
                }
            });
            if save {
                actions.push(Action::SaveLaunchOptions(id, text));
                keep_open = false;
            } else if let Some(Dialog::LaunchOptions { text: stored, .. }) = &mut app.dialog {
                *stored = text;
            }
        }
    }
    if !keep_open {
        app.dialog = None;
    }
}

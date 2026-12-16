//! Drawing only: reads `LauncherApp`, pushes `Action`s, never mutates app state directly
//! (except the search text, view and hidden toggles, and dialog state).

use egui::{
    Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, ProgressBar, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, vec2,
};

use crate::icons::{self, Icon};
use crate::model::{Job, LibraryPrefs, Row, Status, display_order, human_size, updatable_count};
use crate::theme::{self, caps, mono};
use crate::{Account, Action, Dialog, LauncherApp, LauncherCheck, UpdateState, ViewMode};

const ROW_HEIGHT: f32 = 80.0;
const ICON_SIZE: f32 = 44.0;
const COL_STATUS: f32 = 170.0;
const COL_VERSION: f32 = 190.0;
const COL_DATE: f32 = 130.0;
const COL_PUBLISHER: f32 = 110.0;
const COL_ACTIONS: f32 = 250.0;
const CARD_MIN_WIDTH: f32 = 320.0;
const CARD_HEIGHT: f32 = 280.0;
/// The card's top strip (version · GITHUB ↗) and the padding inside a card (ArtCraft 0.20.8).
const CARD_STRIP: f32 = 40.0;
const CARD_PAD: f32 = 20.0;
const CARD_ICON: f32 = 56.0;

pub(crate) fn draw(root: &mut Ui, app: &mut LauncherApp, actions: &mut Vec<Action>) {
    let ctx = root.ctx().clone();
    title_bar(root, app, actions);
    if app.launcher_update.is_some() {
        banner(root, app, actions);
    }
    footer(root, app);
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
    resize_edges(&ctx);
}

/// Bottom bar: the last message on the left, "CHECKED 3 MIN AGO · USING GITHUB" on the right.
fn footer(root: &mut Ui, app: &LauncherApp) {
    egui::Panel::bottom("status")
        .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(16, 8)).stroke(theme::border()))
        .show(root, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&app.status_line).small().color(theme::TEXT_MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(at) = app.last_checked {
                        let secs = at.elapsed().as_secs();
                        ui.label(
                            caps(&format!("Checked {} · using GitHub", crate::model::checked_ago(secs)), 10.0)
                                .color(theme::TEXT_MUTED),
                        );
                        // Keeps "N min ago" current while nothing else repaints.
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
                    }
                });
            });
        });
}

const TITLE_HEIGHT: f32 = 44.0;
/// How close to the window edge the pointer must be to resize (the window has no Windows frame).
const RESIZE_MARGIN: f32 = 6.0;

/// One custom bar, like ArtCraft's: wordmark · LAUNCHER · version, then sign-in · settings ·
/// minimize / maximize / close. Drag it to move the window, double-click it to maximize.
fn title_bar(root: &mut Ui, app: &LauncherApp, actions: &mut Vec<Action>) {
    egui::Panel::top("title")
        .frame(
            Frame::new()
                .fill(theme::BG)
                .inner_margin(Margin { left: 16, right: 0, top: 0, bottom: 0 })
                .stroke(theme::border()),
        )
        .show(root, |ui| {
            ui.set_height(TITLE_HEIGHT);
            let ctx = ui.ctx().clone();
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            // Labels mustn't take the press: the whole bar (bar the buttons) moves the window.
            ui.style_mut().interaction.selectable_labels = false;
            // Registered first, so every widget drawn after it sits on top and gets the clicks.
            // Covers the panel's left margin too.
            let bar_rect = ui.max_rect().with_min_x(ui.max_rect().left() - 16.0);
            let bar = ui.interact(bar_rect, ui.scope_id().with("drag"), Sense::click_and_drag());
            let controls = ui
                .horizontal_centered(|ui| {
                    wordmark(ui);
                    ui.add_space(14.0);
                    let (line, _) = ui.allocate_exact_size(vec2(1.0, TITLE_HEIGHT), Sense::hover());
                    ui.painter().vline(line.center().x, line.y_range(), theme::border());
                    ui.add_space(14.0);
                    ui.label(caps("Launcher", 11.0).color(theme::TEXT_MUTED));
                    ui.add_space(4.0);
                    ui.label(mono(format!("v{}", suite_native::LAUNCHER_VERSION), 11.0).color(theme::TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if window_button(ui, Icon::Close, true).on_hover_text("Close").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        let (icon, hint) =
                            if maximized { (Icon::Restore, "Restore") } else { (Icon::Maximize, "Maximize") };
                        if window_button(ui, icon, false).on_hover_text(hint).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        }
                        if window_button(ui, Icon::Minimize, false).on_hover_text("Minimize").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        let (line, _) = ui.allocate_exact_size(vec2(1.0, TITLE_HEIGHT), Sense::hover());
                        ui.painter().vline(line.center().x, line.y_range(), theme::border());
                        let (gear_rect, _) =
                            ui.allocate_exact_size(vec2(TITLE_HEIGHT + 4.0, TITLE_HEIGHT), Sense::hover());
                        let gear = ui
                            .scope_builder(
                                UiBuilder::new()
                                    .max_rect(gear_rect)
                                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                                |ui| icons::button(ui, Icon::Settings, 34.0, false, false),
                            )
                            .inner;
                        if gear.on_hover_text("Settings").clicked() {
                            actions.push(Action::OpenSettings);
                        }
                        let (line, _) = ui.allocate_exact_size(vec2(1.0, TITLE_HEIGHT), Sense::hover());
                        ui.painter().vline(line.center().x, line.y_range(), theme::border());
                        ui.add_space(12.0);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        account(ui, &app.account, actions);
                        ui.min_rect()
                    })
                    .inner
                })
                .inner;
            // Decided after drawing, when the buttons' area is known: a press on a button
            // (sign-in, settings, minimize, maximize, close) must click it, not move the window.
            let over_controls = ctx.pointer_interact_pos().is_some_and(|p| controls.contains(p));
            if !over_controls {
                if bar.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                } else if bar.is_pointer_button_down_on() && resize_zone(&ctx).is_none() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
        });
}

/// FORGE: the app icon's F (white stem and top arm, blue middle arm, no tile) at the cap height of
/// "ORGE", set in the display face like ArtCraft's wordmark sets "RTCRAFT" after its blue A.
fn wordmark(ui: &mut Ui) {
    const SIZE: f32 = 18.0;
    const TRACKING: f32 = 1.2;
    let job = egui::text::LayoutJob::single_section(
        "ORGE".to_owned(),
        egui::TextFormat {
            font_id: FontId::new(SIZE, theme::display()),
            extra_letter_spacing: TRACKING,
            color: theme::TEXT_STRONG,
            ..Default::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    // Cap height from the E's ink (flat top and bottom), relative to the galley.
    let (cap_top, cap_h) = galley
        .rows
        .first()
        .and_then(|row| row.glyphs.iter().find(|g| g.chr == 'E').map(|g| (row.pos.y + g.pos.y, g)))
        .map_or((SIZE * 0.25, SIZE * 0.7), |(baseline, g)| (baseline + g.uv_rect.offset.y, g.uv_rect.size.y));
    // The icon's proportions (make_icon.py, large sizes): width 44/56 of the height, stroke 14/56.
    let h = cap_h.round();
    let w = (h * 44.0 / 56.0).round();
    let stroke = (h * 14.0 / 56.0).round().max(2.0);
    let gap = (SIZE * 0.1).round() + TRACKING;
    let (rect, _) = ui.allocate_exact_size(vec2(w + gap + galley.size().x, galley.size().y), Sense::hover());
    let top = (rect.top() + cap_top).round();
    let left = rect.left().round();
    let painter = ui.painter();
    painter.rect_filled(Rect::from_min_size(egui::pos2(left, top), vec2(stroke, h)), 0.0, theme::TEXT_STRONG);
    painter.rect_filled(Rect::from_min_size(egui::pos2(left, top), vec2(w, stroke)), 0.0, theme::TEXT_STRONG);
    let mid = (top + (h - stroke) / 2.0).round();
    painter.rect_filled(
        Rect::from_min_size(egui::pos2(left, mid), vec2((w * 0.76).round(), stroke)),
        0.0,
        theme::LOGO_BLUE,
    );
    painter.galley(egui::pos2(left + w + gap, rect.top()), galley, theme::TEXT_STRONG);
}

/// Minimize / maximize / close: full bar height, fading fill on hover (close turns red).
fn window_button(ui: &mut Ui, icon: Icon, close: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(46.0, TITLE_HEIGHT), Sense::click());
    let t = ui.ctx().animate_bool_with_time(response.id.with("hover"), response.hovered(), theme::HOVER_FADE);
    let (fill, fg) = if close {
        (Color32::TRANSPARENT.lerp_to_gamma(theme::CLOSE_HOVER, t), theme::TEXT.lerp_to_gamma(Color32::WHITE, t))
    } else {
        (Color32::TRANSPARENT.lerp_to_gamma(theme::SURFACE_HOVER, t), theme::TEXT)
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    icons::paint(ui, icon, rect, 12.0, fg);
    response
}

/// Which window edge the pointer is on, if any (none while maximized).
fn resize_zone(ctx: &egui::Context) -> Option<(egui::ResizeDirection, egui::CursorIcon)> {
    use egui::{CursorIcon as C, ResizeDirection as D};
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return None;
    }
    let pos = ctx.input(|i| i.pointer.hover_pos())?;
    let r = ctx.viewport_rect();
    let left = pos.x - r.left() < RESIZE_MARGIN;
    let right = r.right() - pos.x < RESIZE_MARGIN;
    let top = pos.y - r.top() < RESIZE_MARGIN;
    let bottom = r.bottom() - pos.y < RESIZE_MARGIN;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some((D::NorthWest, C::ResizeNwSe)),
        (_, true, true, _) => Some((D::NorthEast, C::ResizeNeSw)),
        (true, _, _, true) => Some((D::SouthWest, C::ResizeNeSw)),
        (_, true, _, true) => Some((D::SouthEast, C::ResizeNwSe)),
        (true, ..) => Some((D::West, C::ResizeHorizontal)),
        (_, true, ..) => Some((D::East, C::ResizeHorizontal)),
        (_, _, true, _) => Some((D::North, C::ResizeVertical)),
        (_, _, _, true) => Some((D::South, C::ResizeVertical)),
        _ => None,
    }
}

/// Resizing from the window edges, which Windows doesn't do for a window without its frame.
fn resize_edges(ctx: &egui::Context) {
    if let Some((direction, cursor)) = resize_zone(ctx) {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

/// One line under the launcher version in Settings: what the last check found, or the update's progress.
fn launcher_check_note(app: &LauncherApp) -> (String, Color32) {
    if let Some(update) = &app.launcher_update {
        let v = &update.version;
        return match &update.state {
            UpdateState::Available => (format!("Version {v} is available."), theme::BADGE_UPDATE),
            UpdateState::Working(f) => (format!("Updating to {v}… {:.0}%", f * 100.0), theme::TEXT_MUTED),
            UpdateState::Ready(_) => {
                (format!("{v} is installed. It starts next time you open the launcher."), theme::TEXT)
            }
            UpdateState::Failed(e) => (format!("Couldn't update to {v}: {e}"), theme::DANGER),
        };
    }
    match &app.launcher_check {
        LauncherCheck::NotChecked => {
            ("Updates are checked each time the launcher starts.".to_owned(), theme::TEXT_MUTED)
        }
        LauncherCheck::Checking => ("Checking GitHub for a newer version…".to_owned(), theme::TEXT_MUTED),
        LauncherCheck::UpToDate => ("You have the latest version.".to_owned(), theme::TEXT),
        LauncherCheck::Failed(e) => (format!("Couldn't check: {e}"), theme::DANGER),
    }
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
                    UpdateState::Available => format!("Forge Launcher {version} is available."),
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
        // Selectable text would take the click that opens the app's details.
        ui.style_mut().interaction.selectable_labels = false;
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
    // Clicks the buttons inside don't take open the app's details.
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
    // A click that only closes an open ⋯ menu doesn't open the details too.
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !egui::Popup::is_any_open(ui.ctx()) {
        actions.push(Action::ShowDetails(row.app.id.clone()));
    }
    let t = ui.ctx().animate_bool_with_time(
        ui.scope_id().with(("row-hover", &row.app.id)),
        ui.rect_contains_pointer(rect),
        theme::HOVER_FADE,
    );
    if t > 0.0 {
        ui.painter().rect_filled(rect, 0.0, theme::BG.lerp_to_gamma(theme::SUNKEN, t));
        let bar =
            Rect::from_min_size(rect.min, vec2(3.0, ROW_HEIGHT * t)).translate(vec2(0.0, ROW_HEIGHT * (1.0 - t) / 2.0));
        ui.painter().rect_filled(bar, 0.0, theme::app_color(row.app.color));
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
    cell(ui, status_rect, |ui| {
        status_badge(ui, row.status());
        if row.preview {
            badge(ui, "Preview", theme::BADGE_UPDATE);
        }
    });
    cell(ui, version_rect, |ui| version_label(ui, row));
    cell(ui, date_rect, |ui| {
        let date = ui.label(RichText::new(&row.released).size(15.0));
        if let Some(note) = &row.note {
            date.on_hover_text(note);
        }
    });
    cell(ui, publisher_rect, |ui| {
        ui.label(RichText::new(&row.app.publisher).size(15.0).color(theme::TEXT_MUTED));
    });
    cell(ui, actions_rect, |ui| row_actions(ui, row, prefs, actions, COL_ACTIONS - 60.0));
}

/// Name in the app's colour, with a PINNED / HIDDEN marker.
fn app_title(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs) {
    ui.horizontal(|ui| {
        ui.label(theme::app_name(&row.app.name, 17.0, theme::TEXT_STRONG, theme::app_color(row.app.color)));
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
    paint_app_icon(ui, row, rect, theme::app_color(row.app.color));
}

/// The repo's icon in `rect`, or the app's letter on a tile filled with `fill`.
fn paint_app_icon(ui: &Ui, row: &Row, rect: Rect, fill: Color32) {
    let radius = (rect.width() * 0.21).round() as u8;
    if let Some(icon) = &row.icon {
        egui::Image::new(&icon.0).corner_radius(CornerRadius::same(radius)).paint_at(ui, rect);
        return;
    }
    ui.painter().rect_filled(rect, CornerRadius::same(radius), fill);
    let initial = row.app.name.chars().next().unwrap_or('?').to_uppercase().to_string();
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        initial,
        FontId::new(rect.width() * 0.5, theme::display()),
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
    badge(ui, status.label(), color);
}

/// A small square badge: 10px upper-case mono in `color` on the sunken fill with a hairline.
/// Painted at its own size: a Frame here would stretch to the row height.
fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = badge_galley(ui, text, color);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 12.0, 20.0), Sense::hover());
    ui.painter().rect(rect, 0.0, theme::SUNKEN, theme::border(), egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
}

fn badge_galley(ui: &Ui, text: &str, color: Color32) -> std::sync::Arc<egui::Galley> {
    let job = egui::text::LayoutJob::single_section(
        text.to_uppercase(),
        egui::TextFormat {
            font_id: FontId::new(10.0, theme::mono_medium()),
            color,
            extra_letter_spacing: 1.0,
            ..Default::default()
        },
    );
    ui.painter().layout_job(job)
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
            // Glides to each new value instead of jumping.
            let anim = ui.scope_id().with(("progress", id));
            let shown = ui.ctx().animate_value_with_time(anim, progress, 0.3);
            // A new job starts from its own value, not glides back down from the last one's 100%.
            let progress =
                if shown > progress + 0.001 { ui.ctx().animate_value_with_time(anim, progress, 0.0) } else { shown };
            ui.vertical(|ui| {
                // Centres label + bar: 22 in an 80px list row, none in a card's 36px button row.
                ui.add_space(((ui.available_height() - 36.0) / 2.0).max(0.0));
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
                    // Open the installed version, or update, side by side.
                    let (open, update) = open_update_labels(row, width);
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        let half = (width - 1.0) / 2.0;
                        // Only Update is highlighted; Open is the quieter choice.
                        if outline_button(ui, &open, half).on_hover_text(open_hint(row)).clicked() {
                            actions.push(Action::Open(id.clone()));
                        }
                        if solid_button(ui, "Update", half).on_hover_text(update).clicked() {
                            actions.push(Action::Queue(id.clone()));
                        }
                    });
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
                        _ => row.note.as_deref().unwrap_or("No installable release yet."),
                    };
                    ui.add_enabled(false, Button::new(caps(status.label(), 12.0)).min_size(vec2(width, 36.0)))
                        .on_disabled_hover_text(hint);
                }
            }
            more_menu(ui, row, prefs, actions);
        }
    }
}

/// Narrowest action area that fits "OPEN 0.62.0" on the Open half; below it the button says "Open".
const OPEN_VERSION_MIN_WIDTH: f32 = 300.0;

/// Labels of the Open / Update split: the Open button's text and the Update button's tooltip.
pub(crate) fn open_update_labels(row: &Row, width: f32) -> (String, String) {
    let open = match &row.installed {
        Some(v) if width >= OPEN_VERSION_MIN_WIDTH => format!("Open {v}"),
        _ => "Open".to_owned(),
    };
    let update = match (&row.installed, &row.latest) {
        (Some(i), Some(l)) => format!("Install {l}, replacing {i}."),
        (_, Some(l)) => format!("Install {l}."),
        _ => "Install the latest version.".to_owned(),
    };
    (open, update)
}

/// Tooltip of the Open half: "Open 0.62.0 without updating. 0.63.0 stays available."
pub(crate) fn open_hint(row: &Row) -> String {
    match (&row.installed, &row.latest) {
        (Some(i), Some(l)) => format!("Open {i} without updating. {l} stays available."),
        _ => "Open the installed version without updating.".to_owned(),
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
        item(ui, text("Details"), true, Action::ShowDetails(id.clone()));
        item(ui, text("Choose version"), !row.releases.is_empty() && idle, Action::ChooseVersion(id.clone()));
        item(ui, text("Release notes"), row.notes().is_some(), Action::ShowNotes(id.clone()));
        item(ui, text("Reinstall"), installed && idle, Action::Reinstall(id.clone()));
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

/// 0..=1: how far the hover fade of the widget `ui` adds next has got (it was hovered last frame).
fn next_hover(ui: &Ui) -> f32 {
    let id = ui.next_auto_id();
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered() && r.enabled());
    ui.ctx().animate_bool_with_time(id.with("hover"), hovered, theme::HOVER_FADE)
}

/// ArtCraft's primary button: solid white, dimming a little on hover.
fn solid_button(ui: &mut Ui, text: &str, width: f32) -> egui::Response {
    let t = next_hover(ui);
    ui.add(
        Button::new(theme::button_caps(text).color(theme::BUTTON_SOLID_TEXT))
            .fill(theme::BUTTON_SOLID.gamma_multiply(1.0 - 0.2 * t))
            .stroke(Stroke::NONE)
            .min_size(vec2(width, theme::CONTROL_H)),
    )
}

/// ArtCraft's secondary button: outlined, filling in white (inverted) on hover.
fn outline_button(ui: &mut Ui, text: &str, width: f32) -> egui::Response {
    let t = next_hover(ui);
    ui.add(
        Button::new(theme::button_caps(text).color(theme::TEXT.lerp_to_gamma(theme::BUTTON_SOLID_TEXT, t)))
            .fill(theme::BG.lerp_to_gamma(theme::BUTTON_SOLID, t))
            .stroke(Stroke::new(1.0, theme::BORDER_STRONG.lerp_to_gamma(theme::BUTTON_SOLID, t)))
            .min_size(vec2(width, theme::CONTROL_H)),
    )
}

fn chip(ui: &mut Ui, text: &str, fill: Color32, color: Color32) {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| ui.label(caps(text, 11.0).color(color)));
}

/// Edge-to-edge cards sharing 1px lines, as many columns as fit (ArtCraft's grid).
fn grid(ui: &mut Ui, rows: &[Row], prefs: &LibraryPrefs, visible: &[usize], actions: &mut Vec<Action>) {
    // Explicit rows: `horizontal_wrapped` doesn't wrap framed cards and centres them unevenly.
    let width = ui.available_width();
    let columns = ((width / CARD_MIN_WIDTH).floor() as usize).max(1);
    // Neighbours overlap by one point so they share a hairline.
    let card_width = ((width + columns as f32 - 1.0) / columns as f32).floor();
    ui.spacing_mut().item_spacing = vec2(-1.0, -1.0);
    for chunk in visible.chunks(columns) {
        ui.horizontal(|ui| {
            for &i in chunk {
                card(ui, &rows[i], prefs, actions, card_width);
            }
        });
    }
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    ui.add_space(8.0);
}

fn card(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>, width: f32) {
    faded_if_hidden(ui, row, prefs, |ui| card_inner(ui, row, prefs, actions, width));
}

/// One card, as ArtCraft 0.20.8 draws it. On hover, over `theme::CARD_FADE`: a faint wash of the
/// app's colour, a 2px rule in that colour wiping in from the left along the top, and the icon
/// rising 4px over a soft black shadow. The card itself stays put and nothing glows. An app that
/// isn't installed is drawn in greys until the pointer is over it.
fn card_inner(ui: &mut Ui, row: &Row, prefs: &LibraryPrefs, actions: &mut Vec<Action>, width: f32) {
    // Clicks the buttons inside don't take open the app's details.
    let (rect, response) = ui.allocate_exact_size(vec2(width, CARD_HEIGHT), Sense::click());
    // A click that only closes an open ⋯ menu doesn't open the details too.
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !egui::Popup::is_any_open(ui.ctx()) {
        actions.push(Action::ShowDetails(row.app.id.clone()));
    }
    // The grid lays cards out overlapping; their contents use the normal spacing.
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    let hovered = ui.rect_contains_pointer(rect);
    let t = ui.ctx().animate_bool_with_time(ui.scope_id().with(("card-hover", &row.app.id)), hovered, theme::CARD_FADE);
    let installed = row.installed.is_some();
    let app_colour = theme::app_color(row.app.color);
    let accent = if installed { app_colour } else { theme::TEXT_MUTED.lerp_to_gamma(app_colour, t) };
    let painter = ui.painter().clone();

    painter.rect(rect, 0.0, theme::BG.lerp_to_gamma(app_colour, 0.05 * t), theme::border(), egui::StrokeKind::Inside);
    if t > 0.0 {
        let inside = rect.shrink(1.0);
        painter.rect_filled(Rect::from_min_size(inside.min, vec2(inside.width() * t, 2.0)), 0.0, accent);
    }

    // Top strip: version in the app's colour · GITHUB ↗.
    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), CARD_STRIP));
    painter.hline(strip.x_range(), strip.bottom() - 0.5, theme::border());
    let clip = rect.intersect(ui.clip_rect());
    in_card(
        ui,
        (&row.app.id, "strip"),
        strip.shrink2(vec2(CARD_PAD, 0.0)),
        Layout::left_to_right(Align::Center),
        clip,
        |ui| {
            card_version(ui, row, app_colour);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let url = format!("https://github.com/{}", row.app.repo);
                let hover = next_hover(ui);
                let colour = theme::TEXT_MUTED.lerp_to_gamma(theme::TEXT_STRONG, hover);
                let link = ui
                    .add(Button::new(caps("GitHub ↗", theme::HUD_SIZE).color(colour)).frame(false))
                    .on_hover_text(&url)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if link.clicked() {
                    actions.push(Action::OpenUrl(url));
                }
            });
        },
    );

    // Body: icon beside name and "By Publisher"; the tagline under both, full width; then status;
    // actions at the bottom.
    let body = Rect::from_min_max(
        egui::pos2(rect.left() + CARD_PAD, strip.bottom() + 18.0),
        rect.max - vec2(CARD_PAD, CARD_PAD),
    );
    let name_size = 22.0;
    let tagline_size = 13.5;
    let meta_size = 13.0;
    in_card(ui, (&row.app.id, "body"), body, Layout::top_down(Align::Min), clip, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            let (slot, _) = ui.allocate_exact_size(vec2(CARD_ICON, CARD_ICON), Sense::hover());
            let icon = slot.translate(vec2(0.0, -4.0 * t));
            ui.painter().add(
                egui::Shadow { offset: [0, 6], blur: 14, spread: 0, color: Color32::from_black_alpha(71) }
                    .as_shape(icon.shrink(4.0), CornerRadius::same(12)),
            );
            let fill = if installed { app_colour } else { grey(app_colour).lerp_to_gamma(app_colour, t) };
            paint_app_icon(ui, row, icon, fill);
            ui.add_space(6.0);
            let publisher = publisher_name(&row.app.publisher);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let by_h = if publisher.is_some() { meta_size * 1.3 + 4.0 } else { 0.0 };
                ui.add_space(((CARD_ICON - name_size * 1.25 - by_h) / 2.0).max(0.0));
                ui.add(
                    egui::Label::new(theme::app_name(
                        &row.app.name,
                        name_size,
                        theme::TEXT_STRONG,
                        theme::app_color(row.app.color),
                    ))
                    .truncate(),
                );
                if let Some(publisher) = publisher {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new("By").size(meta_size).color(theme::TEXT_MUTED));
                        ui.add(
                            egui::Label::new(
                                RichText::new(publisher).size(meta_size).strong().color(theme::TEXT_STRONG),
                            )
                            .truncate(),
                        );
                    });
                }
            });
        });
        // Under the icon and name, so it can use the card's full width (two lines at most).
        if !row.app.tagline.is_empty() {
            ui.add_space(8.0);
            let mut job = egui::text::LayoutJob::single_section(
                row.app.tagline.clone(),
                egui::TextFormat {
                    font_id: FontId::proportional(tagline_size),
                    color: theme::TEXT_MUTED,
                    ..Default::default()
                },
            );
            job.wrap = egui::text::TextWrapping {
                max_rows: 2,
                ..egui::text::TextWrapping::wrap_at_width(ui.available_width())
            };
            ui.add(egui::Label::new(job));
        }
        ui.add_space(10.0);
        let status = row.status();
        let pinned = prefs.is_pinned(&row.app.id);
        let hidden = prefs.is_hidden(&row.app.id);
        if status != Status::Installed || pinned || hidden || row.preview {
            ui.horizontal(|ui| {
                if status != Status::Installed {
                    status_badge(ui, status);
                }
                if row.preview {
                    badge(ui, "Preview", theme::BADGE_UPDATE);
                }
                if pinned {
                    badge(ui, "Pinned", theme::TEXT_MUTED);
                }
                if hidden {
                    badge(ui, "Hidden", theme::TEXT_MUTED);
                }
            });
        }
        if let Some(note) = &row.note {
            ui.add(egui::Label::new(RichText::new(note).size(12.0).color(theme::TEXT_MUTED)).truncate());
        }
    });
    let actions_rect = Rect::from_min_size(
        egui::pos2(body.left(), body.bottom() - theme::CONTROL_H),
        vec2(body.width(), theme::CONTROL_H),
    );
    in_card(ui, (&row.app.id, "actions"), actions_rect, Layout::left_to_right(Align::Center), clip, |ui| {
        row_actions(ui, row, prefs, actions, body.width() - theme::CONTROL_H - 8.0)
    });
}

/// A part of a card in `rect`, detached from the layout and clipped to the card (`clip`), so
/// content wider than the card is cut off instead of pushing the cards after it to the right.
fn in_card(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    rect: Rect,
    layout: Layout,
    clip: Rect,
    add: impl FnOnce(&mut Ui),
) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect).layout(layout));
    child.set_clip_rect(clip);
    add(&mut child);
}

/// `colour` as a grey of the same lightness: an app that isn't installed, until hovered.
fn grey(colour: Color32) -> Color32 {
    let l = (0.299 * colour.r() as f32 + 0.587 * colour.g() as f32 + 0.114 * colour.b() as f32).round() as u8;
    Color32::from_gray(l)
}

/// The strip's version, in the app's colour: `V0.1.0`, `0.1.0 → 0.2.0` when there's an update (only
/// the new one in colour), `V0.2.0` for the release Install would fetch. Hovering it shows when that
/// release was published.
fn card_version(ui: &mut Ui, row: &Row, accent: Color32) {
    let label = |ui: &mut Ui, text: String, colour: Color32| {
        ui.add(egui::Label::new(caps(&text, theme::HUD_SIZE).color(colour)).selectable(false).sense(Sense::hover()))
    };
    ui.spacing_mut().item_spacing.x = 0.0;
    let version = match (&row.installed, &row.latest) {
        (Some(i), Some(l)) if l > i => {
            let old = label(ui, format!("{i} → "), theme::TEXT_MUTED);
            old.union(label(ui, l.to_string(), accent))
        }
        (Some(i), _) | (None, Some(i)) => label(ui, format!("v{i}"), accent),
        (None, None) => label(ui, "—".to_owned(), theme::TEXT_MUTED),
    };
    if !row.released.is_empty() {
        version.on_hover_text(format!("Last updated: {}", row.released));
    }
    ui.spacing_mut().item_spacing.x = 8.0;
}

/// The publisher's name, or nothing for no publisher.
fn publisher_name(publisher: &str) -> Option<&str> {
    let publisher = publisher.trim();
    (!publisher.is_empty()).then_some(publisher)
}

fn dialogs(ctx: &egui::Context, app: &mut LauncherApp, actions: &mut Vec<Action>) {
    let Some(dialog) = app.dialog.clone() else { return };
    let name = |id: &str| app.rows.iter().find(|r| r.app.id == id).map(|r| r.app.name.clone());
    let mut keep_open = true;
    let window = |title: String| {
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .fade_in(true)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
    };
    match dialog {
        Dialog::Details(id) => {
            if !details(ctx, app, &id, actions) {
                keep_open = false;
            }
        }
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
                    Some(u) => ("Forge Launcher".to_owned(), u.version.to_string(), u.notes.clone()),
                    None => ("Forge Launcher".to_owned(), String::new(), String::new()),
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
        Dialog::InstallFolder { id, version, folder } => {
            let title = name(&id).unwrap_or_else(|| id.clone());
            let default = app.default_install_dir();
            let accent =
                app.rows.iter().find(|r| r.app.id == id).map_or(theme::TEXT_STRONG, |r| theme::app_color(r.app.color));
            let (open, folder) = install_folder(ctx, &title, accent, &id, &version, folder, &default, actions);
            if !open {
                keep_open = false;
            } else if let Some(Dialog::InstallFolder { folder: stored, .. }) = &mut app.dialog {
                *stored = folder;
            }
        }
        Dialog::Settings => {
            let mut done = false;
            window("Settings".to_owned()).open(&mut keep_open).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(
                    caps(&format!("Forge Launcher {}", suite_native::LAUNCHER_VERSION), 11.0).color(theme::TEXT_MUTED),
                );
                ui.add_space(10.0);
                Frame::new().stroke(theme::border()).inner_margin(Margin::same(14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(caps("Updates", 11.0).color(theme::TEXT_MUTED));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Launcher version");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(mono(format!("v{}", suite_native::LAUNCHER_VERSION), 14.0));
                        });
                    });
                    ui.add_space(6.0);
                    let (note, color) = launcher_check_note(app);
                    ui.label(RichText::new(note).color(color));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let updating = matches!(
                            app.launcher_update.as_ref().map(|u| &u.state),
                            Some(UpdateState::Working(_) | UpdateState::Ready(_))
                        );
                        let checking = app.launcher_check == LauncherCheck::Checking;
                        let label = if checking { "Checking…" } else { "Check for updates" };
                        let check = ui.add_enabled(
                            !checking && !updating,
                            Button::new(caps(label, 11.0)).fill(Color32::TRANSPARENT).min_size(vec2(0.0, 32.0)),
                        );
                        if check.clicked() {
                            actions.push(Action::CheckLauncher);
                        }
                        if let Some(update) = &app.launcher_update
                            && matches!(update.state, UpdateState::Available | UpdateState::Failed(_))
                            && solid_button(ui, &format!("Update to {}", update.version), 0.0).clicked()
                        {
                            actions.push(Action::LauncherUpdate);
                        }
                    });
                });
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if solid_button(ui, "Done", 100.0).clicked() {
                        done = true;
                    }
                });
            });
            if done {
                keep_open = false;
            }
        }
    }
    if !keep_open {
        app.dialog = None;
    }
}

/// ArtCraft's install dialog: where a first install goes. Returns (still open, folder text).
#[allow(clippy::too_many_arguments)]
fn install_folder(
    ctx: &egui::Context,
    title: &str,
    accent: Color32,
    id: &str,
    version: &semver::Version,
    mut folder: String,
    default: &std::path::Path,
    actions: &mut Vec<Action>,
) -> (bool, String) {
    let mut open = true;
    let parsed = crate::model::parse_install_folder(&folder, default);
    let modal = egui::Modal::new(egui::Id::unique("install-folder"))
        .backdrop_color(Color32::from_black_alpha(170))
        .frame(
            Frame::new().fill(theme::BG).stroke(Stroke::new(1.0, theme::BORDER_STRONG)).inner_margin(Margin::same(36)),
        )
        .show(ctx, |ui| {
            ui.set_width(620.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
            ui.label(theme::app_name(title, 30.0, theme::TEXT_STRONG, accent));
            ui.label(caps("Install folder", theme::HUD_SIZE + 2.0).color(theme::TEXT_MUTED));
            ui.add_space(18.0);
            ui.label(RichText::new("Install folder").size(16.0).color(theme::TEXT));
            ui.add(
                TextEdit::singleline(&mut folder)
                    .font(FontId::proportional(16.0))
                    .margin(Margin::symmetric(14, 10))
                    .background_color(theme::SUNKEN)
                    .desired_width(f32::INFINITY),
            );
            match &parsed {
                Ok(chosen) => {
                    let base = chosen.as_deref().unwrap_or(default);
                    ui.label(RichText::new("Apps are placed inside this folder.").size(15.0).color(theme::TEXT));
                    ui.label(
                        RichText::new(format!("{title} {version} goes in {}", base.join(id).display()))
                            .color(theme::TEXT_MUTED),
                    );
                }
                Err(why) => {
                    ui.label(RichText::new(*why).size(15.0).color(theme::DANGER));
                }
            }
            ui.horizontal(|ui| {
                if outline_button(ui, "Browse…", 150.0).clicked() {
                    actions.push(Action::BrowseInstallFolder);
                }
                if outline_button(ui, "Use default", 180.0).clicked() {
                    folder = default.display().to_string();
                }
            });
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let install = ui.add_enabled_ui(parsed.is_ok(), |ui| solid_button(ui, "Install", 150.0)).inner;
                if install.clicked() {
                    actions.push(Action::InstallInto {
                        id: id.to_owned(),
                        version: version.clone(),
                        folder: folder.clone(),
                    });
                    open = false;
                }
                if outline_button(ui, "Cancel", 135.0).clicked() {
                    open = false;
                }
            });
        });
    if modal.should_close() {
        open = false;
    }
    (open, folder)
}

/// Widest the details modal gets; it fills the window below that, less a margin.
const DETAILS_MAX_WIDTH: f32 = 1180.0;
const DETAILS_ICON: f32 = 120.0;
const DETAILS_ACTIONS: f32 = 330.0;

/// An app's details, opened by clicking its card or row: icon, name, tagline, versions and
/// actions, links; then the description and numbered features beside the latest release.
/// ‹ › (or the arrow keys) step through the apps as the library shows them. False once closed.
fn details(ctx: &egui::Context, app: &mut LauncherApp, id: &str, actions: &mut Vec<Action>) -> bool {
    let Some(index) = app.rows.iter().position(|r| r.app.id == id) else { return false };
    let visible = display_order(&app.rows, &app.prefs, app.show_hidden, &app.search);
    let here = visible.iter().position(|&i| i == index);
    let neighbour = |delta: isize| -> Option<String> {
        let at = usize::try_from(here? as isize + delta).ok()?;
        visible.get(at).map(|&i| app.rows[i].app.id.clone())
    };
    let (prev, next) = (neighbour(-1), neighbour(1));
    let row = &app.rows[index];
    let prefs = &app.prefs;
    let screen = ctx.content_rect();
    let size = vec2((screen.width() - 80.0).clamp(560.0, DETAILS_MAX_WIDTH), (screen.height() - 60.0).max(420.0));
    let accent = theme::app_color(row.app.color);
    let mut close = false;
    let mut go: Option<String> = None;

    let modal = egui::Modal::new(egui::Id::unique("app-details"))
        .backdrop_color(Color32::from_black_alpha(170))
        .frame(Frame::new().fill(theme::BG).stroke(theme::border()))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

            // Header, washed in the app's colour, with a rule in that colour along the top.
            let header = Frame::new()
                .fill(theme::BG.lerp_to_gamma(accent, 0.10))
                .inner_margin(Margin::symmetric(28, 22))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(caps("App details", theme::HUD_SIZE).color(theme::TEXT_MUTED));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icons::button(ui, Icon::Close, 34.0, false, true).on_hover_text("Close").clicked() {
                                close = true;
                            }
                            let step = |ui: &mut Ui, icon: Icon, target: &Option<String>, hint: &str| {
                                ui.add_enabled_ui(target.is_some(), |ui| icons::button(ui, icon, 34.0, false, true))
                                    .inner
                                    .on_hover_text(hint)
                                    .clicked()
                            };
                            if step(ui, Icon::ChevronRight, &next, "Next app") {
                                go.clone_from(&next);
                            }
                            if step(ui, Icon::ChevronLeft, &prev, "Previous app") {
                                go.clone_from(&prev);
                            }
                        });
                    });
                    ui.add_space(12.0);
                    ui.horizontal_top(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(DETAILS_ICON, DETAILS_ICON), Sense::hover());
                        paint_app_icon(ui, row, rect, accent);
                        ui.add_space(16.0);
                        let text_width = (ui.available_width() - DETAILS_ACTIONS - 24.0).max(200.0);
                        ui.vertical(|ui| {
                            ui.set_width(text_width);
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(theme::app_name(&row.app.name, 40.0, theme::TEXT_STRONG, accent))
                                    .truncate(),
                            );
                            if !row.app.tagline.is_empty() {
                                ui.label(RichText::new(&row.app.tagline).size(17.0).color(theme::TEXT));
                            }
                            ui.label(RichText::new(version_summary(row)).size(14.0).color(theme::TEXT_MUTED));
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.add_space(46.0);
                            ui.allocate_ui_with_layout(
                                vec2(DETAILS_ACTIONS, theme::CONTROL_H),
                                Layout::left_to_right(Align::Center),
                                |ui| row_actions(ui, row, prefs, actions, DETAILS_ACTIONS - theme::CONTROL_H - 8.0),
                            );
                        });
                    });
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        let mut link = |ui: &mut Ui, label: &str, url: String| {
                            if outline_button(ui, label, 0.0).on_hover_text(&url).clicked() {
                                actions.push(Action::OpenUrl(url));
                            }
                        };
                        if let Some(url) = &row.app.website {
                            link(ui, "Website ↗", url.clone());
                        }
                        link(ui, "GitHub ↗", format!("https://github.com/{}", row.app.repo));
                        link(ui, "Releases ↗", format!("https://github.com/{}/releases", row.app.repo));
                    });
                });
            let top = header.response.rect;
            ui.painter().rect_filled(Rect::from_min_size(top.min, vec2(top.width(), 2.0)), 0.0, accent);
            ui.painter().hline(top.x_range(), top.bottom(), theme::border());

            // Body: description and features | latest release.
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                Frame::new().inner_margin(Margin::symmetric(28, 26)).show(ui, |ui| {
                    let total = ui.available_width();
                    let gap = 40.0;
                    let left = ((total - gap) * 0.6).floor();
                    let right = total - gap - left;
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(left);
                            details_about(ui, row);
                        });
                        ui.add_space(gap - ui.spacing().item_spacing.x);
                        ui.vertical(|ui| {
                            ui.set_width(right);
                            let number = if row.app.features.is_empty() { 1 } else { 2 };
                            details_release(ui, row, number);
                        });
                    });
                });
            });
        });

    let keys = ctx.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
    if go.is_none() && !modal.any_popup_open {
        go = match keys {
            (true, false) => prev,
            (false, true) => next,
            _ => None,
        };
    }
    if close || modal.should_close() {
        return false;
    }
    if let Some(other) = go {
        app.dialog = Some(Dialog::Details(other));
    }
    true
}

/// "0.62.0 installed → 0.63.0 released · Dec 13, 2026", or why there's nothing to install.
fn version_summary(row: &Row) -> String {
    let date = if row.released == "—" { String::new() } else { format!(" · {}", row.released) };
    let preview = if row.preview { " (preview)" } else { "" };
    match (&row.installed, &row.latest) {
        (Some(i), Some(l)) if l > i => format!("{i} installed → {l}{preview} released{date}"),
        (Some(i), _) => format!("{i} installed{date}"),
        (None, Some(l)) => format!("{l}{preview} released{date}"),
        (None, None) => row.note.clone().unwrap_or_else(|| "Checking releases…".to_owned()),
    }
}

/// "01 / FEATURES"
fn section_title(ui: &mut Ui, number: usize, title: &str) {
    ui.label(caps(&format!("{number:02} / {title}"), theme::HUD_SIZE).color(theme::TEXT_MUTED));
    ui.add_space(14.0);
}

/// Left column: the description, then the numbered features.
fn details_about(ui: &mut Ui, row: &Row) {
    if !row.app.description.is_empty() {
        ui.label(RichText::new(&row.app.description).size(15.0).color(theme::TEXT));
        ui.add_space(26.0);
    }
    if row.app.features.is_empty() {
        if row.app.description.is_empty() {
            ui.label(
                RichText::new(
                    "No description yet. The app's repo can add `description` and `features` to its launcher-entry.json.",
                )
                .color(theme::TEXT_MUTED),
            );
        }
        return;
    }
    section_title(ui, 1, "Features");
    ui.spacing_mut().item_spacing.y = 10.0;
    for (i, feature) in row.app.features.iter().enumerate() {
        Frame::new().stroke(theme::border()).inner_margin(Margin::same(18)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(mono(format!("{:02}", i + 1), 12.0).color(theme::ACCENT_INK));
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&feature.title).size(16.0).family(theme::semibold()).color(theme::TEXT_STRONG),
                    );
                    if !feature.text.is_empty() {
                        ui.label(RichText::new(&feature.text).size(14.0).color(theme::TEXT_MUTED));
                    }
                });
            });
        });
    }
}

/// Right column: version, date, download size and platforms of the newest installable release
/// (else the newest release), then its notes.
fn details_release(ui: &mut Ui, row: &Row, number: usize) {
    section_title(ui, number, "Latest release");
    let Some(info) = row.notes() else {
        let text = row.note.as_deref().unwrap_or("Checking releases…");
        ui.label(RichText::new(text).color(theme::TEXT_MUTED));
        return;
    };
    let platforms = if row.app.platforms.is_empty() { "Windows".to_owned() } else { row.app.platforms.join(", ") };
    let version = if info.prerelease { format!("{} (preview)", info.version) } else { info.version.to_string() };
    let published = if info.published.is_empty() { "—".to_owned() } else { info.published.clone() };
    let size = if info.size > 0 { human_size(info.size) } else { "—".to_owned() };
    let tile_width = ((ui.available_width() - 12.0) / 2.0).floor();
    let tile = |ui: &mut Ui, label: &str, value: &str| {
        Frame::new().stroke(theme::border()).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.set_width(tile_width - 32.0);
            ui.label(caps(label, theme::HUD_SIZE).color(theme::TEXT_MUTED));
            ui.label(RichText::new(value).size(15.0).color(theme::TEXT));
        });
    };
    ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
    ui.horizontal_top(|ui| {
        tile(ui, "Version", &version);
        tile(ui, "Released", &published);
    });
    ui.horizontal_top(|ui| {
        tile(ui, "Download", &size);
        tile(ui, "Platforms", &platforms);
    });
    ui.add_space(14.0);
    if let Some(issue) = &info.issue {
        ui.label(RichText::new(format!("Can't be installed: {issue}.")).color(theme::BADGE_UPDATE));
        ui.add_space(6.0);
    }
    let notes = info.notes.trim();
    if notes.is_empty() {
        ui.label(RichText::new("No notes were published with this release.").color(theme::TEXT_MUTED));
    } else {
        ui.label(RichText::new(notes).size(14.0).color(theme::TEXT));
    }
}

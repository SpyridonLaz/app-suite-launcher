//! The launcher window: update banner, toolbar, and the app library as a list or a grid.
//! Runs on mock data until the native side (network, install) exists.

mod icons;
pub mod mock;
pub mod model;
pub mod theme;
mod view;

use serde::{Deserialize, Serialize};

use crate::mock::SimulatedQueue;
use crate::model::{LibraryPrefs, Row};

const STORAGE_KEY: &str = "app-suite-launcher.ui";
/// Simulated install speed: a full bar in about 2.5 s.
const MOCK_PROGRESS_PER_SECOND: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewMode {
    #[default]
    List,
    Grid,
}

/// Settings kept between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Persisted {
    view: ViewMode,
    prefs: LibraryPrefs,
}

/// A one-shot request from the UI, handled after drawing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    Queue(String),
    QueueAllUpdates,
    Cancel(String),
    Open(String),
    Reinstall(String),
    ChooseVersion(String),
    ShowNotes(String),
    EditLaunchOptions(String),
    SaveLaunchOptions(String, String),
    ShowInExplorer(String),
    AskUninstall(String),
    Uninstall(String),
    OpenUrl(String),
    TogglePin(String),
    ToggleHidden(String),
    Refresh,
    LauncherUpdate,
}

/// The one dialog that can be open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Dialog {
    Notes(String),
    ConfirmUninstall(String),
    LaunchOptions { id: String, text: String },
}

pub struct LauncherApp {
    rows: Vec<Row>,
    queue: SimulatedQueue,
    prefs: LibraryPrefs,
    search: String,
    view: ViewMode,
    show_hidden: bool,
    /// Newer launcher version offered in the banner (mock), until dismissed.
    launcher_update: Option<String>,
    dialog: Option<Dialog>,
    /// One-line feedback at the bottom.
    status_line: String,
}

impl LauncherApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let persisted: Persisted = cc.storage.and_then(|s| eframe::get_value(s, STORAGE_KEY)).unwrap_or_default();
        Self {
            rows: mock::rows(),
            queue: SimulatedQueue::default(),
            prefs: persisted.prefs,
            search: String::new(),
            view: persisted.view,
            show_hidden: false,
            launcher_update: Some("0.2.0".to_owned()),
            dialog: None,
            status_line: "Mock data — nothing is downloaded or installed yet.".to_owned(),
        }
    }

    fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.app.id == id)
    }

    fn name(&self, id: &str) -> String {
        self.row(id).map_or_else(|| id.to_owned(), |r| r.app.name.clone())
    }

    fn handle(&mut self, action: Action) {
        match action {
            Action::Queue(id) => {
                self.queue.enqueue(&mut self.rows, &id);
            }
            Action::QueueAllUpdates => {
                let ids: Vec<String> = self
                    .rows
                    .iter()
                    .filter(|r| r.job.is_none() && r.status() == model::Status::UpdateAvailable)
                    .map(|r| r.app.id.clone())
                    .collect();
                for id in ids {
                    self.queue.enqueue(&mut self.rows, &id);
                }
            }
            Action::Cancel(id) => self.queue.cancel(&mut self.rows, &id),
            Action::Reinstall(id) => {
                if self.queue.enqueue_reinstall(&mut self.rows, &id) {
                    self.status_line = format!("Downloading {} again (mock).", self.name(&id));
                }
            }
            Action::Open(id) => {
                if let Some(row) = self.row(&id) {
                    // Its files may be being replaced; starting it now could run a half-written copy.
                    if row.job.is_some() {
                        self.status_line = format!("{} is being installed — open it when that finishes.", row.app.name);
                        return;
                    }
                    let args = self.prefs.launch_args.get(&id).map(|a| format!(" {a}")).unwrap_or_default();
                    self.status_line = format!("Would start {}{args} — not wired yet.", row.app.exe);
                }
            }
            Action::ChooseVersion(id) => {
                self.status_line =
                    format!("Choose version for {} needs the release list (network layer) — later.", self.name(&id));
            }
            Action::ShowNotes(id) => self.dialog = Some(Dialog::Notes(id)),
            Action::EditLaunchOptions(id) => {
                let text = self.prefs.launch_args.get(&id).cloned().unwrap_or_default();
                self.dialog = Some(Dialog::LaunchOptions { id, text });
            }
            Action::SaveLaunchOptions(id, text) => {
                self.prefs.set_launch_args(&id, &text);
                self.status_line = format!("Launch options saved for {}.", self.name(&id));
            }
            Action::ShowInExplorer(id) => {
                self.status_line = format!("Would open %LOCALAPPDATA%\\AppSuite\\apps\\{id} — not wired yet.");
            }
            Action::AskUninstall(id) => self.dialog = Some(Dialog::ConfirmUninstall(id)),
            Action::Uninstall(id) => {
                let name = self.name(&id);
                // The dialog isn't modal, so a job may have started (e.g. UPDATE ALL) since it opened.
                match self.rows.iter_mut().find(|r| r.app.id == id) {
                    Some(row) if row.job.is_some() => {
                        self.status_line =
                            format!("{name} wasn't uninstalled: it is being installed. Try again when that finishes.");
                    }
                    Some(row) if row.installed.is_some() => {
                        row.installed = None;
                        self.status_line = format!("{name} uninstalled (mock).");
                    }
                    _ => {}
                }
            }
            // The browser is opened in `ui()`, which has the egui context.
            Action::OpenUrl(url) => self.status_line = format!("Opened {url} in your browser."),
            Action::TogglePin(id) => {
                let pinned = self.prefs.toggle_pin(&id);
                self.status_line = format!("{} {}.", self.name(&id), if pinned { "pinned to top" } else { "unpinned" });
            }
            Action::ToggleHidden(id) => {
                let hidden = self.prefs.toggle_hidden(&id);
                self.status_line = if hidden {
                    format!("{} hidden. Use “Hidden” in the toolbar to see it again.", self.name(&id))
                } else {
                    format!("{} is shown again.", self.name(&id))
                };
            }
            Action::Refresh => self.status_line = "Checked for updates (mock).".to_owned(),
            Action::LauncherUpdate => {
                self.status_line = "Launcher self-update is not wired yet.".to_owned();
                self.launcher_update = None;
            }
        }
    }
}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        if self.queue.tick(&mut self.rows, dt, MOCK_PROGRESS_PER_SECOND) {
            ui.ctx().request_repaint();
        }

        let mut actions = Vec::new();
        view::draw(ui, self, &mut actions);
        for action in actions {
            if let Action::OpenUrl(url) = &action {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            self.handle(action);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, &Persisted { view: self.view, prefs: self.prefs.clone() });
    }
}

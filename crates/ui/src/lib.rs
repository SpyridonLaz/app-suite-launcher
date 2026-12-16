//! The launcher window: update banner, toolbar, and the app library as a list or a grid.
//! All data comes from `suite_native::Backend` (catalog, releases, installs, sign-in).

mod icons;
pub mod model;
pub mod queue;
pub mod theme;
mod view;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use semver::Version;
use serde::{Deserialize, Serialize};
use suite_core::AppEntry;
use suite_native::{Backend, Command, Event, LAUNCHER_VERSION, Paths, Stage};

use crate::model::{AppIcon, LibraryPrefs, Row};
use crate::queue::{Cancelled, InstallQueue};

const STORAGE_KEY: &str = "app-suite-launcher.ui";
pub(crate) const LAUNCHER_RELEASES: &str = "https://github.com/SpyridonLaz/app-suite-launcher/releases/latest";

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
    QueueVersion(String, Version),
    /// "Browse…" in the install-folder dialog (needs the window, so it runs in `ui()`).
    BrowseInstallFolder,
    /// "Install" in the install-folder dialog: `folder` is its text, as typed or picked.
    InstallInto {
        id: String,
        version: Version,
        folder: String,
    },
    QueueAllUpdates,
    Cancel(String),
    Open(String),
    Reinstall(String),
    ChooseVersion(String),
    ShowNotes(String),
    /// Open the app's details (a click on its card or row).
    ShowDetails(String),
    EditLaunchOptions(String),
    SaveLaunchOptions(String, String),
    ShowInExplorer(String),
    AskUninstall(String),
    Uninstall(String),
    OpenUrl(String),
    TogglePin(String),
    ToggleHidden(String),
    Refresh,
    /// Download the newer launcher and swap it in for the next start.
    LauncherUpdate,
    /// Start the updated launcher and close this one.
    RestartLauncher,
    /// Look for a newer launcher release now ("Check for updates" in Settings).
    CheckLauncher,
    OpenSettings,
    SignIn,
    CancelSignIn,
    SignOut,
}

/// The one dialog that can be open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Dialog {
    Details(String),
    Notes(String),
    Versions(String),
    ConfirmUninstall(String),
    LaunchOptions {
        id: String,
        text: String,
    },
    /// Where to put an app's first install; `folder` is the text field.
    InstallFolder {
        id: String,
        version: Version,
        folder: String,
    },
    Settings,
}

/// The last "Check for updates" asked from Settings. A newer release found shows as `launcher_update`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum LauncherCheck {
    #[default]
    NotChecked,
    Checking,
    UpToDate,
    Failed(String),
}

/// GitHub sign-in, shown in the title bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Account {
    SignedOut,
    /// Waiting for the user to enter `code` at `uri`.
    Pending {
        code: String,
        uri: String,
    },
    SignedIn(String),
}

/// A newer launcher release, and how far updating to it got.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LauncherUpdate {
    pub version: Version,
    pub notes: String,
    pub state: UpdateState,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum UpdateState {
    Available,
    /// 0.0..=1.0 over download, check and unpack.
    Working(f32),
    /// Swapped in; runs from the next start. The path is the exe to start for "Restart now".
    Ready(std::path::PathBuf),
    Failed(String),
}

pub struct LauncherApp {
    rows: Vec<Row>,
    queue: InstallQueue,
    backend: Backend,
    events: Receiver<Event>,
    prefs: LibraryPrefs,
    search: String,
    view: ViewMode,
    show_hidden: bool,
    launcher_update: Option<LauncherUpdate>,
    launcher_check: LauncherCheck,
    account: Account,
    dialog: Option<Dialog>,
    /// One-line feedback at the bottom.
    status_line: String,
    /// The catalog hasn't arrived yet.
    loading: bool,
    /// When the app list last arrived (footer: "Checked 3 min ago").
    last_checked: Option<std::time::Instant>,
    /// Icons that arrived since the last frame, decoded where a `Context` is at hand.
    pending_icons: Vec<(String, Arc<[u8]>)>,
    /// Folder picked for a queued first install, handed to the backend when the job starts.
    install_folders: HashMap<String, PathBuf>,
    /// With a tray icon: closing the window hides it, unless this flag says the user chose Quit.
    close_to_tray: Option<Arc<AtomicBool>>,
    /// Tray → Quit was chosen once while busy; the next Quit exits anyway.
    quit_warned: bool,
}

/// Whether a close request should only hide the window: there is a tray icon to bring it back,
/// and the user didn't choose Quit (or Restart).
pub fn hide_instead_of_close(close_to_tray: Option<&AtomicBool>) -> bool {
    close_to_tray.is_some_and(|quit| !quit.load(Ordering::SeqCst))
}

impl LauncherApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_tray(cc, None)
    }

    /// With `quit`: a tray icon exists, so closing the window hides it; setting `quit` (tray →
    /// Quit) makes the next close real.
    pub fn with_tray(cc: &eframe::CreationContext<'_>, quit: Option<Arc<AtomicBool>>) -> Self {
        theme::apply(&cc.egui_ctx);
        let persisted: Persisted = cc.storage.and_then(|s| eframe::get_value(s, STORAGE_KEY)).unwrap_or_default();
        // Leftovers of an earlier self-update (`.old`, `.new` next to the exe).
        if let Ok(exe) = std::env::current_exe() {
            suite_native::self_update::cleanup(&exe);
        }
        let paths = Paths::from_env().unwrap_or_else(|| Paths::at(std::env::temp_dir().join("AppSuite")));
        let ctx = cc.egui_ctx.clone();
        let (backend, events) = Backend::start(paths, move || ctx.request_repaint());
        let account = if backend.is_signed_in() { Account::SignedIn(String::new()) } else { Account::SignedOut };
        Self {
            rows: Vec::new(),
            queue: InstallQueue::default(),
            backend,
            events,
            prefs: persisted.prefs,
            search: String::new(),
            view: persisted.view,
            show_hidden: false,
            launcher_update: None,
            launcher_check: LauncherCheck::NotChecked,
            account,
            dialog: None,
            status_line: "Loading the app list…".to_owned(),
            loading: true,
            last_checked: None,
            pending_icons: Vec::new(),
            install_folders: HashMap::new(),
            close_to_tray: quit,
            quit_warned: false,
        }
    }

    /// An app install is queued or running (closing the window would kill it).
    pub(crate) fn queue_busy(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Starts the swapped-in exe, then closes this window. If it can't start, this one stays open.
    fn restart(&mut self, ctx: &egui::Context) {
        if self.queue_busy() {
            return;
        }
        let Some(UpdateState::Ready(exe)) = self.launcher_update.as_ref().map(|u| &u.state) else { return };
        // The new launcher waits for this one to exit before claiming the single-instance lock.
        match std::process::Command::new(exe).arg(suite_native::shell::RESTARTED_FLAG).spawn() {
            Ok(_) => {
                if let Some(quit) = &self.close_to_tray {
                    quit.store(true, Ordering::SeqCst);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.status_line = format!("Couldn't restart ({e}). The update starts next time you open the launcher.")
            }
        }
    }

    /// With a tray: a plain close hides the window. Tray → Quit exits, except that the first Quit
    /// while an install or a launcher update is running only warns (and shows the window).
    fn on_close_requested(&mut self, ctx: &egui::Context) {
        let Some(quit) = self.close_to_tray.clone() else { return };
        let updating = matches!(self.launcher_update.as_ref().map(|u| &u.state), Some(UpdateState::Working(_)));
        let busy = self.queue_busy() || updating;
        if !busy {
            // The warning is per job: a later Quit during another install warns again.
            self.quit_warned = false;
        }
        if hide_instead_of_close(Some(&quit)) {
            // Keep running in the tray; installs in progress carry on.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else if busy && !self.quit_warned {
            quit.store(false, Ordering::SeqCst);
            self.quit_warned = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            let job = if self.queue_busy() { "An install" } else { "The launcher update" };
            self.status_line = format!("{job} is still running. Choose Quit again to stop it and exit.");
        }
    }

    /// An update of the launcher is downloading or done (the banner must not be replaced).
    fn launcher_update_busy(&self) -> bool {
        matches!(self.launcher_update.as_ref().map(|u| &u.state), Some(UpdateState::Working(_) | UpdateState::Ready(_)))
    }

    /// Stops offering a launcher update that GitHub no longer lists.
    fn drop_offered_update(&mut self) {
        if matches!(
            self.launcher_update.as_ref().map(|u| &u.state),
            Some(UpdateState::Available | UpdateState::Failed(_))
        ) {
            self.launcher_update = None;
        }
    }

    fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.app.id == id)
    }

    fn name(&self, id: &str) -> String {
        self.row(id).map_or_else(|| id.to_owned(), |r| r.app.name.clone())
    }

    /// The launcher's own `apps\` folder.
    pub(crate) fn default_install_dir(&self) -> PathBuf {
        self.backend.paths().apps_dir()
    }

    /// A first install asks where to put the app; anything already installed stays where it is.
    fn install_or_ask(&mut self, id: String, version: Version) {
        let first = self.row(&id).is_some_and(|r| r.installed.is_none());
        if first {
            let folder = self.prefs.install_dir.clone().unwrap_or_else(|| self.default_install_dir());
            self.dialog = Some(Dialog::InstallFolder { id, version, folder: folder.display().to_string() });
        } else {
            self.enqueue(&id, version);
        }
    }

    /// Queues the job; false when the queue refused it (already queued, or the version isn't offered).
    fn enqueue(&mut self, id: &str, version: Version) -> bool {
        let queued = self.queue.push(&mut self.rows, id, version);
        if queued {
            self.start_next();
        }
        queued
    }

    /// Windows' folder picker for the install dialog, on top of the launcher window. It is modal,
    /// so the launcher waits while it is open.
    fn browse_install_folder(&mut self, window: &eframe::Frame) {
        let Some(Dialog::InstallFolder { id, folder, .. }) = &self.dialog else { return };
        let title = self.name(id);
        let start = PathBuf::from(folder.trim().trim_matches('"'));
        let mut picker = rfd::FileDialog::new().set_title(format!("Install folder for {title}")).set_parent(window);
        if start.is_dir() {
            picker = picker.set_directory(&start);
        }
        if let Some(picked) = picker.pick_folder()
            && let Some(Dialog::InstallFolder { folder, .. }) = &mut self.dialog
        {
            *folder = picked.display().to_string();
        }
    }

    /// Hands the next queued job to the backend, if none is running.
    fn start_next(&mut self) {
        if let Some((id, version)) = self.queue.pump(&mut self.rows) {
            let folder = self.install_folders.remove(&id);
            self.backend.send(Command::Install { id, version, folder });
        }
    }

    fn handle(&mut self, action: Action) {
        match action {
            Action::Queue(id) => {
                if let Some(version) = self.row(&id).filter(|r| r.can_queue()).and_then(|r| r.latest.clone()) {
                    self.install_or_ask(id, version);
                }
            }
            Action::QueueVersion(id, version) => self.install_or_ask(id, version),
            Action::InstallInto { id, version, folder } => {
                let default = self.default_install_dir();
                match model::parse_install_folder(&folder, &default) {
                    Ok(chosen) => {
                        self.prefs.install_dir.clone_from(&chosen);
                        // Picked while the dialog was open: someone may have installed it meanwhile.
                        if self.row(&id).is_some_and(|r| r.installed.is_none() && r.job.is_none()) {
                            match chosen {
                                Some(dir) => {
                                    self.install_folders.insert(id.clone(), dir);
                                }
                                None => {
                                    self.install_folders.remove(&id);
                                }
                            }
                            if !self.enqueue(&id, version.clone()) {
                                self.install_folders.remove(&id);
                                self.status_line =
                                    format!("{} {version} can't be installed right now. Try again.", self.name(&id));
                            }
                        } else {
                            self.status_line = format!("{} is already installed or being installed.", self.name(&id));
                        }
                    }
                    Err(why) => self.status_line = why.to_owned(),
                }
            }
            Action::QueueAllUpdates => {
                let updates: Vec<(String, Version)> = self
                    .rows
                    .iter()
                    .filter(|r| r.job.is_none() && r.status() == model::Status::UpdateAvailable)
                    .filter_map(|r| Some((r.app.id.clone(), r.latest.clone()?)))
                    .collect();
                for (id, version) in updates {
                    self.enqueue(&id, version);
                }
            }
            Action::Cancel(id) => match self.queue.cancel(&mut self.rows, &id) {
                Cancelled::MustStopRunning => {
                    self.backend.send(Command::CancelInstall);
                    self.status_line = format!("Cancelling {}…", self.name(&id));
                }
                Cancelled::Removed => {
                    self.install_folders.remove(&id);
                }
                Cancelled::NotQueued => {}
            },
            Action::Reinstall(id) => {
                let installed = self.row(&id).filter(|r| r.job.is_none()).and_then(|r| r.installed.clone());
                match installed {
                    Some(version) if self.row(&id).is_some_and(|r| r.offers(&version)) => {
                        self.status_line = format!("Reinstalling {} {version}…", self.name(&id));
                        self.enqueue(&id, version);
                    }
                    Some(version) => {
                        self.status_line = format!("{} {version} is no longer offered as a release.", self.name(&id));
                    }
                    None => {}
                }
            }
            Action::Open(id) => {
                if let Some(row) = self.row(&id) {
                    // Its files may be being replaced; starting it now could run a half-written copy.
                    if row.job.is_some() {
                        self.status_line = format!("{} is being installed — open it when that finishes.", row.app.name);
                        return;
                    }
                    let args = self.prefs.launch_args.get(&id).cloned().unwrap_or_default();
                    self.backend.send(Command::Open { id, args });
                }
            }
            Action::ChooseVersion(id) => self.dialog = Some(Dialog::Versions(id)),
            Action::ShowNotes(id) => self.dialog = Some(Dialog::Notes(id)),
            Action::ShowDetails(id) => self.dialog = Some(Dialog::Details(id)),
            Action::EditLaunchOptions(id) => {
                let text = self.prefs.launch_args.get(&id).cloned().unwrap_or_default();
                self.dialog = Some(Dialog::LaunchOptions { id, text });
            }
            Action::SaveLaunchOptions(id, text) => {
                self.prefs.set_launch_args(&id, &text);
                self.status_line = format!("Launch options saved for {}.", self.name(&id));
            }
            Action::ShowInExplorer(id) => self.backend.send(Command::ShowInExplorer(id)),
            Action::AskUninstall(id) => self.dialog = Some(Dialog::ConfirmUninstall(id)),
            Action::Uninstall(id) => {
                let name = self.name(&id);
                // The dialog isn't modal, so a job may have started (e.g. UPDATE ALL) since it opened.
                match self.row(&id) {
                    Some(row) if row.job.is_some() => {
                        self.status_line =
                            format!("{name} wasn't uninstalled: it is being installed. Try again when that finishes.");
                    }
                    Some(row) if row.installed.is_some() => {
                        self.status_line = format!("Uninstalling {name}…");
                        self.backend.send(Command::Uninstall(id));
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
            Action::Refresh => {
                self.status_line = "Checking for updates…".to_owned();
                self.backend.send(Command::RefreshNow);
            }
            Action::LauncherUpdate => {
                if let Some(update) = &mut self.launcher_update {
                    update.state = UpdateState::Working(0.0);
                    self.status_line = format!("Downloading Forge Launcher {}…", update.version);
                    self.backend.send(Command::UpdateLauncher);
                }
            }
            // Handled in `ui()`, which can close the window.
            Action::RestartLauncher => {}
            // Handled in `ui()`, which has the window to put the picker on.
            Action::BrowseInstallFolder => {}
            Action::OpenSettings => self.dialog = Some(Dialog::Settings),
            Action::CheckLauncher => {
                if self.launcher_check != LauncherCheck::Checking {
                    self.launcher_check = LauncherCheck::Checking;
                    self.status_line = "Checking for a newer Forge Launcher…".to_owned();
                    self.backend.send(Command::CheckLauncher);
                }
            }
            Action::SignIn => {
                self.status_line = "Starting GitHub sign-in…".to_owned();
                self.backend.send(Command::SignIn);
            }
            Action::CancelSignIn => {
                self.backend.send(Command::CancelSignIn);
                self.account = Account::SignedOut;
            }
            Action::SignOut => {
                self.backend.send(Command::SignOut);
                self.account = Account::SignedOut;
            }
        }
    }

    /// Applies one backend event. Returns a URL to open in the browser, if any.
    fn apply(&mut self, event: Event) -> Option<String> {
        match event {
            Event::Library { apps, installed, catalog_warning } => {
                self.set_library(apps, &installed);
                self.loading = false;
                // Only a real answer from GitHub counts as "checked" (not the saved or built-in list).
                if catalog_warning.is_none() {
                    self.last_checked = Some(std::time::Instant::now());
                }
                self.status_line = catalog_warning.unwrap_or_else(|| "App list up to date.".to_owned());
            }
            Event::AppInfo { app, icon } => {
                if let Some(row) = self.rows.iter_mut().find(|r| r.app.id == app.id) {
                    row.app = *app;
                    match icon {
                        Some(bytes) => self.pending_icons.push((row.app.id.clone(), bytes)),
                        None => row.icon = None,
                    }
                }
            }
            Event::Releases { id, result } => {
                if let Some(row) = self.rows.iter_mut().find(|r| r.app.id == id) {
                    row.set_releases(result);
                }
            }
            Event::LauncherUpdate { version, notes } => {
                // A newer release supersedes any earlier "latest" or "couldn't check" answer.
                let was_checking = std::mem::take(&mut self.launcher_check) == LauncherCheck::Checking;
                // A refresh mid-update (or after it) mustn't reset the banner.
                let busy = matches!(
                    self.launcher_update.as_ref().map(|u| &u.state),
                    Some(UpdateState::Working(_) | UpdateState::Ready(_))
                );
                if !busy {
                    if was_checking {
                        self.status_line = format!("Forge Launcher {version} is available.");
                    }
                    self.launcher_update = Some(LauncherUpdate { version, notes, state: UpdateState::Available });
                }
            }
            Event::NoLauncherUpdate => self.drop_offered_update(),
            Event::LauncherUpToDate => {
                if self.launcher_update_busy() {
                    // Mid-download: keep "Downloading…"; the running update decides the outcome.
                    self.launcher_check = LauncherCheck::NotChecked;
                    return None;
                }
                self.launcher_check = LauncherCheck::UpToDate;
                // A release offered earlier is gone (withdrawn or made a draft): stop offering it.
                self.drop_offered_update();
                self.status_line = format!("Forge Launcher {LAUNCHER_VERSION} is the latest version.");
            }
            Event::LauncherCheckFailed(error) => {
                self.status_line = format!("Couldn't check for launcher updates: {error}");
                self.launcher_check = LauncherCheck::Failed(error);
            }
            Event::LauncherUpdateProgress { stage, fraction } => {
                if let Some(update) = &mut self.launcher_update {
                    update.state = UpdateState::Working(overall_progress(stage, fraction));
                }
            }
            Event::LauncherUpdateReady { version, exe } => {
                self.status_line =
                    format!("Forge Launcher {version} is installed. It starts next time, or restart now.");
                if let Some(update) = &mut self.launcher_update {
                    update.state = UpdateState::Ready(exe);
                }
            }
            Event::LauncherUpdateFailed(error) => {
                self.status_line = format!("Launcher update failed: {error}");
                if let Some(update) = &mut self.launcher_update {
                    update.state = UpdateState::Failed(error);
                }
            }
            Event::Progress { id, stage, fraction } => {
                self.queue.progress(&mut self.rows, &id, overall_progress(stage, fraction));
            }
            Event::Installed { id, version } => {
                if let Some(row) = self.rows.iter_mut().find(|r| r.app.id == id) {
                    row.installed = Some(version.clone());
                }
                self.status_line = format!("{} {version} installed.", self.name(&id));
                self.queue.finish(&mut self.rows, &id);
                self.start_next();
            }
            Event::InstallFailed { id, error, cancelled } => {
                self.status_line = if cancelled {
                    format!("{}: install cancelled.", self.name(&id))
                } else {
                    format!("{}: {error}", self.name(&id))
                };
                self.queue.finish(&mut self.rows, &id);
                self.start_next();
            }
            Event::Uninstalled { id } => {
                if let Some(row) = self.rows.iter_mut().find(|r| r.app.id == id) {
                    row.installed = None;
                }
                self.status_line = format!("{} uninstalled.", self.name(&id));
            }
            Event::Message(text) => self.status_line = text,
            Event::SignInCode { user_code, verification_uri } => {
                self.status_line = format!("Enter {user_code} on the GitHub page that just opened.");
                let url = verification_uri.starts_with("https://github.com/").then(|| verification_uri.clone());
                self.account = Account::Pending { code: user_code, uri: verification_uri };
                return url;
            }
            Event::SignedIn { login } => {
                self.status_line = format!("Signed in as {login}.");
                self.account = Account::SignedIn(login);
            }
            Event::SignedOut => {
                self.account = Account::SignedOut;
                self.status_line = "Signed out — showing public apps only.".to_owned();
            }
            Event::SignInFailed(reason) => {
                self.account = Account::SignedOut;
                self.status_line = reason;
            }
        }
        None
    }

    /// Rebuilds the rows from a new catalog, keeping what is known about apps that stay.
    fn set_library(&mut self, apps: Vec<AppEntry>, installed: &BTreeMap<String, Version>) {
        let mut old: Vec<Row> = std::mem::take(&mut self.rows);
        self.rows = apps
            .into_iter()
            .map(|app| {
                let installed_version = installed.get(&app.id).cloned();
                match old.iter().position(|r| r.app.id == app.id) {
                    Some(pos) => {
                        let mut row = old.swap_remove(pos);
                        row.app = app;
                        // A running job owns the installed version until it reports back.
                        if row.job.is_none() {
                            row.installed = installed_version;
                        }
                        row
                    }
                    None => Row::new(app, installed_version),
                }
            })
            .collect();
        self.queue.retain_known(&self.rows);
    }
}

impl eframe::App for LauncherApp {
    /// Runs every frame, also while the window is hidden in the tray: backend events (and so the
    /// install queue) keep moving, and close requests are decided here.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.on_close_requested(ctx);
        }
        let mut urls = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            if let Some(url) = self.apply(event) {
                urls.push(url);
            }
        }
        for (id, bytes) in std::mem::take(&mut self.pending_icons) {
            let icon = decode_icon(ctx, &id, &bytes);
            if let Some(row) = self.rows.iter_mut().find(|r| r.app.id == id) {
                row.icon = icon;
            }
        }
        if let Account::Pending { code, .. } = &self.account
            && !urls.is_empty()
        {
            ctx.copy_text(code.clone());
        }
        for url in urls {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let mut urls = Vec::new();
        let mut actions = Vec::new();
        view::draw(ui, self, &mut actions);
        for action in actions {
            match &action {
                Action::OpenUrl(url) => urls.push(url.clone()),
                Action::RestartLauncher => self.restart(ui.ctx()),
                Action::BrowseInstallFolder => self.browse_install_folder(frame),
                _ => {}
            }
            self.handle(action);
        }
        for url in urls {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, &Persisted { view: self.view, prefs: self.prefs.clone() });
    }
}

/// A PNG icon as a texture; `None` if it doesn't decode or is larger than 1024×1024.
fn decode_icon(ctx: &egui::Context, id: &str, bytes: &[u8]) -> Option<AppIcon> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let colour = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(AppIcon(ctx.load_texture(format!("app-icon-{id}"), colour, egui::TextureOptions::LINEAR)))
}

/// One bar over download (85%), check and unpack.
fn overall_progress(stage: Stage, fraction: f32) -> f32 {
    match stage {
        Stage::Downloading => fraction * 0.85,
        Stage::Verifying => 0.85,
        Stage::Extracting => 0.88 + fraction * 0.12,
        Stage::Installing => 0.9 + fraction * 0.1,
    }
}

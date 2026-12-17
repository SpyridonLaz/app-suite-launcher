//! The UI's single door to the native side. The UI sends `Command`s; work runs on background
//! threads; results come back as `Event`s on a channel, and `notify` wakes the UI to read them.
//!
//! Installs and uninstalls run one at a time on one worker thread, in the order sent. The UI owns
//! the queue (it sends the next install when the previous one finishes).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use semver::Version;
use suite_core::AppEntry;
use suite_core::version::parse_tag;

use crate::app_meta::{self, Resolved};
use crate::catalog::{self, Source};
use crate::github::{Client, FetchError, Release};
pub use crate::install::Stage;
use crate::install::{self, InstallError, SUMS_ASSET};
use crate::paths::Paths;
use crate::state::State;
use crate::{CATALOG_BRANCH, LAUNCHER_REPO, auth, launch, self_update, shortcuts};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Reload the catalog, installed versions, every app's releases and the launcher's own.
    /// The launcher check is skipped when one found nothing less than `LAUNCHER_CHECK_EVERY` ago.
    Refresh,
    /// `Refresh` asked for by the user: the launcher check always runs.
    RefreshNow,
    /// Install (or reinstall) exactly this version. `folder` is where a first install goes
    /// (`<folder>\<id>\`); `None`, or an app that is already installed, keeps the usual place.
    Install {
        id: String,
        version: Version,
        folder: Option<PathBuf>,
    },
    /// Cancel the running install, if any.
    CancelInstall,
    Uninstall(String),
    Open {
        id: String,
        args: String,
    },
    ShowInExplorer(String),
    SignIn,
    CancelSignIn,
    SignOut,
    /// Download the newer launcher found by the last refresh and swap it in for the next start.
    UpdateLauncher,
    /// Look for a newer launcher release now. Answers with `LauncherUpdate`, `LauncherUpToDate`
    /// or `LauncherCheckFailed`. Ignored while a check started this way is still running.
    CheckLauncher,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: Version,
    /// `Dec 12, 2026`, or empty.
    pub published: String,
    pub notes: String,
    pub prerelease: bool,
    /// Has both the package for this app and `SHA256SUMS.txt`.
    pub installable: bool,
    /// The package's asset name, when one could be picked.
    pub asset: Option<String>,
    /// The package's size in bytes (0 when unknown).
    pub size: u64,
    /// Why the release can't be installed, when it can't.
    pub issue: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoProblem {
    /// Private (or missing) and this account — or no account — can't read it.
    NoAccess,
    RateLimited,
    Error(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Library {
        apps: Vec<AppEntry>,
        installed: BTreeMap<String, Version>,
        /// Set when the network catalog wasn't used (offline, bad signature…).
        catalog_warning: Option<String>,
    },
    /// What the app's repo says about it (name, tagline, features…), and its icon (PNG bytes).
    /// Sent from the cache right after `Library`, and again once the repo was read.
    AppInfo {
        app: Box<AppEntry>,
        icon: Option<Arc<[u8]>>,
    },
    /// Releases of one app, newest first (non-SemVer tags left out).
    Releases {
        id: String,
        result: Result<Vec<ReleaseInfo>, RepoProblem>,
    },
    LauncherUpdate {
        version: Version,
        notes: String,
    },
    LauncherUpdateProgress {
        stage: Stage,
        fraction: f32,
    },
    /// The new exe is in place; it runs from the next start (`exe` is the path to start).
    LauncherUpdateReady {
        version: Version,
        exe: PathBuf,
    },
    LauncherUpdateFailed(String),
    /// Answer to `CheckLauncher`: no release newer than the running launcher.
    LauncherUpToDate,
    /// Answer to `CheckLauncher`: GitHub couldn't be asked.
    LauncherCheckFailed(String),
    /// A refresh found no release newer than this launcher (any update offered earlier is gone).
    NoLauncherUpdate,
    Progress {
        id: String,
        stage: Stage,
        fraction: f32,
    },
    Installed {
        id: String,
        version: Version,
    },
    InstallFailed {
        id: String,
        error: String,
        cancelled: bool,
    },
    Uninstalled {
        id: String,
    },
    /// A one-line message for the status bar.
    Message(String),
    SignInCode {
        user_code: String,
        verification_uri: String,
    },
    SignedIn {
        login: String,
    },
    SignedOut,
    SignInFailed(String),
}

enum Job {
    Install { id: String, version: Version, folder: Option<PathBuf> },
    Uninstall(String),
}

struct Inner {
    paths: Paths,
    client: RwLock<Arc<Client>>,
    apps: Mutex<Vec<AppEntry>>,
    releases: Mutex<HashMap<String, Vec<Release>>>,
    cancel_install: AtomicBool,
    cancel_sign_in: AtomicBool,
    signing_in: AtomicBool,
    refreshing: AtomicBool,
    /// Another refresh was asked for while one ran (e.g. sign-in/out changed the client).
    refresh_again: AtomicBool,
    /// Newest launcher release above this build, from the last refresh.
    launcher_release: Mutex<Option<(Version, Release)>>,
    updating_launcher: AtomicBool,
    checking_launcher: AtomicBool,
    /// Set by `RefreshNow`: the next refresh checks the launcher even if it did so recently.
    force_launcher_check: AtomicBool,
    events: Sender<Event>,
    notify: Box<dyn Fn() + Send + Sync>,
}

impl Inner {
    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
        (self.notify)();
    }

    fn client(&self) -> Arc<Client> {
        self.client.read().map(|c| Arc::clone(&c)).unwrap_or_else(|p| Arc::clone(&p.into_inner()))
    }

    fn set_client(&self, client: Client) {
        match self.client.write() {
            Ok(mut c) => *c = Arc::new(client),
            Err(p) => *p.into_inner() = Arc::new(client),
        }
    }

    fn app(&self, id: &str) -> Option<AppEntry> {
        self.apps.lock().ok()?.iter().find(|a| a.id == id).cloned()
    }

    fn installed(&self) -> BTreeMap<String, Version> {
        match State::load(&self.paths.state_file()) {
            Ok(state) => state.installed,
            Err(e) => {
                self.emit(Event::Message(format!("Couldn't read the install list ({e}).")));
                BTreeMap::new()
            }
        }
    }
}

pub struct Backend {
    inner: Arc<Inner>,
    jobs: Sender<Job>,
}

impl Backend {
    /// Starts the worker and an initial refresh. `notify` is called after every event (e.g. to
    /// request a repaint); it must be cheap and must not block.
    pub fn start(paths: Paths, notify: impl Fn() + Send + Sync + 'static) -> (Self, Receiver<Event>) {
        let (events, receiver) = mpsc::channel();
        let token = auth::load_token();
        let inner = Arc::new(Inner {
            paths,
            client: RwLock::new(Arc::new(Client::new(token))),
            apps: Mutex::new(Vec::new()),
            releases: Mutex::new(HashMap::new()),
            cancel_install: AtomicBool::new(false),
            cancel_sign_in: AtomicBool::new(false),
            signing_in: AtomicBool::new(false),
            refreshing: AtomicBool::new(false),
            refresh_again: AtomicBool::new(false),
            launcher_release: Mutex::new(None),
            updating_launcher: AtomicBool::new(false),
            checking_launcher: AtomicBool::new(false),
            force_launcher_check: AtomicBool::new(false),
            events,
            notify: Box::new(notify),
        });
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let worker = Arc::clone(&inner);
        std::thread::Builder::new()
            .name("suite-jobs".into())
            .spawn(move || {
                for job in job_rx {
                    run_job(&worker, job);
                }
            })
            .expect("spawn the job thread");
        let backend = Self { inner, jobs };
        backend.send(Command::Refresh);
        (backend, receiver)
    }

    /// True when this build can sign in (it has a GitHub client ID).
    pub fn can_sign_in() -> bool {
        auth::client_id().is_some()
    }

    pub fn is_signed_in(&self) -> bool {
        self.inner.client().is_signed_in()
    }

    pub fn paths(&self) -> &Paths {
        &self.inner.paths
    }

    pub fn send(&self, command: Command) {
        let inner = &self.inner;
        match command {
            Command::Refresh => request_refresh(inner),
            Command::RefreshNow => {
                inner.force_launcher_check.store(true, Ordering::SeqCst);
                request_refresh(inner);
            }
            Command::Install { id, version, folder } => {
                inner.cancel_install.store(false, Ordering::SeqCst);
                let _ = self.jobs.send(Job::Install { id, version, folder });
            }
            Command::CancelInstall => inner.cancel_install.store(true, Ordering::SeqCst),
            Command::Uninstall(id) => {
                let _ = self.jobs.send(Job::Uninstall(id));
            }
            Command::Open { id, args } => open(inner, &id, &args),
            Command::ShowInExplorer(id) => {
                if let Err(e) = launch::show_in_explorer(&inner.paths, &id) {
                    inner.emit(Event::Message(format!("Couldn't open the folder: {e}")));
                }
            }
            Command::SignIn => {
                if !inner.signing_in.swap(true, Ordering::SeqCst) {
                    inner.cancel_sign_in.store(false, Ordering::SeqCst);
                    let inner = Arc::clone(inner);
                    spawn("suite-sign-in", move || {
                        let signed_in = sign_in(&inner);
                        inner.signing_in.store(false, Ordering::SeqCst);
                        if signed_in {
                            request_refresh(&inner);
                        }
                    });
                }
            }
            Command::CancelSignIn => inner.cancel_sign_in.store(true, Ordering::SeqCst),
            Command::UpdateLauncher => start_launcher_update(inner),
            Command::CheckLauncher => {
                if !inner.checking_launcher.swap(true, Ordering::SeqCst) {
                    let worker = Arc::clone(inner);
                    let spawned = std::thread::Builder::new().name("suite-launcher-check".into()).spawn(move || {
                        // Clears the flag even if the check panics, so later checks aren't ignored.
                        let guard = ClearOnDrop(&worker.checking_launcher);
                        let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            check_launcher(&worker, &worker.client())
                        }));
                        // Always answer, even after a panic, so the UI never waits forever.
                        let event = match checked {
                            Ok(Ok(Some(event))) => event,
                            Ok(Ok(None)) => Event::LauncherUpToDate,
                            Ok(Err(e)) => Event::LauncherCheckFailed(match problem(e) {
                                RepoProblem::NoAccess => "GitHub didn't let the launcher read its releases.".into(),
                                RepoProblem::RateLimited => "GitHub's rate limit was hit; try again later.".into(),
                                RepoProblem::Error(e) => e,
                            }),
                            Err(_) => Event::LauncherCheckFailed("the check stopped unexpectedly".into()),
                        };
                        // Cleared before the answer goes out, so a click right after it isn't dropped.
                        drop(guard);
                        worker.emit(event);
                    });
                    if let Err(e) = spawned {
                        inner.checking_launcher.store(false, Ordering::SeqCst);
                        inner.emit(Event::LauncherCheckFailed(format!("couldn't start the check: {e}")));
                    }
                }
            }
            Command::SignOut => match auth::delete_token() {
                Ok(()) => {
                    inner.set_client(Client::new(None));
                    if let Ok(mut map) = inner.releases.lock() {
                        map.clear();
                    }
                    inner.emit(Event::SignedOut);
                    request_refresh(inner);
                }
                Err(e) => inner.emit(Event::Message(e)),
            },
        }
    }
}

/// Runs a refresh now, or right after the one in progress (never two at once, never lost).
fn request_refresh(inner: &Arc<Inner>) {
    inner.refresh_again.store(true, Ordering::SeqCst);
    if inner.refreshing.swap(true, Ordering::SeqCst) {
        return;
    }
    let inner = Arc::clone(inner);
    spawn("suite-refresh", move || {
        loop {
            while inner.refresh_again.swap(false, Ordering::SeqCst) {
                refresh(&inner);
            }
            inner.refreshing.store(false, Ordering::SeqCst);
            // A request that slipped in between the loop and the store above.
            if !inner.refresh_again.load(Ordering::SeqCst) || inner.refreshing.swap(true, Ordering::SeqCst) {
                break;
            }
        }
    });
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(f);
}

fn refresh(inner: &Inner) {
    let client = inner.client();
    let loaded = catalog::load(&client, LAUNCHER_REPO, CATALOG_BRANCH, &inner.paths.cache_dir());
    let warning = loaded.warning.map(|w| match loaded.source {
        Source::Cache => format!("Using the saved app list: {w}"),
        Source::Bundled => format!("Using the built-in app list: {w}"),
        Source::Network => w,
    });
    let cache_dir = inner.paths.cache_dir();
    // The catalog only names repos; show what the cache knows about each until the repo answers.
    let bases = loaded.catalog.apps;
    let known: Vec<Resolved> = bases.iter().map(|base| app_meta::cached(&cache_dir, base)).collect();
    let apps: Vec<AppEntry> = known.iter().map(|r| r.app.clone()).collect();
    if let Ok(mut a) = inner.apps.lock() {
        a.clone_from(&apps);
    }
    inner.emit(Event::Library { apps, installed: inner.installed(), catalog_warning: warning });
    // Start menu entries for what is installed (and the launcher itself); best effort, quietly.
    let _ = shortcuts::sync(&inner.paths, &inner.apps.lock().map(|a| a.clone()).unwrap_or_default());
    if let Ok(exe) = std::env::current_exe()
        && self_update::refuse_reason(&exe).is_none()
    {
        let _ = shortcuts::ensure_launcher(&inner.paths, &exe);
    }
    for resolved in known {
        if resolved.icon.is_some() {
            inner.emit(Event::AppInfo { app: Box::new(resolved.app), icon: resolved.icon });
        }
    }

    if client.is_signed_in() {
        match client.login() {
            // Only if sign-out didn't swap the client meanwhile.
            Ok(login) if Arc::ptr_eq(&client, &inner.client()) => inner.emit(Event::SignedIn { login }),
            Ok(_) => {}
            Err(FetchError::Denied) => {
                // The saved token was revoked: carry on signed out.
                let _ = auth::delete_token();
                inner.set_client(Client::new(None));
                inner.emit(Event::SignedOut);
                inner.emit(Event::Message("Your GitHub sign-in expired; showing public apps only.".into()));
            }
            Err(_) => {}
        }
    }
    let client = inner.client();

    for base in &bases {
        let result = match client.releases(&base.repo.to_string()) {
            Ok(releases) => {
                let resolved = app_meta::resolve(&client, &cache_dir, base, &releases);
                let app = resolved.app;
                if let Ok(mut list) = inner.apps.lock()
                    && let Some(slot) = list.iter_mut().find(|a| a.id == app.id)
                {
                    slot.clone_from(&app);
                }
                inner.emit(Event::AppInfo { app: Box::new(app.clone()), icon: resolved.icon });
                let infos = summarize(&app, &releases);
                if let Ok(mut map) = inner.releases.lock() {
                    map.insert(app.id.clone(), releases);
                }
                Ok(infos)
            }
            Err(e) => {
                let problem = problem(e);
                if problem == RepoProblem::NoAccess
                    && let Ok(mut map) = inner.releases.lock()
                {
                    map.remove(&base.id);
                }
                Err(problem)
            }
        };
        inner.emit(Event::Releases { id: base.id.clone(), result });
    }

    // A failed launcher check stays silent here; "Check for updates" reports errors. After a
    // check that found nothing, automatic ones wait `LAUNCHER_CHECK_EVERY` (`RefreshNow` doesn't).
    let forced = inner.force_launcher_check.swap(false, Ordering::SeqCst);
    if should_check_launcher(forced, &cache_dir, SystemTime::now()) {
        match check_launcher(inner, &client) {
            Ok(Some(event)) => inner.emit(event),
            Ok(None) => inner.emit(Event::NoLauncherUpdate),
            Err(_) => {}
        }
    }

    if let Some(until) = client.rate_limited_until() {
        inner.emit(Event::Message(rate_limit_message(until, SystemTime::now(), client.is_signed_in())));
    }
}

/// Automatic launcher checks that found no update are spaced this far apart.
pub const LAUNCHER_CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const LAUNCHER_CHECK_FILE: &str = "launcher-check";

/// True when a check that found no update ran less than `LAUNCHER_CHECK_EVERY` before `now`.
/// A missing, unreadable or future stamp means "not recently".
pub fn launcher_checked_recently(cache_dir: &Path, now: SystemTime) -> bool {
    let Some(secs) =
        std::fs::read_to_string(cache_dir.join(LAUNCHER_CHECK_FILE)).ok().and_then(|t| t.trim().parse::<u64>().ok())
    else {
        return false;
    };
    let checked = UNIX_EPOCH + Duration::from_secs(secs);
    now.duration_since(checked).is_ok_and(|age| age < LAUNCHER_CHECK_EVERY)
}

/// Whether a refresh checks for a newer launcher: always when `forced` (the refresh button),
/// otherwise only when no check found nothing in the last `LAUNCHER_CHECK_EVERY`.
pub fn should_check_launcher(forced: bool, cache_dir: &Path, now: SystemTime) -> bool {
    forced || !launcher_checked_recently(cache_dir, now)
}

/// Remembers when a check found no update; forgets it when one did (so it's offered every start).
pub fn record_launcher_check(cache_dir: &Path, found_update: bool, now: SystemTime) {
    let file = cache_dir.join(LAUNCHER_CHECK_FILE);
    if found_update {
        let _ = std::fs::remove_file(file);
    } else if let Ok(since) = now.duration_since(UNIX_EPOCH) {
        let _ = std::fs::create_dir_all(cache_dir);
        let _ = std::fs::write(file, since.as_secs().to_string());
    }
}

/// "GitHub's limit for signed-out use is used up; the launcher tries again in about 12 minutes. …"
pub fn rate_limit_message(until: SystemTime, now: SystemTime, signed_in: bool) -> String {
    let minutes = until.duration_since(now).map_or(1, |d| d.as_secs().div_ceil(60).max(1));
    let when = if minutes == 1 { "about a minute".to_owned() } else { format!("about {minutes} minutes") };
    if signed_in {
        format!("GitHub's rate limit was hit; the launcher asks again in {when}. Saved details are shown meanwhile.")
    } else {
        format!(
            "GitHub's limit for signed-out use is used up; the launcher asks again in {when}. \
             Sign in with GitHub (Settings) to raise the limit."
        )
    }
}

/// Resets an `AtomicBool` when dropped (also during a panic).
struct ClearOnDrop<'a>(&'a AtomicBool);

impl Drop for ClearOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Asks GitHub for the launcher's releases and remembers the newest stable one newer than this
/// launcher for `UpdateLauncher` (or forgets it, if there's none any more). Returns the
/// `LauncherUpdate` event to send when there is one.
fn check_launcher(inner: &Inner, client: &Client) -> Result<Option<Event>, FetchError> {
    let releases = client.releases(LAUNCHER_REPO)?;
    let own = Version::parse(crate::LAUNCHER_VERSION).expect("crate version is SemVer");
    let newest = newest_launcher_release(&releases, &own).map(|(v, r)| (v, r.clone()));
    record_launcher_check(&inner.paths.cache_dir(), newest.is_some(), SystemTime::now());
    // Never swap the release out from under a running update.
    if !inner.updating_launcher.load(Ordering::SeqCst)
        && let Ok(mut slot) = inner.launcher_release.lock()
    {
        slot.clone_from(&newest);
    }
    Ok(newest.map(|(version, release)| Event::LauncherUpdate { version, notes: release.body.unwrap_or_default() }))
}

/// The newest stable launcher release (no drafts, no prereleases, SemVer tag), if it is newer than `own`.
pub fn newest_launcher_release<'a>(releases: &'a [Release], own: &Version) -> Option<(Version, &'a Release)> {
    releases
        .iter()
        .filter(|r| !r.prerelease && !r.draft)
        .filter_map(|r| parse_tag(&r.tag_name).map(|v| (v, r)))
        .filter(|(v, _)| v.pre.is_empty())
        .max_by(|(a, _), (b, _)| a.cmp_precedence(b))
        .filter(|(v, _)| v.cmp_precedence(own).is_gt())
}

fn problem(e: FetchError) -> RepoProblem {
    match e {
        FetchError::NotFound | FetchError::Denied => RepoProblem::NoAccess,
        FetchError::RateLimited => RepoProblem::RateLimited,
        other => RepoProblem::Error(other.to_string()),
    }
}

/// The app's SemVer releases, newest first.
pub fn summarize(app: &AppEntry, releases: &[Release]) -> Vec<ReleaseInfo> {
    let mut infos: Vec<ReleaseInfo> = releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = parse_tag(&r.tag_name)?;
            let picked = app.pick_asset(&version, r.assets.iter().map(|a| a.name.as_str()));
            let has_sums = r.assets.iter().any(|a| a.name == SUMS_ASSET);
            let (asset, issue) = match picked {
                Ok(name) if has_sums => (Some(name), None),
                Ok(name) => (Some(name), Some(format!("no {SUMS_ASSET} in this release"))),
                Err(issue) => (None, Some(issue.to_string())),
            };
            let size = asset.as_ref().and_then(|n| r.assets.iter().find(|a| &a.name == n)).map_or(0, |a| a.size);
            Some(ReleaseInfo {
                published: r.published_at.as_deref().map(format_date).unwrap_or_default(),
                notes: r.body.clone().unwrap_or_default(),
                prerelease: r.prerelease || !version.pre.is_empty(),
                installable: issue.is_none(),
                asset,
                size,
                issue,
                version,
            })
        })
        .collect();
    infos.sort_by(|a, b| b.version.cmp_precedence(&a.version));
    infos
}

/// `2026-12-12T22:08:50Z` → `Dec 12, 2026`. Anything unexpected is returned unchanged.
pub fn format_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let date = iso.get(..10).unwrap_or(iso);
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return iso.to_owned();
    };
    match (y.parse::<u32>(), m.parse::<usize>(), d.parse::<u32>()) {
        (Ok(y), Ok(m @ 1..=12), Ok(d @ 1..=31)) => format!("{} {d}, {y}", MONTHS[m - 1]),
        _ => iso.to_owned(),
    }
}

fn run_job(inner: &Inner, job: Job) {
    match job {
        Job::Install { id, version, folder } => {
            let result = install_version(inner, &id, &version, folder.as_deref());
            match result {
                Ok(()) => {
                    inner.emit(Event::Installed { id, version });
                    sync_shortcuts(inner);
                }
                Err(e) => {
                    let cancelled = e == InstallError::Cancelled;
                    inner.emit(Event::InstallFailed { id, error: e.to_string(), cancelled });
                }
            }
        }
        Job::Uninstall(id) => match uninstall_app(&inner.paths, &id) {
            Ok(None) => {
                inner.emit(Event::Uninstalled { id });
                sync_shortcuts(inner);
            }
            Ok(Some(kept)) => {
                inner.emit(Event::Uninstalled { id });
                sync_shortcuts(inner);
                inner.emit(Event::Message(format!(
                    "Removed from the launcher. Its files in {} weren't made by Forge Launcher, so they were kept.",
                    kept.display()
                )));
            }
            Err(e) => inner.emit(Event::Message(format!("Couldn't uninstall: {e}"))),
        },
    }
}

/// Updates the Start menu shortcuts after an install or uninstall; a failure is only reported.
fn sync_shortcuts(inner: &Inner) {
    let apps = inner.apps.lock().map(|a| a.clone()).unwrap_or_default();
    if let Err(e) = shortcuts::sync(&inner.paths, &apps) {
        inner.emit(Event::Message(format!("Couldn't update the Start menu shortcut: {e}")));
    }
}

/// Setup-installed apps go through their own uninstaller (UAC); zip installs are deleted directly.
fn uninstall_app(paths: &Paths, id: &str) -> Result<Option<PathBuf>, InstallError> {
    let by_setup =
        State::load(&paths.state_file()).map_err(|e| InstallError::Io(e.to_string()))?.setups.contains_key(id);
    if by_setup {
        crate::setup::uninstall_setup(paths, id).map(|()| None)
    } else {
        install::uninstall_keeping(paths, id)
    }
}

fn install_version(inner: &Inner, id: &str, version: &Version, folder: Option<&Path>) -> Result<(), InstallError> {
    let app = inner.app(id).ok_or_else(|| InstallError::MissingAsset(format!("app `{id}` in the catalog")))?;
    let client = inner.client();
    let cached = inner.releases.lock().ok().and_then(|m| m.get(id).cloned());
    let releases = match cached {
        Some(r) => r,
        None => client.releases(&app.repo.to_string())?,
    };
    let release = releases
        .iter()
        .find(|r| parse_tag(&r.tag_name).is_some_and(|v| v == *version))
        .ok_or_else(|| InstallError::MissingAsset(format!("release {version}")))?;
    install::install_into(&client, &inner.paths, &app, release, version, folder, &mut |stage, fraction| {
        inner.emit(Event::Progress { id: id.to_owned(), stage, fraction });
        !inner.cancel_install.load(Ordering::SeqCst)
    })
}

fn open(inner: &Inner, id: &str, args: &str) {
    let Some(app) = inner.app(id) else { return };
    let Some(version) = inner.installed().remove(id) else {
        inner.emit(Event::Message(format!("{} isn't installed.", app.name)));
        return;
    };
    match launch::open(&inner.paths, &app, &version, args) {
        Ok(()) => inner.emit(Event::Message(format!("Started {}.", app.name))),
        Err(e) => inner.emit(Event::Message(format!("Couldn't start {}: {e}", app.name))),
    }
}

/// True when the user ended up signed in.
fn sign_in(inner: &Inner) -> bool {
    let Some(client_id) = auth::client_id() else {
        inner.emit(Event::SignInFailed(
            "This build can't sign in yet (no GitHub client ID). Public apps work without signing in.".into(),
        ));
        return false;
    };
    let code = match auth::start(client_id) {
        Ok(code) => code,
        Err(e) => {
            inner.emit(Event::SignInFailed(e));
            return false;
        }
    };
    inner
        .emit(Event::SignInCode { user_code: code.user_code.clone(), verification_uri: code.verification_uri.clone() });
    let token = match auth::wait_for_token(client_id, &code, &|| !inner.cancel_sign_in.load(Ordering::SeqCst)) {
        Ok(token) => token,
        Err(e) => {
            inner.emit(Event::SignInFailed(e));
            return false;
        }
    };
    let client = Client::new(Some(token.clone()));
    let login = match client.login() {
        Ok(login) => login,
        Err(e) => {
            inner.emit(Event::SignInFailed(format!("GitHub didn't accept the sign-in: {e}")));
            return false;
        }
    };
    if let Err(e) = auth::save_token(&token) {
        // Still usable for this session; just not remembered.
        inner.emit(Event::Message(e));
    }
    inner.set_client(client);
    inner.emit(Event::SignedIn { login });
    true
}

fn start_launcher_update(inner: &Arc<Inner>) {
    if inner.updating_launcher.swap(true, Ordering::SeqCst) {
        return;
    }
    let worker = Arc::clone(inner);
    let spawned = std::thread::Builder::new().name("suite-self-update".into()).spawn(move || {
        let result = update_launcher(&worker);
        worker.updating_launcher.store(false, Ordering::SeqCst);
        match result {
            Ok((version, exe)) => worker.emit(Event::LauncherUpdateReady { version, exe }),
            Err(e) => worker.emit(Event::LauncherUpdateFailed(e)),
        }
    });
    if let Err(e) = spawned {
        inner.updating_launcher.store(false, Ordering::SeqCst);
        inner.emit(Event::LauncherUpdateFailed(format!("couldn't start the update: {e}")));
    }
}

fn update_launcher(inner: &Inner) -> Result<(Version, PathBuf), String> {
    let (version, release) = inner
        .launcher_release
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .ok_or_else(|| "no newer launcher release is known — check for updates first".to_owned())?;
    let exe = std::env::current_exe().map_err(|e| format!("can't find the running exe: {e}"))?;
    let client = inner.client();
    self_update::update(&client, &inner.paths, &release, &version, &exe, &mut |stage, fraction| {
        inner.emit(Event::LauncherUpdateProgress { stage, fraction });
        true
    })
    .map_err(|e| e.to_string())?;
    Ok((version, self_update::installed_exe(&exe)))
}

//! What one library row shows, derived from the catalog entry, the installed version,
//! the newest release and any running job.

use semver::Version;
use suite_core::AppEntry;
use suite_core::version::{UpdateState, update_state};
use suite_native::{ReleaseInfo, RepoProblem};

/// An install or update in the queue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Job {
    /// Queued behind another app's job.
    Waiting,
    /// Downloading/installing; `progress` is 0.0..=1.0.
    Running { progress: f32 },
}

/// The status column / badge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    /// Releases not loaded yet.
    Checking,
    /// The repo is private (or gone) and this account — or no account — can't read it.
    NoAccess,
    /// Releases couldn't be loaded (network, rate limit…).
    Error,
    Unavailable,
    NotInstalled,
    Installed,
    UpdateAvailable,
    Waiting,
    Installing(f32),
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking",
            Self::NoAccess => "No access",
            Self::Error => "Can't check",
            Self::Unavailable => "No release",
            Self::NotInstalled => "Not installed",
            Self::Installed => "Installed",
            Self::UpdateAvailable => "Update available",
            Self::Waiting => "Queued",
            Self::Installing(_) => "Installing",
        }
    }
}

/// An app's icon, uploaded to the GPU.
#[derive(Clone)]
pub struct AppIcon(pub egui::TextureHandle);

impl std::fmt::Debug for AppIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AppIcon")
    }
}

#[derive(Debug, Clone)]
pub struct Row {
    pub app: AppEntry,
    /// The repo's icon, when it has one; otherwise the letter tile is drawn.
    pub icon: Option<AppIcon>,
    pub installed: Option<Version>,
    /// Newest installable stable release; with none, the newest installable pre-release.
    pub latest: Option<Version>,
    /// `latest` is a pre-release (there is no installable stable one).
    pub preview: bool,
    /// Date of the newest release (stable first), already formatted; "—" when unknown.
    pub released: String,
    /// Why there is nothing to install, when there isn't ("v0.2.0: no Windows package…").
    pub note: Option<String>,
    pub job: Option<Job>,
    /// Every SemVer release, newest first (for "Choose version" and release notes).
    pub releases: Vec<ReleaseInfo>,
    /// Why releases couldn't be loaded, if they couldn't.
    pub problem: Option<RepoProblem>,
    /// Releases are being loaded for the first time.
    pub checking: bool,
}

impl Row {
    /// A row whose releases aren't known yet.
    pub fn new(app: AppEntry, installed: Option<Version>) -> Self {
        Self {
            app,
            icon: None,
            installed,
            latest: None,
            preview: false,
            released: "—".to_owned(),
            note: None,
            job: None,
            releases: Vec::new(),
            problem: None,
            checking: true,
        }
    }

    /// Takes a releases answer: `latest` becomes the newest installable stable release.
    pub fn set_releases(&mut self, result: Result<Vec<ReleaseInfo>, RepoProblem>) {
        self.checking = false;
        match result {
            Ok(releases) => {
                let newest = |stable: bool, installable_only: bool| {
                    releases
                        .iter()
                        .filter(|r| r.prerelease != stable && (r.installable || !installable_only))
                        .max_by(|a, b| a.version.cmp_precedence(&b.version))
                };
                let stable = newest(true, true);
                let preview = newest(false, true);
                let chosen = stable.or(preview);
                self.latest = chosen.map(|r| r.version.clone());
                self.preview = stable.is_none() && preview.is_some();
                // "Last updated": the release on offer, else the newest release (installable or not).
                let headline = newest(true, false).or_else(|| newest(false, false));
                self.released = chosen
                    .or(headline)
                    .map(|r| r.published.clone())
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| "—".to_owned());
                self.note = match (chosen, headline) {
                    (Some(_), _) => None,
                    (None, None) => Some("No releases yet".to_owned()),
                    (None, Some(r)) => {
                        Some(format!("v{}: {}", r.version, r.issue.as_deref().unwrap_or("can't be installed")))
                    }
                };
                self.releases = releases;
                self.problem = None;
            }
            // No access (e.g. after signing out): what was known no longer applies.
            Err(RepoProblem::NoAccess) => {
                self.latest = None;
                self.preview = false;
                self.released = "—".to_owned();
                self.note = None;
                self.releases.clear();
                self.problem = Some(RepoProblem::NoAccess);
            }
            Err(problem) => {
                // Keep what was known before (e.g. a rate limit on a later refresh).
                self.problem = Some(problem);
            }
        }
    }

    /// True when `version` is a release this row can install.
    pub fn offers(&self, version: &Version) -> bool {
        self.releases.iter().any(|r| r.installable && r.version == *version)
    }

    /// Release notes of the newest installable release, else of the newest release.
    pub fn notes(&self) -> Option<&ReleaseInfo> {
        self.latest
            .as_ref()
            .and_then(|l| self.releases.iter().find(|r| &r.version == l))
            .or_else(|| self.releases.first())
    }

    pub fn update_state(&self) -> UpdateState {
        update_state(self.installed.as_ref(), self.latest.as_ref())
    }

    /// A job in progress wins over the installed/latest comparison.
    pub fn status(&self) -> Status {
        match self.job {
            Some(Job::Waiting) => Status::Waiting,
            Some(Job::Running { progress }) => Status::Installing(progress),
            None if self.installed.is_none() && self.latest.is_none() && self.problem.is_some() => match self.problem {
                Some(RepoProblem::NoAccess) => Status::NoAccess,
                _ => Status::Error,
            },
            None if self.installed.is_none() && self.latest.is_none() && self.checking => Status::Checking,
            None => match self.update_state() {
                UpdateState::Unavailable => Status::Unavailable,
                UpdateState::NotInstalled { .. } => Status::NotInstalled,
                UpdateState::Installed { .. } => Status::Installed,
                UpdateState::UpdateAvailable { .. } => Status::UpdateAvailable,
            },
        }
    }

    /// True when there is something to download for this app (install or update) and no job yet.
    pub fn can_queue(&self) -> bool {
        self.job.is_none() && matches!(self.status(), Status::NotInstalled | Status::UpdateAvailable)
    }

    /// Case-insensitive match on name, tagline and publisher; an empty query matches all.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || [&self.app.name, &self.app.tagline, &self.app.publisher]
                .iter()
                .any(|field| field.to_lowercase().contains(&query))
    }
}

/// How many rows "Update all" would update (installed apps with a newer release, no job yet).
pub fn updatable_count(rows: &[Row]) -> usize {
    rows.iter().filter(|r| r.job.is_none() && r.status() == Status::UpdateAvailable).count()
}

/// What the user chose per app, kept between runs: pinned and hidden apps, launch arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LibraryPrefs {
    /// Pinned app ids; pinned apps are listed first.
    pub pinned: Vec<String>,
    /// Hidden app ids; shown only when "show hidden" is on.
    pub hidden: Vec<String>,
    /// Extra command-line arguments per app id, passed when the app is opened.
    pub launch_args: std::collections::BTreeMap<String, String>,
    /// The folder picked last in the install dialog, offered for the next first install.
    /// `None`: the launcher's own `apps\` folder.
    pub install_dir: Option<std::path::PathBuf>,
}

/// Reads the install dialog's folder text. `Ok(None)`: the launcher's own folder (`default`),
/// whether left empty or typed out. `Ok(Some(path))`: another full path. Surrounding spaces and
/// quotes (a pasted `"D:\Apps"`) are ignored.
pub fn parse_install_folder(text: &str, default: &std::path::Path) -> Result<Option<std::path::PathBuf>, &'static str> {
    let text = text.trim().trim_matches('"').trim();
    if text.is_empty() {
        return Ok(None);
    }
    let path = std::path::PathBuf::from(text);
    if !path.is_absolute() {
        return Err("Enter a full path, like D:\\Apps.");
    }
    let norm = |p: &std::path::Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    Ok((norm(&path) != norm(default)).then_some(path))
}

impl LibraryPrefs {
    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|p| p == id)
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.iter().any(|h| h == id)
    }

    /// Pins or unpins; returns the new state.
    pub fn toggle_pin(&mut self, id: &str) -> bool {
        toggle(&mut self.pinned, id)
    }

    /// Hides or shows; returns true when the app is now hidden.
    pub fn toggle_hidden(&mut self, id: &str) -> bool {
        toggle(&mut self.hidden, id)
    }

    /// Sets the launch arguments; blank text removes the entry.
    pub fn set_launch_args(&mut self, id: &str, args: &str) {
        let args = args.trim();
        if args.is_empty() {
            self.launch_args.remove(id);
        } else {
            self.launch_args.insert(id.to_owned(), args.to_owned());
        }
    }

    pub fn hidden_count(&self, rows: &[Row]) -> usize {
        rows.iter().filter(|r| self.is_hidden(&r.app.id)).count()
    }
}

fn toggle(list: &mut Vec<String>, id: &str) -> bool {
    if let Some(pos) = list.iter().position(|x| x == id) {
        list.remove(pos);
        false
    } else {
        list.push(id.to_owned());
        true
    }
}

/// Row indices to draw: search matches, hidden apps left out unless `show_hidden`,
/// pinned apps first; catalog order is kept inside each group.
pub fn display_order(rows: &[Row], prefs: &LibraryPrefs, show_hidden: bool, query: &str) -> Vec<usize> {
    let shown = |i: &usize| {
        let row = &rows[*i];
        row.matches(query) && (show_hidden || !prefs.is_hidden(&row.app.id))
    };
    let (mut pinned, rest): (Vec<usize>, Vec<usize>) =
        (0..rows.len()).filter(shown).partition(|&i| prefs.is_pinned(&rows[i].app.id));
    pinned.extend(rest);
    pinned
}

/// "just now", "1 min ago", "5 min ago", "2 h ago" for the footer's "Checked …".
pub fn checked_ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", seconds / 60),
        _ => format!("{} h ago", seconds / 3600),
    }
}

/// `1 KB`, `12.4 MB`, `1.2 GB`.
pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / KB / KB)
    } else {
        format!("{:.1} GB", b / KB / KB / KB)
    }
}

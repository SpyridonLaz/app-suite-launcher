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

#[derive(Debug, Clone)]
pub struct Row {
    pub app: AppEntry,
    pub installed: Option<Version>,
    /// Newest installable stable release.
    pub latest: Option<Version>,
    /// Release date of `latest`, already formatted for display.
    pub released: String,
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
            installed,
            latest: None,
            released: "—".to_owned(),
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
                let newest = releases
                    .iter()
                    .filter(|r| r.installable && !r.prerelease)
                    .max_by(|a, b| a.version.cmp_precedence(&b.version));
                self.latest = newest.map(|r| r.version.clone());
                self.released = newest.map_or_else(
                    || "—".to_owned(),
                    |r| if r.published.is_empty() { "—".to_owned() } else { r.published.clone() },
                );
                self.releases = releases;
                self.problem = None;
            }
            // No access (e.g. after signing out): what was known no longer applies.
            Err(RepoProblem::NoAccess) => {
                self.latest = None;
                self.released = "—".to_owned();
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

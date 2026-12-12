//! What one library row shows, derived from the catalog entry, the installed version,
//! the newest release and any running job.

use semver::Version;
use suite_core::AppEntry;
use suite_core::version::{UpdateState, update_state};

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
    pub latest: Option<Version>,
    /// Release date of `latest`, already formatted for display.
    pub released: String,
    pub job: Option<Job>,
}

impl Row {
    pub fn update_state(&self) -> UpdateState {
        update_state(self.installed.as_ref(), self.latest.as_ref())
    }

    /// A job in progress wins over the installed/latest comparison.
    pub fn status(&self) -> Status {
        match self.job {
            Some(Job::Waiting) => Status::Waiting,
            Some(Job::Running { progress }) => Status::Installing(progress),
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

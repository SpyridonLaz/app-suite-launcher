//! Mock library for the UI before the network side exists.
//!
//! ⚠ PLACEHOLDER DATA: app names come from the user's workspace projects; repos, versions and
//! dates are invented. The queue simulates download progress with a timer.

use std::collections::VecDeque;

use suite_core::Catalog;
use suite_core::version::parse_tag;

use crate::model::{Job, Row};

const MOCK_CATALOG: &str = include_str!("mock_catalog.json");

/// (id, installed tag, latest tag, release date) — joined with the mock catalog by id.
const MOCK_STATE: &[(&str, Option<&str>, Option<&str>, &str)] = &[
    ("agentic-git-manager", Some("0.21.1"), Some("v0.22.0"), "Nov 28, 2026"),
    ("mementozoe", Some("0.3.0"), Some("v0.3.0"), "Nov 28, 2026"),
    ("image-video-producer", None, Some("v0.1.4"), "Dec 2, 2026"),
    ("deployment-manager", Some("0.18.1"), Some("v0.20.0"), "Dec 6, 2026"),
    ("file-organization", Some("0.21.0"), Some("v0.21.0"), "Dec 9, 2026"),
    ("aircrack-gui", Some("0.19.1"), Some("v0.20.0"), "Nov 28, 2026"),
    ("candy-snatcher", None, Some("v1.0.0"), "Nov 29, 2026"),
    ("gym-tracker", None, None, "—"),
];

/// The mock rows, in catalog order.
pub fn rows() -> Vec<Row> {
    let catalog = Catalog::parse_unverified(MOCK_CATALOG.as_bytes()).expect("mock catalog is valid");
    catalog
        .apps
        .into_iter()
        .map(|app| {
            let state = MOCK_STATE.iter().find(|(id, ..)| *id == app.id);
            let (installed, latest, released) = match state {
                Some((_, i, l, d)) => (i.and_then(parse_tag), l.and_then(parse_tag), (*d).to_owned()),
                None => (None, None, "—".to_owned()),
            };
            Row { app, installed, latest, released, job: None }
        })
        .collect()
}

/// What a finished job leaves installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// Install or update to the newest release.
    Latest,
    /// "Download again": the installed version, fresh.
    Reinstall,
}

/// One job at a time, in the order asked; the rest wait. Progress is simulated.
#[derive(Debug, Default)]
pub struct SimulatedQueue {
    order: VecDeque<(String, Target)>,
}

impl SimulatedQueue {
    /// Queues an install/update. Returns false when the row can't be queued (unknown id,
    /// already queued, or nothing to download).
    pub fn enqueue(&mut self, rows: &mut [Row], id: &str) -> bool {
        self.push(rows, id, Target::Latest)
    }

    /// Queues "Download again" of the installed version. Returns false when the app isn't
    /// installed, already has a job, or the id is unknown.
    pub fn enqueue_reinstall(&mut self, rows: &mut [Row], id: &str) -> bool {
        self.push(rows, id, Target::Reinstall)
    }

    fn push(&mut self, rows: &mut [Row], id: &str, target: Target) -> bool {
        let Some(row) = rows.iter_mut().find(|r| r.app.id == id) else { return false };
        let allowed = match target {
            Target::Latest => row.can_queue(),
            Target::Reinstall => row.job.is_none() && row.installed.is_some(),
        };
        if !allowed || self.order.iter().any(|(q, _)| q == id) {
            return false;
        }
        row.job = Some(if self.order.is_empty() { Job::Running { progress: 0.0 } } else { Job::Waiting });
        self.order.push_back((id.to_owned(), target));
        true
    }

    /// Removes a job; when it was the running one, the next starts.
    pub fn cancel(&mut self, rows: &mut [Row], id: &str) {
        let Some(pos) = self.order.iter().position(|(q, _)| q == id) else { return };
        self.order.remove(pos);
        if let Some(row) = rows.iter_mut().find(|r| r.app.id == id) {
            row.job = None;
        }
        if pos == 0 {
            self.start_front(rows);
        }
    }

    /// Advances the running job by `dt` seconds at `per_second` progress; finishes it at 1.0
    /// (installed = latest, or unchanged for a reinstall) and starts the next.
    /// Returns true while anything is queued.
    pub fn tick(&mut self, rows: &mut [Row], dt: f32, per_second: f32) -> bool {
        let Some((front, target)) = self.order.front().cloned() else { return false };
        let Some(row) = rows.iter_mut().find(|r| r.app.id == front) else {
            self.order.pop_front();
            self.start_front(rows);
            return !self.order.is_empty();
        };
        let progress = match row.job {
            Some(Job::Running { progress }) => progress,
            _ => 0.0,
        };
        let next = (progress + dt.max(0.0) * per_second).min(1.0);
        if next >= 1.0 {
            if target == Target::Latest {
                row.installed = row.latest.clone();
            }
            row.job = None;
            self.order.pop_front();
            self.start_front(rows);
        } else {
            row.job = Some(Job::Running { progress: next });
        }
        !self.order.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    fn start_front(&mut self, rows: &mut [Row]) {
        if let Some((front, _)) = self.order.front()
            && let Some(row) = rows.iter_mut().find(|r| &r.app.id == front)
        {
            row.job = Some(Job::Running { progress: 0.0 });
        }
    }
}

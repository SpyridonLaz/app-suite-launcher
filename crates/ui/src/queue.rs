//! The install queue: one job at a time, in the order asked; the rest wait. The UI owns the order;
//! the backend runs whatever `pump` hands out and reports back with `progress` / `finish`.

use std::collections::VecDeque;

use semver::Version;

use crate::model::{Job, Row};

#[derive(Debug, Default)]
pub struct InstallQueue {
    order: VecDeque<(String, Version)>,
    /// The front job has been handed to the backend.
    started: bool,
}

/// What `cancel` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cancelled {
    /// It was waiting; it is gone.
    Removed,
    /// It is running; the backend must be told, and `finish` comes when it stops.
    MustStopRunning,
    NotQueued,
}

impl InstallQueue {
    /// Queues `version` of `id`. Returns false for an unknown id, an app that already has a job,
    /// or a version the row doesn't offer as installable.
    pub fn push(&mut self, rows: &mut [Row], id: &str, version: Version) -> bool {
        let Some(row) = rows.iter_mut().find(|r| r.app.id == id) else { return false };
        if row.job.is_some() || self.order.iter().any(|(q, _)| q == id) || !row.offers(&version) {
            return false;
        }
        row.job = Some(Job::Waiting);
        self.order.push_back((id.to_owned(), version));
        true
    }

    /// The job to start now, if the front one isn't started yet.
    pub fn pump(&mut self, rows: &mut [Row]) -> Option<(String, Version)> {
        if self.started {
            return None;
        }
        let (id, version) = self.order.front().cloned()?;
        self.started = true;
        if let Some(row) = rows.iter_mut().find(|r| r.app.id == id) {
            row.job = Some(Job::Running { progress: 0.0 });
        }
        Some((id, version))
    }

    pub fn progress(&mut self, rows: &mut [Row], id: &str, progress: f32) {
        if self.running() != Some(id) {
            return;
        }
        if let Some(row) = rows.iter_mut().find(|r| r.app.id == id) {
            row.job = Some(Job::Running { progress: progress.clamp(0.0, 1.0) });
        }
    }

    /// The running job ended (installed, failed or cancelled). Ignored for any other id.
    pub fn finish(&mut self, rows: &mut [Row], id: &str) -> bool {
        if self.running() != Some(id) {
            return false;
        }
        self.order.pop_front();
        self.started = false;
        if let Some(row) = rows.iter_mut().find(|r| r.app.id == id) {
            row.job = None;
        }
        true
    }

    pub fn cancel(&mut self, rows: &mut [Row], id: &str) -> Cancelled {
        let Some(pos) = self.order.iter().position(|(q, _)| q == id) else { return Cancelled::NotQueued };
        if pos == 0 && self.started {
            return Cancelled::MustStopRunning;
        }
        self.order.remove(pos);
        if let Some(row) = rows.iter_mut().find(|r| r.app.id == id) {
            row.job = None;
        }
        Cancelled::Removed
    }

    /// Drops waiting jobs whose app left the catalog. The running one is left to finish.
    pub fn retain_known(&mut self, rows: &[Row]) {
        let started = self.started;
        let mut index = 0;
        self.order.retain(|(id, _)| {
            let keep = (index == 0 && started) || rows.iter().any(|r| &r.app.id == id);
            index += 1;
            keep
        });
    }

    pub fn running(&self) -> Option<&str> {
        if self.started { self.order.front().map(|(id, _)| id.as_str()) } else { None }
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }
}

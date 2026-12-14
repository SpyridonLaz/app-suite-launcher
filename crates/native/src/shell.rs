//! One launcher per user: the first one holds an exclusive lock on `launcher.lock` in the data
//! folder (released by the OS when the process exits, even after a crash). A second launch finds
//! it locked, leaves a `show-request` file next to it and exits; the first one notices the file
//! and shows its window. A launcher started by the self-update "Restart" waits for the old one to
//! exit instead.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The command-line flag the self-update restart passes to the new launcher.
pub const RESTARTED_FLAG: &str = "--restarted";
/// How long a restarted launcher waits for the old one to exit.
pub const RESTART_WAIT: Duration = Duration::from_secs(20);
/// How often the running launcher looks for a show request.
pub const SHOW_POLL: Duration = Duration::from_millis(250);

const LOCK_FILE: &str = "launcher.lock";
const SHOW_REQUEST_FILE: &str = "show-request";

/// What `claim` found.
#[derive(Debug)]
pub enum Instance {
    /// This is the only launcher; keep the value alive for the life of the process.
    First(Claim),
    /// Another launcher holds the lock (it has been asked to show its window).
    AlreadyRunning,
}

/// Holds the lock while alive.
#[derive(Debug)]
pub struct Claim {
    _lock: Option<File>,
    dir: PathBuf,
}

/// Claims the single-instance lock in `dir` (created if missing). With `wait`, retries until the
/// previous launcher has exited or `wait` has passed; if another launcher still holds it, leaves
/// it a show request. If the lock file can't be used at all, runs anyway (never refuses to open).
pub fn claim(dir: &Path, wait: Option<Duration>) -> Instance {
    let _ = std::fs::create_dir_all(dir);
    let Ok(file) = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join(LOCK_FILE))
    else {
        return Instance::First(Claim { _lock: None, dir: dir.to_owned() });
    };
    let deadline = wait.map(|w| Instant::now() + w);
    loop {
        match file.try_lock() {
            Ok(()) => {
                // A request left before this launcher started is answered by starting.
                let _ = std::fs::remove_file(dir.join(SHOW_REQUEST_FILE));
                return Instance::First(Claim { _lock: Some(file), dir: dir.to_owned() });
            }
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(_)) => {
                return Instance::First(Claim { _lock: None, dir: dir.to_owned() });
            }
        }
        match deadline {
            Some(deadline) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(200)),
            _ => break,
        }
    }
    let _ = std::fs::write(dir.join(SHOW_REQUEST_FILE), b"");
    Instance::AlreadyRunning
}

impl Claim {
    /// Calls `on_show` (on a background thread) each time another launch asks this one to show.
    pub fn listen_for_show(&self, on_show: impl Fn() + Send + 'static) {
        let request = self.dir.join(SHOW_REQUEST_FILE);
        let _ = std::thread::Builder::new().name("suite-show-listener".into()).spawn(move || {
            loop {
                std::thread::sleep(SHOW_POLL);
                if std::fs::remove_file(&request).is_ok() {
                    on_show();
                }
            }
        });
    }
}

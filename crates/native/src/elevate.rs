//! Running a program with administrator rights (the UAC prompt). The launcher itself never runs
//! elevated: only an installer or uninstaller it has just verified is started this way.
//!
//! Uses ShellExecuteEx's `runas` verb through the `runas` crate (no `unsafe` here, no shell, no
//! PowerShell or cmd).

use std::fmt;
use std::path::Path;

/// What `runas` reports when the program didn't start (the user declined the UAC prompt, or
/// Windows refused).
const NOT_STARTED: i32 = -1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevateError {
    /// The program never ran: the UAC prompt was declined or couldn't be shown.
    NotStarted,
    /// The program ran and failed (exit code).
    Failed(i32),
    Io(String),
}

impl fmt::Display for ElevateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStarted => f.write_str("administrator permission wasn't given (the Windows prompt was declined)"),
            Self::Failed(code) => write!(f, "the installer stopped with exit code {code}"),
            Self::Io(e) => write!(f, "couldn't start the installer: {e}"),
        }
    }
}

impl std::error::Error for ElevateError {}

/// Runs `exe` with `args` as administrator and waits for it. Ok when it exits with 0.
/// `args` must not contain backslashes before a quote (paths: use `/`, see [`inno_dir`]).
pub fn run_elevated(exe: &Path, args: &[String]) -> Result<(), ElevateError> {
    let status =
        runas::Command::new(exe).args(args).show(true).status().map_err(|e| ElevateError::Io(e.to_string()))?;
    match status.code() {
        Some(0) => Ok(()),
        Some(NOT_STARTED) | None => Err(ElevateError::NotStarted),
        Some(code) => Err(ElevateError::Failed(code)),
    }
}

/// An Inno Setup `/DIR=` switch for `dir`. Slashes, not backslashes: the `runas` crate doubles
/// backslashes when it quotes a value with spaces (`C:\Program Files\x`), and Inno reads them
/// literally. Inno accepts `/` in paths.
pub fn inno_dir(dir: &Path) -> String {
    format!("/DIR={}", dir.to_string_lossy().replace('\\', "/"))
}

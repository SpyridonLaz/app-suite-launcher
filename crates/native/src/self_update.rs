//! The launcher updating itself.
//!
//! The launcher is installed per machine (Program Files), so a running exe can't just be swapped.
//! Instead: download `app-suite-launcher-<v>-win-x64-setup.exe` → SHA-256 check against the
//! release's `SHA256SUMS.txt` → run it as administrator (UAC prompt) with `/RELAUNCH=1`. The
//! installer closes this launcher, replaces the files and starts the new version. A failure
//! before the installer runs leaves everything as it was.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use semver::Version;

use crate::LAUNCHER_REPO;
use crate::github::{Client, Release};
use crate::install::{InstallError, Stage};
use crate::paths::Paths;
use crate::setup::{self, Runner};

/// The launcher's exe name, on disk.
pub const LAUNCHER_EXE: &str = "app-suite-launcher.exe";

/// `app-suite-launcher-<version>-win-x64-setup.exe`, as `release.yml` names it.
pub fn asset_name(version: &Version) -> String {
    format!("app-suite-launcher-{version}-win-x64-setup.exe")
}

/// `<exe>.old` and `<exe>.new`: what the earlier in-place updater left next to the exe.
pub fn leftover_paths(exe: &Path) -> [PathBuf; 2] {
    [with_suffix(exe, ".old"), with_suffix(exe, ".new")]
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Deletes what an earlier update left next to `exe`. Best effort: called at every start.
pub fn cleanup(exe: &Path) {
    for path in leftover_paths(exe) {
        let _ = fs::remove_file(path);
    }
}

/// Why this exe must not update itself, if it mustn't: a dev build, or an exe that isn't the
/// launcher (`cargo run`, a renamed copy, which the installer wouldn't replace).
pub fn refuse_reason(exe: &Path) -> Option<String> {
    if cfg!(debug_assertions) {
        return Some("this is a development build".into());
    }
    let name = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    (name != LAUNCHER_EXE).then(|| format!("the running exe is `{name}`, not `{LAUNCHER_EXE}`"))
}

/// Downloads and verifies the launcher's setup for `version` from `release`, then runs it as
/// administrator. `progress(stage, 0.0..=1.0)` returns false to cancel (only before it runs).
pub fn update(
    client: &Client,
    paths: &Paths,
    release: &Release,
    version: &Version,
    exe: &Path,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    update_with(client, paths, release, version, exe, progress, &setup::elevated)
}

/// [`update`] with the way the setup is started chosen by the caller (tests don't prompt).
pub fn update_with(
    client: &Client,
    paths: &Paths,
    release: &Release,
    version: &Version,
    exe: &Path,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
    run: Runner<'_>,
) -> Result<(), InstallError> {
    if let Some(reason) = refuse_reason(exe) {
        return Err(InstallError::Io(format!("can't update in place: {reason}")));
    }
    let name = asset_name(version);
    let asset =
        release.assets.iter().find(|a| a.name == name).ok_or_else(|| InstallError::MissingAsset(name.clone()))?;
    let file = paths.cache_dir().join("launcher-update").join(&name);
    let locked = setup::download_verified(client, LAUNCHER_REPO, release, asset, &file, progress)?;
    if !progress(Stage::Installing, 0.0) {
        drop(locked);
        let _ = fs::remove_file(&file);
        return Err(InstallError::Cancelled);
    }
    let args = ["/SILENT".to_owned(), "/NORESTART".into(), "/SUPPRESSMSGBOXES".into(), "/RELAUNCH=1".into()];
    let outcome = run(&file, &args).map_err(InstallError::Elevate);
    drop(locked);
    let _ = fs::remove_file(&file);
    outcome
}

/// Where the installed launcher lives after an update (the per-machine install), else `exe`.
pub fn installed_exe(exe: &Path) -> PathBuf {
    let installed = setup::program_files().join("App Suite Launcher").join(LAUNCHER_EXE);
    if installed.is_file() { installed } else { exe.to_path_buf() }
}

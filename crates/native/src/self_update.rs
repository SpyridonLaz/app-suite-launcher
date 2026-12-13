//! The launcher updating itself while it runs.
//!
//! Windows won't let a running exe be overwritten, but it can be renamed. So:
//! download `app-suite-launcher-<v>-win-x64.zip` → SHA-256 check against the release's
//! `SHA256SUMS.txt` → extract into the cache → copy the new exe next to the running one as
//! `<exe>.new` → rename the running exe to `<exe>.old` → rename `<exe>.new` to `<exe>`.
//! The new version runs from the next start; [`cleanup`] deletes the leftovers then.
//! Any failure before the last rename leaves the running exe where it was.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use sha2::{Digest, Sha256};
use suite_core::Sha256Sums;
use suite_core::checksums::MAX_SUMS_BYTES;

use crate::LAUNCHER_REPO;
use crate::github::{Client, Release};
use crate::install::{self, HashingWriter, InstallError, MAX_PACKAGE_BYTES, SUMS_ASSET, Stage, io_err};
use crate::paths::Paths;

/// The launcher's exe name, inside its zip and on disk.
pub const LAUNCHER_EXE: &str = "app-suite-launcher.exe";

/// `app-suite-launcher-<version>-win-x64.zip`, as `release.yml` names it.
pub fn asset_name(version: &Version) -> String {
    format!("app-suite-launcher-{version}-win-x64.zip")
}

/// `<exe>.old` (the replaced exe) and `<exe>.new` (a copy not yet swapped in).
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

/// Why this exe must not replace itself, if it mustn't: a dev build, or an exe that isn't the
/// launcher (`cargo run`, a renamed copy).
pub fn refuse_reason(exe: &Path) -> Option<String> {
    if cfg!(debug_assertions) {
        return Some("this is a development build".into());
    }
    let name = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    (name != LAUNCHER_EXE).then(|| format!("the running exe is `{name}`, not `{LAUNCHER_EXE}`"))
}

/// Downloads, verifies and swaps in `version` from `release` over the running `exe`.
/// `progress(stage, 0.0..=1.0)` returns false to cancel (only before the swap).
pub fn update(
    client: &Client,
    paths: &Paths,
    release: &Release,
    version: &Version,
    exe: &Path,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    if let Some(reason) = refuse_reason(exe) {
        return Err(InstallError::Io(format!("can't update in place: {reason}")));
    }
    let name = asset_name(version);
    let asset =
        release.assets.iter().find(|a| a.name == name).ok_or_else(|| InstallError::MissingAsset(name.clone()))?;
    let sums_asset = release
        .assets
        .iter()
        .find(|a| a.name == SUMS_ASSET)
        .ok_or_else(|| InstallError::MissingAsset(SUMS_ASSET.to_owned()))?;
    if asset.size > MAX_PACKAGE_BYTES {
        return Err(InstallError::TooLarge);
    }

    let mut sums_bytes = Vec::new();
    client.download_asset(LAUNCHER_REPO, sums_asset, MAX_SUMS_BYTES as u64, &mut sums_bytes, &mut |_| true)?;
    let sums_text = String::from_utf8(sums_bytes).map_err(|_| InstallError::Checksums("not UTF-8".into()))?;
    let sums = Sha256Sums::parse(&sums_text).map_err(|e| InstallError::Checksums(e.to_string()))?;
    if sums.digest_for(&name).is_none() {
        return Err(InstallError::Checksums(format!("no line for `{name}`")));
    }

    let work = paths.cache_dir().join("launcher-update");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(io_err)?;
    let result = download_verify_stage(client, asset, &name, &sums, &work, exe, progress);
    let _ = fs::remove_dir_all(&work);
    result?;
    swap(exe, &with_suffix(exe, ".new"))
}

fn download_verify_stage(
    client: &Client,
    asset: &crate::github::Asset,
    name: &str,
    sums: &Sha256Sums,
    work: &Path,
    exe: &Path,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    let zip = work.join(name);
    let total = asset.size.max(1);
    let file = File::create(&zip).map_err(io_err)?;
    let mut writer = HashingWriter { inner: BufWriter::new(file), hasher: Sha256::new() };
    client.download_asset(LAUNCHER_REPO, asset, MAX_PACKAGE_BYTES, &mut writer, &mut |done| {
        progress(Stage::Downloading, (done as f32 / total as f32).min(1.0))
    })?;
    let HashingWriter { mut inner, hasher } = writer;
    inner.flush().map_err(io_err)?;
    drop(inner);
    let digest: [u8; 32] = hasher.finalize().into();
    if !progress(Stage::Verifying, 0.0) {
        return Err(InstallError::Cancelled);
    }
    sums.verify(name, &digest).map_err(|_| InstallError::ChecksumMismatch)?;

    let unpacked = work.join("unpacked");
    fs::create_dir_all(&unpacked).map_err(io_err)?;
    install::extract(&zip, &unpacked, &mut |f| progress(Stage::Extracting, f))?;
    let new_exe = unpacked.join(LAUNCHER_EXE);
    if !new_exe.is_file() {
        return Err(InstallError::MissingExe(LAUNCHER_EXE.to_owned()));
    }
    if !progress(Stage::Extracting, 1.0) {
        return Err(InstallError::Cancelled);
    }
    // Copy, not rename: the cache and the install folder may be on different drives.
    let staged = with_suffix(exe, ".new");
    if let Err(e) = fs::copy(&new_exe, &staged) {
        let _ = fs::remove_file(&staged);
        return Err(io_err(e));
    }
    Ok(())
}

/// Replaces `exe` (which may be running) with `new`: `exe` → `<exe>.old`, `new` → `exe`.
/// On failure `exe` is put back and `new` removed, so the launcher still starts.
pub fn swap(exe: &Path, new: &Path) -> Result<(), InstallError> {
    let old = with_suffix(exe, ".old");
    if old.exists()
        && let Err(e) = fs::remove_file(&old)
    {
        let _ = fs::remove_file(new);
        return Err(InstallError::InUse(format!("can't remove the previous `{}`: {e}", old.display())));
    }
    if let Err(e) = fs::rename(exe, &old) {
        let _ = fs::remove_file(new);
        return Err(InstallError::InUse(e.to_string()));
    }
    if let Err(e) = fs::rename(new, exe) {
        let _ = fs::rename(&old, exe);
        let _ = fs::remove_file(new);
        return Err(io_err(e));
    }
    Ok(())
}

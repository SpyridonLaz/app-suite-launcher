//! Download → SHA-256 check → bounded, path-checked extract → atomic swap into
//! `apps\<id>\<version>\` → state.json. Nothing is extracted before the checksum matches, and the
//! previous version stays in place until the new one is complete.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use sha2::{Digest, Sha256};
use suite_core::checksums::MAX_SUMS_BYTES;
use suite_core::{AppEntry, Sha256Sums};

use crate::github::{Client, FetchError, Release};
use crate::paths::Paths;
use crate::state::State;

pub const SUMS_ASSET: &str = "SHA256SUMS.txt";
/// Largest package accepted (compressed).
pub const MAX_PACKAGE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Largest total size after extraction.
pub const MAX_UNPACKED_BYTES: u64 = 16 * 1024 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Downloading,
    Verifying,
    Extracting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    MissingAsset(String),
    Fetch(FetchError),
    Checksums(String),
    ChecksumMismatch,
    UnsafeEntry(String),
    TooLarge,
    MissingExe(String),
    /// The installed copy couldn't be replaced, usually because the app is running.
    InUse(String),
    Io(String),
    Cancelled,
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingAsset(name) => write!(f, "the release has no `{name}`"),
            Self::Fetch(e) => write!(f, "download failed: {e}"),
            Self::Checksums(e) => write!(f, "{SUMS_ASSET} is unusable: {e}"),
            Self::ChecksumMismatch => {
                f.write_str("the download doesn't match its SHA-256 checksum; nothing was installed")
            }
            Self::UnsafeEntry(e) => write!(f, "the package has an unsafe entry ({e}); nothing was installed"),
            Self::TooLarge => f.write_str("the package is too large"),
            Self::MissingExe(exe) => write!(f, "the package doesn't contain `{exe}`"),
            Self::InUse(e) => write!(f, "couldn't replace the installed copy — close the app and try again ({e})"),
            Self::Io(e) => write!(f, "disk error: {e}"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for InstallError {}

impl From<FetchError> for InstallError {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Cancelled => Self::Cancelled,
            FetchError::TooLarge => Self::TooLarge,
            other => Self::Fetch(other),
        }
    }
}

pub(crate) fn io_err(e: io::Error) -> InstallError {
    InstallError::Io(e.to_string())
}

/// Installs `version` of `app` from `release`. `progress(stage, 0.0..=1.0)` returns false to cancel.
pub fn install(
    client: &Client,
    paths: &Paths,
    app: &AppEntry,
    release: &Release,
    version: &Version,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    let asset_name = app.asset_name(version);
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == asset_name)
        .ok_or_else(|| InstallError::MissingAsset(asset_name.clone()))?;
    let sums_asset = release
        .assets
        .iter()
        .find(|a| a.name == SUMS_ASSET)
        .ok_or_else(|| InstallError::MissingAsset(SUMS_ASSET.to_owned()))?;
    if asset.size > MAX_PACKAGE_BYTES {
        return Err(InstallError::TooLarge);
    }
    // A corrupt state file must stop us before anything is swapped in.
    State::load(&paths.state_file()).map_err(io_err)?;

    // 1. Checksums first: no point downloading a package that can't be verified.
    let mut sums_bytes = Vec::new();
    client.download_asset(&app.repo.to_string(), sums_asset, MAX_SUMS_BYTES as u64, &mut sums_bytes, &mut |_| true)?;
    let sums_text = String::from_utf8(sums_bytes).map_err(|_| InstallError::Checksums("not UTF-8".into()))?;
    let sums = Sha256Sums::parse(&sums_text).map_err(|e| InstallError::Checksums(e.to_string()))?;
    if sums.digest_for(&asset_name).is_none() {
        return Err(InstallError::Checksums(format!("no line for `{asset_name}`")));
    }

    // 2. Download, hashing as we go.
    let cache = paths.cache_dir();
    fs::create_dir_all(&cache).map_err(io_err)?;
    let part = cache.join(format!("{asset_name}.part"));
    let result = download_and_extract(client, paths, app, version, asset, &asset_name, &sums, &part, progress);
    let _ = fs::remove_file(&part);
    result?;

    // 3. Record it.
    let state_file = paths.state_file();
    let mut state = State::load(&state_file).map_err(io_err)?;
    state.installed.insert(app.id.clone(), version.clone());
    state.save(&state_file).map_err(io_err)?;

    // 4. Old versions: best effort (a running old copy stays until the next install).
    remove_other_versions(paths, &app.id, version);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn download_and_extract(
    client: &Client,
    paths: &Paths,
    app: &AppEntry,
    version: &Version,
    asset: &crate::github::Asset,
    asset_name: &str,
    sums: &Sha256Sums,
    part: &Path,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    let total = asset.size.max(1);
    let file = File::create(part).map_err(io_err)?;
    let mut writer = HashingWriter { inner: BufWriter::new(file), hasher: Sha256::new() };
    client.download_asset(&app.repo.to_string(), asset, MAX_PACKAGE_BYTES, &mut writer, &mut |done| {
        progress(Stage::Downloading, (done as f32 / total as f32).min(1.0))
    })?;
    let HashingWriter { mut inner, hasher } = writer;
    inner.flush().map_err(io_err)?;
    drop(inner);
    let digest: [u8; 32] = hasher.finalize().into();

    if !progress(Stage::Verifying, 0.0) {
        return Err(InstallError::Cancelled);
    }
    sums.verify(asset_name, &digest).map_err(|_| InstallError::ChecksumMismatch)?;

    let app_dir = paths.app_dir(&app.id);
    let staging = app_dir.join(format!(".staging-{version}"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(io_err)?;
    let extracted = extract(part, &staging, &mut |f| progress(Stage::Extracting, f)).and_then(|()| {
        let exe = staging.join(&app.exe);
        if exe.is_file() { Ok(()) } else { Err(InstallError::MissingExe(app.exe.clone())) }
    });
    if let Err(e) = extracted {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    swap_into_place(&staging, &paths.version_dir(&app.id, version))
}

/// Moves `staging` to `target`. An existing `target` (reinstall) is moved aside first and deleted
/// only after the swap, so a failure leaves the previous copy usable.
fn swap_into_place(staging: &Path, target: &Path) -> Result<(), InstallError> {
    let aside = target.with_file_name(format!(
        ".old-{}",
        target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    ));
    let had_old = target.exists();
    if had_old {
        let _ = fs::remove_dir_all(&aside);
        if let Err(e) = fs::rename(target, &aside) {
            let _ = fs::remove_dir_all(staging);
            return Err(InstallError::InUse(e.to_string()));
        }
    }
    if let Err(e) = fs::rename(staging, target) {
        if had_old {
            let _ = fs::rename(&aside, target);
        }
        let _ = fs::remove_dir_all(staging);
        return Err(io_err(e));
    }
    if had_old {
        let _ = fs::remove_dir_all(&aside);
    }
    Ok(())
}

fn remove_other_versions(paths: &Paths, id: &str, keep: &Version) {
    let keep = keep.to_string();
    let Ok(entries) = fs::read_dir(paths.app_dir(id)) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() != keep && entry.path().is_dir() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub(crate) struct HashingWriter<W: Write> {
    pub(crate) inner: W,
    pub(crate) hasher: Sha256,
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Extracts `zip_path` into the empty folder `dest`. Every entry is checked before it is written:
/// relative `/` paths only, no `..`, no drive letters, no links, no Windows device names, no
/// duplicates; total size and entry count are capped by what is actually written, not by headers.
pub fn extract(zip_path: &Path, dest: &Path, progress: &mut dyn FnMut(f32) -> bool) -> Result<(), InstallError> {
    let file = File::open(zip_path).map_err(io_err)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| InstallError::UnsafeEntry(format!("not a zip: {e}")))?;
    let count = archive.len();
    if count > MAX_ENTRIES {
        return Err(InstallError::TooLarge);
    }
    let mut written = 0u64;
    for i in 0..count {
        if !progress(i as f32 / count.max(1) as f32) {
            return Err(InstallError::Cancelled);
        }
        let mut entry = archive.by_index(i).map_err(|e| InstallError::UnsafeEntry(e.to_string()))?;
        let name = entry.name().to_owned();
        if entry.is_symlink() {
            return Err(InstallError::UnsafeEntry(format!("`{name}` is a link")));
        }
        let relative = safe_relative_path(&name).map_err(InstallError::UnsafeEntry)?;
        let Some(relative) = relative else { continue }; // the root folder entry itself
        let out = dest.join(&relative);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(io_err)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(io_err)?;
        }
        // create_new: a second entry with the same (case-insensitive on Windows) name fails here.
        let file = fs::OpenOptions::new().write(true).create_new(true).open(&out).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                InstallError::UnsafeEntry(format!("`{name}` appears twice"))
            } else {
                io_err(e)
            }
        })?;
        let mut out_file = BufWriter::new(file);
        let budget = MAX_UNPACKED_BYTES - written;
        let copied = io::copy(&mut Read::take(&mut entry, budget + 1), &mut out_file).map_err(io_err)?;
        out_file.flush().map_err(io_err)?;
        written += copied;
        if written > MAX_UNPACKED_BYTES {
            return Err(InstallError::TooLarge);
        }
    }
    progress(1.0);
    Ok(())
}

/// A zip entry name → a safe relative path, `Ok(None)` for an empty name (root folder entry).
pub fn safe_relative_path(name: &str) -> Result<Option<PathBuf>, String> {
    if name.contains('\\') {
        return Err(format!("`{name}` uses `\\`"));
    }
    if name.starts_with('/') || name.contains(':') {
        return Err(format!("`{name}` is an absolute path"));
    }
    if name.chars().any(char::is_control) {
        return Err(format!("`{}` has control characters", name.escape_debug()));
    }
    let trimmed = name.strip_suffix('/').unwrap_or(name);
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut path = PathBuf::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(format!("`{name}` has an empty, `.` or `..` part"));
        }
        if part.ends_with('.') || part.ends_with(' ') {
            return Err(format!("`{name}` has a part ending in a dot or space"));
        }
        if is_reserved_device_name(part) {
            return Err(format!("`{name}` uses a Windows device name"));
        }
        path.push(part);
    }
    Ok(Some(path))
}

fn is_reserved_device_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && ["¹", "²", "³"].iter().any(|s| stem[3..] == **s))
}

/// Removes an installed app: its folder and its state entry.
pub fn uninstall(paths: &Paths, id: &str) -> Result<(), InstallError> {
    let dir = paths.app_dir(id);
    if dir.exists() {
        // Rename first: fails cleanly (nothing deleted) if the app is running.
        let doomed = paths.apps_dir().join(format!(".remove-{id}"));
        let _ = fs::remove_dir_all(&doomed);
        fs::rename(&dir, &doomed).map_err(|e| InstallError::InUse(e.to_string()))?;
        let _ = fs::remove_dir_all(&doomed);
    }
    let state_file = paths.state_file();
    let mut state = State::load(&state_file).map_err(io_err)?;
    if state.installed.remove(id).is_some() {
        state.save(&state_file).map_err(io_err)?;
    }
    Ok(())
}

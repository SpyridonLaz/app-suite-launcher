//! Download → SHA-256 check → bounded, path-checked extract → atomic swap into
//! `<folder>\<id>\<version>\` → state.json. Nothing is extracted before the checksum matches, and
//! the previous version stays in place until the new one is complete.
//!
//! `<folder>` is the launcher's own `apps\` unless the user picked another folder for the app's first
//! install. A picked folder gets a `MARKER` file in `<folder>\<id>\`; the launcher never writes into,
//! cleans up or deletes a `<folder>\<id>\` that it didn't create.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use sha2::{Digest, Sha256};
use suite_core::checksums::MAX_SUMS_BYTES;
use suite_core::{AppEntry, AssetIssue, Sha256Sums};

use crate::github::{Client, FetchError, Release};
use crate::paths::Paths;
use crate::state::State;

pub const SUMS_ASSET: &str = "SHA256SUMS.txt";
/// Largest package accepted (compressed).
pub const MAX_PACKAGE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Largest total size after extraction.
pub const MAX_UNPACKED_BYTES: u64 = 16 * 1024 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 100_000;
/// Marks `<picked folder>\<id>\` as made by the launcher.
pub const MARKER: &str = ".app-suite";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Downloading,
    Verifying,
    Extracting,
    /// The app's own setup is running (UAC prompt, then its progress window).
    Installing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    MissingAsset(String),
    /// The release has no package this launcher can pick for the app.
    NoPackage(AssetIssue),
    Fetch(FetchError),
    Checksums(String),
    ChecksumMismatch,
    UnsafeEntry(String),
    TooLarge,
    MissingExe(String),
    /// No exe was named and the package root doesn't hold exactly one `.exe`.
    NoExe(String),
    /// The installed copy couldn't be replaced, usually because the app is running.
    InUse(String),
    /// The picked folder isn't usable: not absolute, or it already holds a `<id>` folder the
    /// launcher didn't create.
    BadFolder(String),
    /// The picked folder can't be written to (e.g. Program Files without admin rights).
    NoWriteAccess(String),
    /// The app's setup or uninstaller couldn't run as administrator, or failed.
    Elevate(crate::elevate::ElevateError),
    Io(String),
    Cancelled,
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingAsset(name) => write!(f, "the release has no `{name}`"),
            Self::NoPackage(issue) => issue.fmt(f),
            Self::NoExe(why) => write!(f, "can't tell which program to start: {why}"),
            Self::Fetch(e) => write!(f, "download failed: {e}"),
            Self::Checksums(e) => write!(f, "{SUMS_ASSET} is unusable: {e}"),
            Self::ChecksumMismatch => {
                f.write_str("the download doesn't match its SHA-256 checksum; nothing was installed")
            }
            Self::UnsafeEntry(e) => write!(f, "the package has an unsafe entry ({e}); nothing was installed"),
            Self::TooLarge => f.write_str("the package is too large"),
            Self::MissingExe(exe) => write!(f, "the package doesn't contain `{exe}`"),
            Self::BadFolder(why) => write!(f, "can't install there: {why}"),
            Self::NoWriteAccess(dir) => write!(
                f,
                "can't write to {dir}. Choose a folder your account can write to (Program Files needs administrator rights)"
            ),
            Self::InUse(e) => write!(f, "couldn't replace the installed copy — close the app and try again ({e})"),
            Self::Elevate(e) => e.fmt(f),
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

/// Installs `version` of `app` from `release` where it is already installed, else in the
/// launcher's `apps\` folder. `progress(stage, 0.0..=1.0)` returns false to cancel.
pub fn install(
    client: &Client,
    paths: &Paths,
    app: &AppEntry,
    release: &Release,
    version: &Version,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    install_into(client, paths, app, release, version, None, progress)
}

/// Like `install`, but a first install goes into `<folder>\<id>\` when `folder` is given. An app
/// that is already installed stays where it is (`folder` is ignored), so its files never split.
#[allow(clippy::too_many_arguments)]
pub fn install_into(
    client: &Client,
    paths: &Paths,
    app: &AppEntry,
    release: &Release,
    version: &Version,
    folder: Option<&Path>,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    // An app that ships its own setup.exe is installed by running it (UAC), not by unpacking a zip.
    if let Some(setup) =
        app.pick_setup(release.assets.iter().map(|a| a.name.as_str())).map_err(InstallError::NoPackage)?
    {
        return crate::setup::install_setup(client, paths, app, release, version, &setup, folder, progress);
    }
    let asset_name =
        app.pick_asset(version, release.assets.iter().map(|a| a.name.as_str())).map_err(InstallError::NoPackage)?;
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
    let state = State::load(&paths.state_file()).map_err(io_err)?;
    // An app installed by its own setup.exe is never overlaid with a zip: the two layouts would mix.
    if state.setups.contains_key(&app.id) {
        return Err(InstallError::Io(
            "this app was installed with its own setup, but this release has none; uninstall it first".to_owned(),
        ));
    }
    let location = target_location(paths, &state, &app.id, folder)?;
    let app_dir = match &location {
        Some(base) => base.join(&app.id),
        None => state.app_dir(paths, &app.id),
    };
    // Made for this install: undone if it fails, so a cancelled first install leaves nothing behind.
    let claimed = match location {
        Some(_) => claim_app_dir(&app_dir)?,
        None => false,
    };
    let mut fetch = || -> Result<(), InstallError> {
        fetch_and_record(client, paths, app, version, asset, sums_asset, &asset_name, &app_dir, &location, progress)
    };
    let result = fetch();
    if result.is_err() && claimed {
        // Claimed by this install (it was missing or empty), so everything in it is ours.
        let _ = fs::remove_dir_all(&app_dir);
    }
    result?;

    // 4. Old versions: best effort (a running old copy stays until the next install).
    remove_other_versions(&app_dir, version);
    Ok(())
}

/// Steps 1–3 of an install: checksums, download + extract + swap, state.json.
#[allow(clippy::too_many_arguments)]
fn fetch_and_record(
    client: &Client,
    paths: &Paths,
    app: &AppEntry,
    version: &Version,
    asset: &crate::github::Asset,
    sums_asset: &crate::github::Asset,
    asset_name: &str,
    app_dir: &Path,
    location: &Option<PathBuf>,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    // 1. Checksums first: no point downloading a package that can't be verified.
    let mut sums_bytes = Vec::new();
    client.download_asset(&app.repo.to_string(), sums_asset, MAX_SUMS_BYTES as u64, &mut sums_bytes, &mut |_| true)?;
    let sums_text = String::from_utf8(sums_bytes).map_err(|_| InstallError::Checksums("not UTF-8".into()))?;
    let sums = Sha256Sums::parse(&sums_text).map_err(|e| InstallError::Checksums(e.to_string()))?;
    if sums.digest_for(asset_name).is_none() {
        return Err(InstallError::Checksums(format!("no line for `{asset_name}`")));
    }

    // 2. Download, hashing as we go.
    let cache = paths.cache_dir();
    fs::create_dir_all(&cache).map_err(io_err)?;
    let part = cache.join(format!("{asset_name}.part"));
    let result = download_and_extract(client, app_dir, app, version, asset, asset_name, &sums, &part, progress);
    let _ = fs::remove_file(&part);
    result?;

    // 3. Record it.
    let state_file = paths.state_file();
    let mut state = State::load(&state_file).map_err(io_err)?;
    state.installed.insert(app.id.clone(), version.clone());
    if let Some(base) = location {
        state.locations.insert(app.id.clone(), base.clone());
    }
    state.save(&state_file).map_err(io_err)
}

/// The picked folder to record for this install, or `None` to use where the app already is (or
/// the launcher's `apps\`). A folder equal to `apps\` is not recorded.
pub(crate) fn target_location(
    paths: &Paths,
    state: &State,
    id: &str,
    folder: Option<&Path>,
) -> Result<Option<PathBuf>, InstallError> {
    let Some(folder) = folder else { return Ok(None) };
    if state.installed.contains_key(id) {
        return Ok(None);
    }
    if !folder.is_absolute() {
        return Err(InstallError::BadFolder(format!("`{}` is not a full path", folder.display())));
    }
    // Compared as the real folders, so `..`, `\\?\`, junctions or 8.3 names can't hide a match.
    let real = resolve(folder);
    let apps = resolve(&paths.apps_dir());
    if same_dir(&real, &apps) {
        return Ok(None);
    }
    // Inside a folder the launcher manages, updating or removing that app would delete this one.
    let taken = |why: String| Err(InstallError::BadFolder(why));
    if is_within(&real, &apps) {
        return taken(format!("{} is inside the launcher's own app folder. Choose another folder", folder.display()));
    }
    // The other way round: `<folder>\<id>` must not be (or hold) the launcher's app folder.
    let target = real.join(id);
    if same_dir(&target, &apps) || is_within(&apps, &target) {
        return taken(format!("{} would take over the launcher's own app folder", target.display()));
    }
    for other in state.installed.keys().filter(|other| *other != id) {
        let other_dir = resolve(&state.app_dir(paths, other));
        if same_dir(&real, &other_dir) || is_within(&real, &other_dir) {
            return taken(format!("{} is inside the folder of the installed app `{other}`", folder.display()));
        }
    }
    if real.ancestors().any(|dir| dir.join(MARKER).is_file()) {
        return taken(format!("{} is inside a folder Forge Launcher installed an app in", folder.display()));
    }
    Ok(Some(folder.to_path_buf()))
}

/// `path` as the folder it really is: `.`/`..` folded, then its deepest existing part resolved by
/// the file system (junctions, links, 8.3 names, `subst` drives) with the `\\?\` prefix dropped,
/// and the not-yet-existing rest added back.
pub(crate) fn resolve(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut folded = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                folded.pop();
            }
            other => folded.push(other),
        }
    }
    let mut rest = Vec::new();
    let mut base = folded.as_path();
    loop {
        if let Ok(real) = fs::canonicalize(base) {
            let mut out = strip_verbatim(&real);
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                base = parent;
            }
            _ => return folded,
        }
    }
}

/// `\\?\C:\x` → `C:\x`, `\\?\UNC\server\share` → `\\server\share`.
fn strip_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(local) = text.strip_prefix(r"\\?\") {
        PathBuf::from(local)
    } else {
        path.to_path_buf()
    }
}

/// A path for comparing: lower case, `/` as `\`, no trailing separator.
fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

pub(crate) fn same_dir(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

/// `child` is strictly inside `parent`.
pub(crate) fn is_within(child: &Path, parent: &Path) -> bool {
    norm(child).strip_prefix(&norm(parent)).is_some_and(|rest| rest.starts_with('\\'))
}

/// Makes `<picked folder>\<id>\` the launcher's: refuses one that exists with other content and no
/// marker, then creates it and writes the marker. True when the marker is new (this install made it).
fn claim_app_dir(app_dir: &Path) -> Result<bool, InstallError> {
    let marker = app_dir.join(MARKER);
    if marker.is_file() {
        return Ok(false);
    }
    if app_dir.exists() {
        let empty = fs::read_dir(app_dir).map_err(io_err)?.next().is_none();
        if !empty {
            return Err(InstallError::BadFolder(format!(
                "{} already exists and wasn't made by Forge Launcher. Choose another folder",
                app_dir.display()
            )));
        }
    }
    let write = |e: io::Error| match e.kind() {
        io::ErrorKind::PermissionDenied => InstallError::NoWriteAccess(app_dir.display().to_string()),
        _ => io_err(e),
    };
    fs::create_dir_all(app_dir).map_err(write)?;
    fs::write(&marker, b"Installed by Forge Launcher. Uninstall from the launcher.\r\n").map_err(write)?;
    Ok(true)
}

/// True when the launcher may delete or clean `app_dir`: it is in `apps\`, or carries the marker.
fn owned(paths: &Paths, app_dir: &Path) -> bool {
    app_dir.starts_with(paths.apps_dir()) || app_dir.join(MARKER).is_file()
}

#[allow(clippy::too_many_arguments)]
fn download_and_extract(
    client: &Client,
    app_dir: &Path,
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

    let staging = app_dir.join(format!(".staging-{version}"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(io_err)?;
    let extracted = extract(part, &staging, &mut |f| progress(Stage::Extracting, f))
        .and_then(|()| find_exe(&staging, app).map(drop));
    if let Err(e) = extracted {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    swap_into_place(&staging, &app_dir.join(version.to_string()))
}

/// The program to start in an extracted package: the manifest's `exe` when the package has it,
/// else the one `.exe` at the package root. (An older release may predate the manifest's `exe`,
/// so a named exe that is missing falls back to the root one.)
pub fn find_exe(dir: &Path, app: &AppEntry) -> Result<PathBuf, InstallError> {
    if let Some(exe) = &app.exe {
        let named = dir.join(exe);
        if named.is_file() {
            return Ok(named);
        }
    }
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(io_err)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        // Inno Setup's uninstaller sits next to the app's exe.
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("unins")))
        .collect();
    match (found.len(), &app.exe) {
        (1, _) => Ok(found.remove(0)),
        (_, Some(exe)) => Err(InstallError::MissingExe(exe.clone())),
        (0, None) => Err(InstallError::NoExe("the package has no .exe at its root".into())),
        (n, None) => Err(InstallError::NoExe(format!(
            "the package has {n} .exe files at its root; set `exe` in launcher-entry.json"
        ))),
    }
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

/// Deletes the other version folders (and leftover `.staging-*` / `.old-*`) in `app_dir`. Anything
/// else there (a user's own folder) is left alone.
fn remove_other_versions(app_dir: &Path, keep: &Version) {
    let keep = keep.to_string();
    let Ok(entries) = fs::read_dir(app_dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = Version::parse(&name).is_ok() || name.starts_with(".staging-") || name.starts_with(".old-");
        if ours && name != keep && entry.path().is_dir() {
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

/// Removes an installed app: its folder and its state entry. A folder in a picked location is
/// deleted only if it carries the launcher's marker; otherwise only the state entry goes.
pub fn uninstall(paths: &Paths, id: &str) -> Result<(), InstallError> {
    uninstall_keeping(paths, id).map(drop)
}

/// `uninstall`, returning the folder that was left in place because the launcher didn't make it.
pub fn uninstall_keeping(paths: &Paths, id: &str) -> Result<Option<PathBuf>, InstallError> {
    let state_file = paths.state_file();
    let mut state = State::load(&state_file).map_err(io_err)?;
    let dir = state.app_dir(paths, id);
    let mut kept = None;
    if dir.exists() && owned(paths, &dir) {
        // Rename first: fails cleanly (nothing deleted) if the app is running. A fresh name, so a
        // folder of the user's that happens to be called `.remove-<id>` is never touched.
        let doomed = (0..1000)
            .map(|n| dir.with_file_name(if n == 0 { format!(".remove-{id}") } else { format!(".remove-{id}-{n}") }))
            .find(|p| !p.exists())
            .ok_or_else(|| InstallError::Io(format!("no free name next to {}", dir.display())))?;
        fs::rename(&dir, &doomed).map_err(|e| InstallError::InUse(e.to_string()))?;
        let _ = fs::remove_dir_all(&doomed);
    } else if dir.exists() {
        kept = Some(dir);
    }
    let removed = state.installed.remove(id).is_some();
    if state.locations.remove(id).is_some() || removed {
        state.save(&state_file).map_err(io_err)?;
    }
    Ok(kept)
}

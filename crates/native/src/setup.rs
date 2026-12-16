//! Apps that ship their own installer (`<id>-<version>-win-x64-setup.exe`, Inno Setup): download →
//! SHA-256 check → run it as administrator (UAC prompt) into `%ProgramFiles%\<id>` or the picked
//! folder's `<id>`. The app then lives where its installer put it and is removed by its own
//! uninstaller (`unins000.exe`), so it also appears in Windows' installed apps.
//!
//! The launcher never runs elevated. Only the verified installer does, and the verified file is held
//! open (no other writer, no delete) from the second hash until the installer has finished, so it
//! can't be swapped for another file in between.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use sha2::{Digest, Sha256};
use suite_core::checksums::MAX_SUMS_BYTES;
use suite_core::{AppEntry, Sha256Sums};

use crate::elevate::{self, ElevateError};
use crate::github::{Asset, Client, Release};
use crate::install::{self, HashingWriter, InstallError, MAX_PACKAGE_BYTES, SUMS_ASSET, Stage, io_err};
use crate::paths::Paths;
use crate::state::State;

/// Inno Setup's name for an app's uninstaller (the default `UninstallFilesDir`).
pub const UNINSTALLER: &str = "unins000.exe";

/// Starts an installer or uninstaller as administrator with these arguments.
pub type Runner<'a> = &'a dyn Fn(&Path, &[String]) -> Result<(), ElevateError>;

/// The real thing: the UAC prompt.
pub fn elevated(exe: &Path, args: &[String]) -> Result<(), ElevateError> {
    elevate::run_elevated(exe, args)
}

/// `%ProgramFiles%`, where setup apps go unless the user picked a folder.
pub fn program_files() -> PathBuf {
    std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
}

/// Opens `path` for reading so nobody else can write to or delete it while the handle lives.
pub(crate) fn open_locked(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ only
    }
    options.open(path)
}

fn hash_file(file: &mut File) -> std::io::Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hasher.finalize().into());
        }
        hasher.update(&buf[..n]);
    }
}

/// Downloads `asset` from `repo` into `dest`, checks it against `SHA256SUMS.txt`, and returns the
/// locked, verified file. The caller keeps it open while it runs `dest`. Shared with the
/// launcher's own self-update.
pub(crate) fn download_verified(
    client: &Client,
    repo: &str,
    release: &Release,
    asset: &Asset,
    dest: &Path,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<File, InstallError> {
    let sums_asset = release
        .assets
        .iter()
        .find(|a| a.name == SUMS_ASSET)
        .ok_or_else(|| InstallError::MissingAsset(SUMS_ASSET.to_owned()))?;
    if asset.size > MAX_PACKAGE_BYTES {
        return Err(InstallError::TooLarge);
    }
    let mut sums_bytes = Vec::new();
    client.download_asset(repo, sums_asset, MAX_SUMS_BYTES as u64, &mut sums_bytes, &mut |_| true)?;
    let sums_text = String::from_utf8(sums_bytes).map_err(|_| InstallError::Checksums("not UTF-8".into()))?;
    let sums = Sha256Sums::parse(&sums_text).map_err(|e| InstallError::Checksums(e.to_string()))?;
    if sums.digest_for(&asset.name).is_none() {
        return Err(InstallError::Checksums(format!("no line for `{}`", asset.name)));
    }

    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(io_err)?;
    }
    let _ = fs::remove_file(dest);
    let total = asset.size.max(1);
    let result = (|| {
        let mut writer =
            HashingWriter { inner: BufWriter::new(File::create(dest).map_err(io_err)?), hasher: Sha256::new() };
        client.download_asset(repo, asset, MAX_PACKAGE_BYTES, &mut writer, &mut |done| {
            progress(Stage::Downloading, (done as f32 / total as f32).min(1.0))
        })?;
        let HashingWriter { mut inner, hasher } = writer;
        inner.flush().map_err(io_err)?;
        drop(inner);
        let digest: [u8; 32] = hasher.finalize().into();
        if !progress(Stage::Verifying, 0.0) {
            return Err(InstallError::Cancelled);
        }
        sums.verify(&asset.name, &digest).map_err(|_| InstallError::ChecksumMismatch)?;
        // Lock it, then hash what is really on disk: that is what will run.
        let mut locked = open_locked(dest).map_err(io_err)?;
        let again = hash_file(&mut locked).map_err(io_err)?;
        sums.verify(&asset.name, &again).map_err(|_| InstallError::ChecksumMismatch)?;
        Ok(locked)
    })();
    if result.is_err() {
        let _ = fs::remove_file(dest);
    }
    result
}

/// Installs `version` of `app` by running its setup from `release`. `setup_name` is the picked
/// `*-win-x64-setup.exe`.
#[allow(clippy::too_many_arguments)]
pub fn install_setup(
    client: &Client,
    paths: &Paths,
    app: &AppEntry,
    release: &Release,
    version: &Version,
    setup_name: &str,
    folder: Option<&Path>,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
) -> Result<(), InstallError> {
    install_setup_with(client, paths, app, release, version, setup_name, folder, progress, &elevated)
}

/// [`install_setup`] with the way the setup is started chosen by the caller (tests don't prompt).
#[allow(clippy::too_many_arguments)]
pub fn install_setup_with(
    client: &Client,
    paths: &Paths,
    app: &AppEntry,
    release: &Release,
    version: &Version,
    setup_name: &str,
    folder: Option<&Path>,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
    run: Runner<'_>,
) -> Result<(), InstallError> {
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == setup_name)
        .ok_or_else(|| InstallError::MissingAsset(setup_name.to_owned()))?;
    // A corrupt state file must stop us before anything is run.
    let state = State::load(&paths.state_file()).map_err(io_err)?;
    let dir = match state.setups.get(&app.id) {
        Some(dir) => dir.clone(),
        None => {
            let base = install::target_location(paths, &state, &app.id, folder)?.unwrap_or_else(program_files);
            base.join(&app.id)
        }
    };

    let file = paths.cache_dir().join("setup").join(&asset.name);
    let locked = download_verified(client, &app.repo.to_string(), release, asset, &file, progress)?;
    let outcome = run_install(&file, &dir, app, progress, run);
    drop(locked);
    let _ = fs::remove_file(&file);
    outcome?;

    // Zip-installed before? That copy is replaced by this one.
    if state.installed.contains_key(&app.id) && !state.setups.contains_key(&app.id) {
        let _ = install::uninstall_keeping(paths, &app.id);
    }
    let state_file = paths.state_file();
    let mut state = State::load(&state_file).map_err(io_err)?;
    state.installed.insert(app.id.clone(), version.clone());
    state.locations.remove(&app.id);
    state.setups.insert(app.id.clone(), dir);
    state.save(&state_file).map_err(io_err)
}

fn run_install(
    setup: &Path,
    dir: &Path,
    app: &AppEntry,
    progress: &mut dyn FnMut(Stage, f32) -> bool,
    run: Runner<'_>,
) -> Result<(), InstallError> {
    if !progress(Stage::Installing, 0.0) {
        return Err(InstallError::Cancelled);
    }
    let args =
        ["/SILENT".to_owned(), "/NORESTART".into(), "/SP-".into(), "/SUPPRESSMSGBOXES".into(), elevate::inno_dir(dir)];
    run(setup, &args).map_err(InstallError::Elevate)?;
    install::find_exe(dir, app).map_err(|_| {
        InstallError::Io(format!("the installer finished but `{}` isn't in {}", exe_label(app), dir.display()))
    })?;
    progress(Stage::Installing, 1.0);
    Ok(())
}

fn exe_label(app: &AppEntry) -> &str {
    app.exe.as_deref().unwrap_or("the app's program")
}

/// Removes a setup-installed app by running its uninstaller (UAC prompt), then forgets it.
pub fn uninstall_setup(paths: &Paths, id: &str) -> Result<(), InstallError> {
    uninstall_setup_with(paths, id, &elevated)
}

pub fn uninstall_setup_with(paths: &Paths, id: &str, run: Runner<'_>) -> Result<(), InstallError> {
    let state_file = paths.state_file();
    let mut state = State::load(&state_file).map_err(io_err)?;
    let Some(dir) = state.setups.get(id).cloned() else {
        return Err(InstallError::Io(format!("`{id}` wasn't installed by its own setup")));
    };
    let uninstaller = dir.join(UNINSTALLER);
    // A missing uninstaller means the app was already removed by hand: just forget it.
    if uninstaller.is_file() {
        run(&uninstaller, &["/SILENT".to_owned(), "/NORESTART".into()]).map_err(InstallError::Elevate)?;
    }
    state.installed.remove(id);
    state.setups.remove(id);
    state.locations.remove(id);
    state.save(&state_file).map_err(io_err)
}

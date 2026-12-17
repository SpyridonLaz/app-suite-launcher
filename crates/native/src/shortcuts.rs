//! Start menu shortcuts, so the launcher and the apps it unpacked turn up in Start menu search by
//! their names (`Forge Launcher`, `BitBurrow`), not as `something.exe`.
//!
//! - Apps the launcher unpacked from a zip get `<Programs>\Forge Apps\<App name>.lnk`, pointing at
//!   the exe of the installed version (re-pointed after every update, removed on uninstall). Apps
//!   that came with their own setup.exe are left to that setup, which makes its own shortcuts.
//! - The launcher itself gets `<Programs>\Forge Launcher.lnk` when the per-machine installer made
//!   none (an older per-user install, updated in place), and the shortcut of its old name goes.
//!
//! Only shortcuts recorded in `shortcuts.json` are ever replaced or deleted, so a shortcut the
//! user made is never touched. The `.lnk` files are written by the shell's own shortcut object
//! (through PowerShell; this crate has no unsafe code for COM), so Windows indexes them normally.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use suite_core::AppEntry;

use crate::paths::Paths;
use crate::state::State;

/// The Start menu folder (inside the user's `Programs`) that holds the apps' shortcuts.
pub const APPS_FOLDER: &str = "Forge Apps";
/// The launcher's own shortcut, as the installer names it (`installer/launcher.iss`).
pub const LAUNCHER_LINK: &str = "Forge Launcher.lnk";
/// The launcher's shortcut from before the rename (0.9.x and earlier).
pub const OLD_LAUNCHER_LINK: &str = "App Suite Launcher.lnk";

/// One shortcut to write: the `.lnk` file, the program it starts, and the folder it starts in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub lnk: PathBuf,
    pub target: PathBuf,
    pub dir: PathBuf,
}

/// Writes the given shortcuts, replacing any file already there; one result per link, in order.
/// A failed link leaves the file that was there before untouched.
pub type Writer<'a> = &'a dyn Fn(&[Link]) -> Vec<io::Result<()>>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    lnk: PathBuf,
    target: PathBuf,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Records {
    /// App id → its shortcut.
    apps: BTreeMap<String, Record>,
    /// The launcher's own shortcut, when the launcher made it (not the installer).
    launcher: Option<Record>,
}

/// One sync at a time: the refresh thread and the install worker both call in.
static LOCK: Mutex<()> = Mutex::new(());

impl Records {
    /// A missing or unreadable file is "no shortcuts made yet": the worst case is that one of our
    /// own shortcuts is written again, never that someone else's is deleted.
    fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }
}

/// `name` as a shortcut file name: characters Windows forbids in file names are dropped, as are
/// trailing dots and spaces. Falls back to `id` (catalog ids are always valid) when nothing is left
/// or the name is a reserved device name.
pub fn file_name(name: &str, id: &str) -> String {
    format!("{}.lnk", base_name(name, id).chars().take(MAX_NAME).collect::<String>())
}

/// [`file_name`] for the second of two apps with the same name: `<name> (<id>).lnk`, the name cut
/// short so the ` (<id>)` part always survives the length cap.
pub fn file_name_with_id(name: &str, id: &str) -> String {
    let suffix = format!(" ({id})");
    let keep = MAX_NAME.saturating_sub(suffix.chars().count());
    let base: String = base_name(name, id).chars().take(keep).collect();
    format!("{}{suffix}.lnk", base.trim_end_matches(['.', ' ']))
}

/// Characters of a shortcut's name; keeps the full path well under MAX_PATH.
const MAX_NAME: usize = 80;

fn base_name(name: &str, id: &str) -> String {
    let cleaned: String =
        name.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')).collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).trim().to_owned();
    let stem = cleaned.split('.').next().unwrap_or_default().trim().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if cleaned.is_empty() || reserved { id.to_owned() } else { cleaned }
}

/// True when `lnk` is a shortcut file directly inside `folder`: the only kind this module deletes.
fn is_ours(lnk: &Path, folder: &Path) -> bool {
    lnk.parent() == Some(folder) && lnk.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// Brings the apps' Start menu shortcuts in line with `state.json`. See [`sync_with`].
pub fn sync(paths: &Paths, apps: &[AppEntry]) -> io::Result<()> {
    sync_with(paths, apps, &write_links)
}

/// One shortcut for every app the launcher unpacked, pointing at its installed exe; shortcuts of
/// apps that are gone are deleted. An installed app missing from `apps` (dropped from the catalog)
/// keeps the shortcut it has. Only what changed is written.
pub fn sync_with(paths: &Paths, apps: &[AppEntry], write: Writer<'_>) -> io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let state = State::load(&paths.state_file())?;
    let records_file = paths.shortcuts_file();
    let mut records = Records::load(&records_file);
    let folder = paths.start_menu_dir().join(APPS_FOLDER);

    let zipped = state.installed.iter().filter(|(id, _)| !state.setups.contains_key(*id));
    let key = |p: &Path| p.to_string_lossy().to_lowercase();

    // Installed apps no longer in the catalog keep their shortcut, and its name, first.
    let mut kept: BTreeMap<String, Record> = BTreeMap::new();
    for (id, _) in zipped.clone().filter(|(id, _)| !apps.iter().any(|a| &a.id == *id)) {
        if let Some(record) = records.apps.get(id) {
            kept.insert(id.clone(), record.clone());
        }
    }
    let mut taken: BTreeSet<String> = kept.values().map(|r| key(&r.lnk)).collect();

    // What there should be.
    let mut wanted: BTreeMap<String, Link> = BTreeMap::new();
    for (id, version) in zipped {
        let Some(app) = apps.iter().find(|a| &a.id == id) else { continue };
        let dir = state.version_dir(paths, id, version);
        let Ok(target) = crate::install::find_exe(&dir, app) else { continue };
        let mut lnk = folder.join(file_name(&app.name, id));
        if taken.contains(&key(&lnk)) {
            lnk = folder.join(file_name_with_id(&app.name, id));
        }
        taken.insert(key(&lnk));
        wanted.insert(id.clone(), Link { lnk, target, dir });
    }

    // Delete what is no longer wanted. A renamed app's old shortcut waits until its new one is
    // written (so a failed write still leaves it an entry), unless another app now takes the name.
    let wanted_keys: BTreeSet<String> = wanted.values().map(|w| key(&w.lnk)).collect();
    let mut renamed: Vec<(String, PathBuf)> = Vec::new();
    for (id, record) in &records.apps {
        let still = wanted.get(id).is_some_and(|w| w.lnk == record.lnk) || kept.contains_key(id);
        if still || !is_ours(&record.lnk, &folder) {
            continue;
        }
        if wanted.contains_key(id) && !wanted_keys.contains(&key(&record.lnk)) {
            renamed.push((id.clone(), record.lnk.clone()));
        } else {
            let _ = std::fs::remove_file(&record.lnk);
        }
    }

    let stale: Vec<Link> = wanted
        .iter()
        .filter(|(id, w)| {
            records.apps.get(*id).is_none_or(|r| r.lnk != w.lnk || r.target != w.target) || !w.lnk.is_file()
        })
        .map(|(_, w)| w.clone())
        .collect();
    let results = if stale.is_empty() {
        Vec::new()
    } else {
        match std::fs::create_dir_all(&folder) {
            Ok(()) => write(&stale),
            Err(e) => stale.iter().map(|_| Err(io::Error::new(e.kind(), e.to_string()))).collect(),
        }
    };
    let mut first_error = None;
    let mut failed: Vec<&Link> = Vec::new();
    for (i, link) in stale.iter().enumerate() {
        match results.get(i) {
            Some(Ok(())) => {}
            Some(Err(e)) => {
                failed.push(link);
                first_error.get_or_insert_with(|| io::Error::new(e.kind(), e.to_string()));
            }
            None => {
                failed.push(link);
                first_error.get_or_insert_with(|| io::Error::other("the shortcut writer gave no result"));
            }
        }
    }

    for (id, old_lnk) in renamed {
        if wanted.get(&id).is_some_and(|w| !failed.contains(&w)) {
            let _ = std::fs::remove_file(old_lnk);
        }
    }

    let mut previous = std::mem::take(&mut records.apps);
    records.apps = kept;
    for (id, link) in wanted {
        if failed.contains(&&link) {
            // Keeps what was there before, so the old shortcut is still known (and replaced or
            // deleted later); with nothing before, the next sync simply tries again.
            if let Some(old) = previous.remove(&id) {
                records.apps.insert(id, old);
            }
        } else {
            records.apps.insert(id, Record { lnk: link.lnk, target: link.target });
        }
    }
    if records.apps.is_empty() {
        // Only removes the folder when it is empty.
        let _ = std::fs::remove_dir(&folder);
    }
    records.save(&records_file)?;
    first_error.map_or(Ok(()), Err)
}

/// `%ProgramData%\Microsoft\Windows\Start Menu\Programs`: where the per-machine installer puts the
/// launcher's shortcut.
pub fn common_programs_dir() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("ProgramData")?);
    base.is_absolute().then(|| base.join(r"Microsoft\Windows\Start Menu\Programs"))
}

/// Makes sure the launcher at `exe` can be found in the Start menu. See [`ensure_launcher_with`].
pub fn ensure_launcher(paths: &Paths, exe: &Path) -> io::Result<()> {
    ensure_launcher_with(paths, common_programs_dir().as_deref(), exe, &write_links)
}

/// When the installer's shortcut (`<common>\Forge Launcher.lnk`) exists, a shortcut this module
/// made earlier is removed (it would show twice). Otherwise `<Programs>\Forge Launcher.lnk` is
/// written for `exe`, and the user's `App Suite Launcher.lnk` of the old name is deleted. Nothing
/// happens unless `exe` was installed by the launcher's setup (its `unins000.exe` sits next to it),
/// so a build in `target\release` or a copy in Downloads never gets a shortcut. The caller only
/// calls this for a real launcher build (not `cargo run`).
pub fn ensure_launcher_with(paths: &Paths, common: Option<&Path>, exe: &Path, write: Writer<'_>) -> io::Result<()> {
    if !exe.parent().is_some_and(|dir| dir.join("unins000.exe").is_file()) {
        return Ok(());
    }
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let records_file = paths.shortcuts_file();
    let mut records = Records::load(&records_file);
    let programs = paths.start_menu_dir();
    let lnk = programs.join(LAUNCHER_LINK);

    if common.is_some_and(|c| c.join(LAUNCHER_LINK).is_file()) {
        if let Some(record) = records.launcher.take() {
            if is_ours(&record.lnk, programs) {
                let _ = std::fs::remove_file(&record.lnk);
            }
            records.save(&records_file)?;
        }
        return Ok(());
    }
    let current = records.launcher.as_ref().is_some_and(|r| r.lnk == lnk && r.target == exe);
    if current && lnk.is_file() {
        return Ok(());
    }
    // A shortcut of that name that the launcher didn't make (the user's own, or an installer's)
    // is left alone.
    if lnk.is_file() && records.launcher.as_ref().is_none_or(|r| r.lnk != lnk) {
        return Ok(());
    }
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(programs)?;
    write(&[Link { lnk: lnk.clone(), target: exe.to_path_buf(), dir }])
        .into_iter()
        .next()
        .unwrap_or_else(|| Err(io::Error::other("the shortcut writer gave no result")))?;
    let _ = std::fs::remove_file(programs.join(OLD_LAUNCHER_LINK));
    records.launcher = Some(Record { lnk, target: exe.to_path_buf() });
    records.save(&records_file)
}

/// An empty but valid shortcut (MS-SHLLINK header and terminal block only): the starting point
/// the shell's own shortcut object fills in.
const BLANK_LNK: [u8; 80] = {
    let mut b = [0u8; 80];
    b[0] = 0x4C; // HeaderSize
    // LinkCLSID 00021401-0000-0000-C000-000000000046
    let clsid = [0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
    let mut i = 0;
    while i < 16 {
        b[4 + i] = clsid[i];
        i += 1;
    }
    b[60] = 1; // ShowCommand: SW_SHOWNORMAL
    b
};

/// Writes `links` with the shell's own shortcut object, in one PowerShell run, Unicode-safe:
/// a blank `.lnk` is written next to each destination under a temporary ASCII name, the shell's
/// `Shell.Application` link object points it at the target (its strings are UTF-16 end to end,
/// unlike `WScript.Shell`, which fails on characters outside the ANSI code page), and the file is
/// then renamed into place. A link that fails leaves the old file as it was.
///
/// The paths reach the script through an environment variable, never through its text, so nothing
/// in a path can change what the script does. (Windows paths can't hold `|` or line breaks.)
pub fn write_links(links: &[Link]) -> Vec<io::Result<()>> {
    // Blanks a crashed earlier run left behind (callers hold LOCK, and the launcher runs once).
    let folders: BTreeSet<&Path> = links.iter().filter_map(|l| l.lnk.parent()).collect();
    for folder in folders {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("~forge-") && name.ends_with(".lnk") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let mut results: Vec<io::Result<()>> = Vec::with_capacity(links.len());
    let mut temps: Vec<Option<PathBuf>> = Vec::with_capacity(links.len());
    let mut list = String::new();
    for (i, link) in links.iter().enumerate() {
        let prepared = (|| {
            let folder = link.lnk.parent().ok_or_else(|| io::Error::other("shortcut path has no folder"))?;
            let tmp_name = format!("~forge-{}-{i}.lnk", std::process::id());
            let parts =
                [folder, Path::new(&tmp_name), &link.target, &link.dir].map(|p| p.to_string_lossy().into_owned());
            if parts.iter().chain([&link.lnk.to_string_lossy().into_owned()]).any(|p| p.contains(['|', '\n', '\r'])) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "path with `|` or a line break"));
            }
            let tmp = folder.join(&tmp_name);
            std::fs::write(&tmp, BLANK_LNK)?;
            list.push_str(&parts.join("|"));
            list.push_str(&format!("|{i}\n"));
            Ok(tmp)
        })();
        match prepared {
            Ok(tmp) => {
                temps.push(Some(tmp));
                results.push(Err(io::Error::other("couldn't write the Start menu shortcut")));
            }
            Err(e) => {
                temps.push(None);
                results.push(Err(e));
            }
        }
    }
    if list.is_empty() {
        return results;
    }

    const SCRIPT: &str = "$shell = New-Object -ComObject Shell.Application; \
        foreach ($line in ($env:FORGE_SHORTCUTS -split \"`n\")) { \
          if (-not $line) { continue }; \
          $p = $line -split '\\|'; \
          try { \
            $link = $shell.NameSpace($p[0]).ParseName($p[1]).GetLink; \
            $link.Path = $p[2]; \
            $link.WorkingDirectory = $p[3]; \
            $link.Save(); \
            [Console]::Out.WriteLine('ok ' + $p[4]) \
          } catch { [Console]::Error.WriteLine($p[4] + ' ' + $_.Exception.Message) } \
        }";
    let system_root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let powershell = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut command = std::process::Command::new(powershell);
    command
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT])
        .env("FORGE_SHORTCUTS", list)
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output();
    let (done, errors): (BTreeSet<usize>, String) = match &output {
        Ok(out) => (
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| l.trim().strip_prefix("ok ")?.parse().ok())
                .collect(),
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ),
        Err(e) => (BTreeSet::new(), e.to_string()),
    };

    for (i, (link, tmp)) in links.iter().zip(&temps).enumerate() {
        let Some(tmp) = tmp else { continue };
        // A file still the size of the blank was never filled in.
        let filled = std::fs::metadata(tmp).is_ok_and(|m| m.len() > BLANK_LNK.len() as u64);
        results[i] = if done.contains(&i) && filled {
            std::fs::rename(tmp, &link.lnk)
        } else {
            Err(io::Error::other(format!("couldn't write the Start menu shortcut: {errors}")))
        };
        if results[i].is_err() {
            let _ = std::fs::remove_file(tmp);
        }
    }
    results
}

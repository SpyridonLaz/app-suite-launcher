//! Starting an installed app and showing its folder. Both look the app up where `state.json` says
//! it was installed.

use std::io;
use std::path::PathBuf;
use std::process::Command;

use semver::Version;
use suite_core::AppEntry;

use crate::paths::Paths;
use crate::state::State;

/// The recorded install state; an unreadable file counts as "nothing recorded".
fn state(paths: &Paths) -> State {
    State::load(&paths.state_file()).unwrap_or_default()
}

/// The exe of an installed version (see `install::find_exe`).
pub fn exe_path(paths: &Paths, app: &AppEntry, version: &Version) -> io::Result<PathBuf> {
    crate::install::find_exe(&state(paths).version_dir(paths, &app.id, version), app)
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))
}

/// Starts the app from its own folder with the user's extra arguments. Doesn't wait for it.
pub fn open(paths: &Paths, app: &AppEntry, version: &Version, args: &str) -> io::Result<()> {
    let dir = state(paths).version_dir(paths, &app.id, version);
    let exe =
        crate::install::find_exe(&dir, app).map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
    Command::new(&exe).args(split_args(args)).current_dir(dir).spawn()?;
    Ok(())
}

/// Opens the app's install folder in Explorer.
pub fn show_in_explorer(paths: &Paths, id: &str) -> io::Result<()> {
    let dir = state(paths).app_dir(paths, id);
    if !dir.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "not installed"));
    }
    Command::new("explorer.exe").arg(dir).spawn()?;
    Ok(())
}

/// Splits launch options like a simple shell: whitespace separates, double quotes group.
/// Each piece is passed as one argument; nothing is run through a shell.
pub fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut has_token = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has_token = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

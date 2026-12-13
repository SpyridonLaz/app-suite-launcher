//! Starting an installed app and showing its folder.

use std::io;
use std::path::PathBuf;
use std::process::Command;

use semver::Version;
use suite_core::AppEntry;

use crate::paths::Paths;

/// The exe of an installed version, if it is there.
pub fn exe_path(paths: &Paths, app: &AppEntry, version: &Version) -> PathBuf {
    paths.version_dir(&app.id, version).join(&app.exe)
}

/// Starts the app from its own folder with the user's extra arguments. Doesn't wait for it.
pub fn open(paths: &Paths, app: &AppEntry, version: &Version, args: &str) -> io::Result<()> {
    let exe = exe_path(paths, app, version);
    if !exe.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} is missing", exe.display())));
    }
    Command::new(&exe).args(split_args(args)).current_dir(paths.version_dir(&app.id, version)).spawn()?;
    Ok(())
}

/// Opens the app's install folder in Explorer.
pub fn show_in_explorer(paths: &Paths, id: &str) -> io::Result<()> {
    let dir = paths.app_dir(id);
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

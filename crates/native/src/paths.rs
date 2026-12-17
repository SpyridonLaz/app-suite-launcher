//! Where the launcher keeps things: `%LOCALAPPDATA%\AppSuite\` (per user, no admin rights).
//!
//! ```text
//! AppSuite\
//!   state.json                  installed versions
//!   cache\                      downloads in progress, last verified catalog
//!   apps\<id>\<version>\        one extracted package per app
//!   shortcuts.json              Start menu shortcuts the launcher made
//! ```
//!
//! Start menu shortcuts go to the user's own `Programs` folder (`%APPDATA%\Microsoft\Windows\Start
//! Menu\Programs`); a custom root (`Paths::at`) keeps them under `<root>\start-menu` instead.

use std::path::{Path, PathBuf};

use semver::Version;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    root: PathBuf,
    start_menu: PathBuf,
}

impl Paths {
    /// `%LOCALAPPDATA%\AppSuite`. `None` when the variable is missing or not absolute.
    pub fn from_env() -> Option<Self> {
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        if !base.is_absolute() {
            return None;
        }
        let mut paths = Self::at(base.join("AppSuite"));
        if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from).filter(|p| p.is_absolute()) {
            paths.start_menu = roaming.join(r"Microsoft\Windows\Start Menu\Programs");
        }
        Some(paths)
    }

    /// A custom root (tests, portable mode).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let start_menu = root.join("start-menu");
        Self { root, start_menu }
    }

    /// The user's Start menu `Programs` folder (see the module docs for custom roots).
    pub fn start_menu_dir(&self) -> &Path {
        &self.start_menu
    }

    /// Which Start menu shortcuts the launcher made, so it only ever removes its own.
    pub fn shortcuts_file(&self) -> PathBuf {
        self.root.join("shortcuts.json")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn state_file(&self) -> PathBuf {
        self.root.join("state.json")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn apps_dir(&self) -> PathBuf {
        self.root.join("apps")
    }

    /// `apps\<id>`. The id is validated by the catalog (lowercase letters, digits, hyphens).
    pub fn app_dir(&self, id: &str) -> PathBuf {
        self.apps_dir().join(id)
    }

    pub fn version_dir(&self, id: &str, version: &Version) -> PathBuf {
        self.app_dir(id).join(version.to_string())
    }
}

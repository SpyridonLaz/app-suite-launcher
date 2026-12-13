//! Where the launcher keeps things: `%LOCALAPPDATA%\AppSuite\` (per user, no admin rights).
//!
//! ```text
//! AppSuite\
//!   state.json                  installed versions
//!   cache\                      downloads in progress, last verified catalog
//!   apps\<id>\<version>\        one extracted package per app
//! ```

use std::path::{Path, PathBuf};

use semver::Version;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    root: PathBuf,
}

impl Paths {
    /// `%LOCALAPPDATA%\AppSuite`. `None` when the variable is missing or not absolute.
    pub fn from_env() -> Option<Self> {
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        base.is_absolute().then(|| Self::at(base.join("AppSuite")))
    }

    /// A custom root (tests, portable mode).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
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

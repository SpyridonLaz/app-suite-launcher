//! `state.json`: which version of each app is installed, and where. Written atomically (temp file +
//! rename), so a crash mid-write leaves the previous state, never a half file.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::paths::Paths;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// App id → installed version.
    pub installed: BTreeMap<String, Version>,
    /// App id → the folder the user chose to install it in; the app lives in `<folder>\<id>\`.
    /// Apps without an entry live in the launcher's own `apps\` folder.
    pub locations: BTreeMap<String, PathBuf>,
    /// App id → the folder its own setup.exe installed it in (Program Files or a picked folder).
    /// These apps have no version subfolder and are removed by their own uninstaller.
    pub setups: BTreeMap<String, PathBuf>,
}

impl State {
    /// `<chosen folder>\<id>`, or `apps\<id>` when the app has no recorded folder.
    pub fn app_dir(&self, paths: &Paths, id: &str) -> PathBuf {
        if let Some(dir) = self.setups.get(id) {
            return dir.clone();
        }
        match self.locations.get(id) {
            Some(base) => base.join(id),
            None => paths.app_dir(id),
        }
    }

    /// The folder of one installed version inside `app_dir`.
    pub fn version_dir(&self, paths: &Paths, id: &str, version: &Version) -> PathBuf {
        if self.setups.contains_key(id) {
            return self.app_dir(paths, id);
        }
        self.app_dir(paths, id).join(version.to_string())
    }

    /// A missing file is an empty state. An unreadable or corrupt file is an error, so the caller
    /// can say so instead of silently "forgetting" every install.
    pub fn load(path: &Path) -> io::Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }
}

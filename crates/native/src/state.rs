//! `state.json`: which version of each app is installed. Written atomically (temp file + rename),
//! so a crash mid-write leaves the previous state, never a half file.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// App id → installed version.
    pub installed: BTreeMap<String, Version>,
}

impl State {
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

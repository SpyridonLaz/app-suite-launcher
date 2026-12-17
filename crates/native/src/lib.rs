//! Everything that touches the network, the disk or the OS: the signed catalog, GitHub Releases,
//! downloads, checksum-verified installs, launching, uninstalling, optional GitHub sign-in, and
//! the local state file. Pure rules (catalog validation, checksums, versions) stay in `suite-core`.

pub mod app_meta;
pub mod auth;
pub mod backend;
pub mod catalog;
pub mod elevate;
pub mod github;
pub mod install;
pub mod launch;
pub mod paths;
pub mod self_update;
pub mod setup;
pub mod shell;
pub mod shortcuts;
pub mod state;

pub use backend::{Backend, Command, Event, ReleaseInfo, RepoProblem, Stage, newest_launcher_release};
pub use paths::Paths;

/// The launcher's own repository: home of the catalog and of the launcher's releases.
pub const LAUNCHER_REPO: &str = "SpyridonLaz/forge-launcher";
/// Branch the catalog is read from: CI publishes the signed list and its signature there together
/// (`.github/workflows/sign-catalog.yml`); `catalog/apps.json` on main is the source.
pub const CATALOG_BRANCH: &str = "catalog";
/// The running launcher's own version (the workspace version, shared by every crate).
pub const LAUNCHER_VERSION: &str = env!("CARGO_PKG_VERSION");

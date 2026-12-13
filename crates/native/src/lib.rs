//! Everything that touches the network, the disk or the OS: the signed catalog, GitHub Releases,
//! downloads, checksum-verified installs, launching, uninstalling, optional GitHub sign-in, and
//! the local state file. Pure rules (catalog validation, checksums, versions) stay in `suite-core`.

pub mod auth;
pub mod backend;
pub mod catalog;
pub mod github;
pub mod install;
pub mod launch;
pub mod paths;
pub mod self_update;
pub mod state;

pub use backend::{Backend, Command, Event, ReleaseInfo, RepoProblem, Stage};
pub use paths::Paths;

/// The launcher's own repository: home of the catalog and of the launcher's releases.
pub const LAUNCHER_REPO: &str = "SpyridonLaz/app-suite-launcher";
/// Branch the catalog is read from.
pub const CATALOG_BRANCH: &str = "main";

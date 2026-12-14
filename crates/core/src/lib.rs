//! App Suite Launcher core: the signed app catalog, release versions and package checksums.
//!
//! Pure logic only — no network, no file system, no UI — so every rule here can be tested
//! with byte fixtures. The `native` side (planned) fetches bytes and hands them to this crate.

pub mod catalog;
pub mod checksums;
pub mod version;

pub use catalog::{
    AppEntry, AssetIssue, Catalog, CatalogError, CatalogKey, Feature, Manifest, Repo, Rgb, RowError, SignatureError,
};
pub use checksums::{ChecksumError, Sha256Sums};
pub use version::UpdateState;

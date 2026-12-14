//! Loading the catalog: from GitHub (signature checked), else the last verified copy in the cache
//! (signature checked again), else the copy compiled into the launcher.

use std::path::Path;

use suite_core::{Catalog, CatalogKey};

use crate::github::{Client, FetchError};

/// The pinned public key (32 bytes, hex). Rotating it needs a launcher release.
pub const PUBLIC_KEY_HEX: &str = include_str!("../../core/assets/catalog.pub");
/// The catalog as it was when this launcher was built; trusted because it ships inside the exe.
const BUNDLED_CATALOG: &[u8] = include_bytes!("../../../catalog/apps.json");

/// Schema 2 (repo + colour rows). Launchers up to 0.4.x read the old `apps.json`, no longer published.
pub const CATALOG_PATH: &str = "catalog/apps.v2.json";
pub const SIGNATURE_PATH: &str = "catalog/apps.v2.json.sig";
const CACHE_FILE: &str = "apps.v2.json";
const CACHE_SIG_FILE: &str = "apps.v2.json.sig";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Network,
    Cache,
    Bundled,
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub catalog: Catalog,
    pub source: Source,
    /// Why the network copy wasn't used, when it wasn't.
    pub warning: Option<String>,
}

pub fn key() -> CatalogKey {
    CatalogKey::from_hex(PUBLIC_KEY_HEX).expect("the pinned catalog key is valid")
}

/// Network → cache → bundled. Never fails: the bundled copy is always there.
pub fn load(client: &Client, repo: &str, branch: &str, cache_dir: &Path) -> Loaded {
    load_with_key(client, repo, branch, cache_dir, &key())
}

/// `load` with another public key (tests sign with their own).
pub fn load_with_key(client: &Client, repo: &str, branch: &str, cache_dir: &Path, key: &CatalogKey) -> Loaded {
    let network = fetch_verified(client, repo, branch, key);
    match network {
        Ok((catalog, bytes, sig)) => {
            // Best effort: a cache that can't be written only costs the offline fallback.
            let _ = save_cache(cache_dir, &bytes, &sig);
            Loaded { catalog, source: Source::Network, warning: None }
        }
        Err(reason) => match load_cache(cache_dir, key) {
            Some(catalog) => Loaded { catalog, source: Source::Cache, warning: Some(reason) },
            None => Loaded { catalog: bundled(), source: Source::Bundled, warning: Some(reason) },
        },
    }
}

pub fn bundled() -> Catalog {
    Catalog::parse_unverified(BUNDLED_CATALOG).expect("the bundled catalog is valid")
}

fn fetch_verified(
    client: &Client,
    repo: &str,
    branch: &str,
    key: &CatalogKey,
) -> Result<(Catalog, Vec<u8>, String), String> {
    // The raw host first: it isn't counted against the API rate limit, and the signature makes
    // the transport irrelevant. Its CDN may briefly pair a new list with an old signature (or the
    // repo may be private): anything short of a verified pair falls back to the API.
    // The signature is only asked for once the list arrived, so an unreachable host costs one try.
    if let Some(Ok(bytes)) = client.public_raw_file(repo, CATALOG_PATH, branch)
        && let Some(Ok(sig)) = client.public_raw_file(repo, SIGNATURE_PATH, branch)
        && let Ok(sig) = String::from_utf8(sig)
        && let Ok(catalog) = Catalog::parse_signed(&bytes, &sig, key)
    {
        return Ok((catalog, bytes, sig));
    }
    let describe = |what: &str, e: FetchError| format!("couldn't download the {what}: {e}");
    let bytes = client.repo_file(repo, CATALOG_PATH, branch).map_err(|e| describe("catalog", e))?;
    let sig = client.repo_file(repo, SIGNATURE_PATH, branch).map_err(|e| describe("catalog signature", e))?;
    let sig = String::from_utf8(sig).map_err(|_| "the catalog signature isn't text".to_owned())?;
    let catalog = Catalog::parse_signed(&bytes, &sig, key).map_err(|e| format!("catalog rejected: {e}"))?;
    Ok((catalog, bytes, sig))
}

fn save_cache(dir: &Path, bytes: &[u8], sig: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(CACHE_FILE), bytes)?;
    std::fs::write(dir.join(CACHE_SIG_FILE), sig)
}

/// The cached copy, only if its signature still checks out.
pub fn load_cache(dir: &Path, key: &CatalogKey) -> Option<Catalog> {
    let bytes = std::fs::read(dir.join(CACHE_FILE)).ok()?;
    let sig = std::fs::read_to_string(dir.join(CACHE_SIG_FILE)).ok()?;
    Catalog::parse_signed(&bytes, &sig, key).ok()
}

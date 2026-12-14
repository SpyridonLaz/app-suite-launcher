//! What an app's repo says about it: `launcher-entry.json` at the headline release's tag, the
//! repo's GitHub About (description, homepage) and the icon the manifest points at.
//!
//! Cached on disk under `cache\meta\<owner>~<repo>\`:
//! - `<tag>\manifest.json` | `manifest.none`, `<tag>\icon.png` | `icon.none`. A tag's files don't
//!   change, so they are fetched once per release. With no release, `_head` holds the default
//!   branch's copy, refreshed each time (the client's ETag cache keeps that cheap).
//! - `about.json`: the last About answer.
//! - `current`: which `<tag>` was used last, so the library can show names and icons before (or
//!   without) any network answer.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use suite_core::catalog::MANIFEST_PATH;
use suite_core::version::parse_tag;
use suite_core::{AppEntry, Manifest};

use crate::github::{Client, FetchError, Release, RepoAbout};

/// Largest icon accepted.
pub const MAX_ICON_BYTES: usize = 1024 * 1024;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const HEAD_KEY: &str = "_head";
/// A saved About younger than this is used without asking GitHub (it rarely changes).
pub const ABOUT_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// An app with its repo's details applied.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub app: AppEntry,
    /// PNG bytes, checked for the PNG signature and the size limit only.
    pub icon: Option<Arc<[u8]>>,
    /// Manifest fields that were left out, or why the manifest couldn't be read.
    pub warnings: Vec<String>,
}

/// The tag whose manifest describes the app: the newest stable SemVer release, else the newest
/// pre-release. `None` when the repo has no SemVer release.
pub fn headline_tag(releases: &[Release]) -> Option<&str> {
    let semver = || releases.iter().filter(|r| !r.draft).filter_map(|r| parse_tag(&r.tag_name).map(|v| (v, r)));
    let newest = |stable: bool| {
        semver()
            .filter(|(v, r)| stable == (!r.prerelease && v.pre.is_empty()))
            .max_by(|(a, _), (b, _)| a.cmp_precedence(b))
            .map(|(_, r)| r.tag_name.as_str())
    };
    newest(true).or_else(|| newest(false))
}

/// What the cache knows, without the network (startup, offline).
pub fn cached(cache_dir: &Path, base: &AppEntry) -> Resolved {
    let dir = repo_dir(cache_dir, base);
    let key = fs::read_to_string(dir.join("current")).ok().map(|k| k.trim().to_owned()).filter(|k| is_safe_key(k));
    let about = read_about(&dir);
    let Some(key) = key else {
        return Resolved { app: apply_about(base.clone(), about.as_ref()), icon: None, warnings: Vec::new() };
    };
    let key_dir = dir.join(&key);
    let (app, warnings) = apply_manifest(base, fs::read(key_dir.join("manifest.json")).ok().as_deref());
    let icon = fs::read(key_dir.join("icon.png")).ok().filter(|b| is_png(b)).map(Arc::from);
    Resolved { app: apply_about(app, about.as_ref()), icon, warnings }
}

/// Reads the manifest at the headline release (fetching only what the cache lacks), the About
/// when the manifest leaves the tagline or website out, and the icon. Network errors fall back to
/// the cache, and never fail the whole: the base entry is always usable.
pub fn resolve(client: &Client, cache_dir: &Path, base: &AppEntry, releases: &[Release]) -> Resolved {
    let repo = base.repo.to_string();
    let dir = repo_dir(cache_dir, base);
    let tag = headline_tag(releases);
    let key = tag.map_or_else(|| HEAD_KEY.to_owned(), tag_key);
    let key_dir = dir.join(&key);
    let previous_key =
        fs::read_to_string(dir.join("current")).ok().map(|k| k.trim().to_owned()).filter(|k| is_safe_key(k));
    let mut warnings = Vec::new();

    // 1. The manifest: a tag's is cached for good; the default branch's is asked for each time.
    let manifest_file = key_dir.join("manifest.json");
    let none_file = key_dir.join("manifest.none");
    let cached_for_tag = tag.is_some() && (manifest_file.is_file() || none_file.is_file());
    let manifest: Option<Vec<u8>> = if cached_for_tag {
        fs::read(&manifest_file).ok()
    } else {
        match client.repo_file_at(&repo, MANIFEST_PATH, tag) {
            Ok(bytes) => {
                let _ = write_file(&manifest_file, &bytes);
                let _ = fs::remove_file(&none_file);
                Some(bytes)
            }
            Err(FetchError::NotFound) => {
                let _ = write_file(&none_file, b"");
                let _ = fs::remove_file(&manifest_file);
                None
            }
            Err(e) => {
                warnings.push(format!("couldn't read {MANIFEST_PATH}: {e}"));
                // Fall back to whatever was used last.
                return merge_warnings(cached(cache_dir, base), warnings);
            }
        }
    };
    let (mut app, manifest_warnings) = apply_manifest(base, manifest.as_deref());
    warnings.extend(manifest_warnings);
    let _ = write_file(&dir.join("current"), key.as_bytes());

    // 2. The About, only for what the manifest left out.
    if app.tagline.is_empty() || app.website.is_none() {
        let about = match fresh_about(&dir) {
            Some(about) => Some(about),
            None => match client.repo_about(&repo) {
                Ok(about) => {
                    if let Ok(json) = serde_json::to_vec(&about) {
                        let _ = write_file(&dir.join("about.json"), &json);
                    }
                    Some(about)
                }
                Err(_) => read_about(&dir),
            },
        };
        app = apply_about(app, about.as_ref());
    }

    // 3. The icon, at the same reference as the manifest.
    let icon = app.icon.clone().and_then(|path| {
        let icon_file = key_dir.join("icon.png");
        let icon_none = key_dir.join("icon.none");
        if tag.is_some() && icon_none.is_file() {
            return None;
        }
        if let Some(bytes) = fs::read(&icon_file).ok().filter(|b| is_png(b))
            && tag.is_some()
        {
            return Some(Arc::from(bytes));
        }
        match client.repo_file_at(&repo, &path, tag) {
            Ok(bytes) if is_png(&bytes) => {
                let _ = write_file(&icon_file, &bytes);
                Some(Arc::from(bytes))
            }
            Ok(_) => {
                warnings.push(format!("icon `{path}` isn't a PNG of at most {} KB", MAX_ICON_BYTES / 1024));
                let _ = write_file(&icon_none, b"");
                None
            }
            Err(FetchError::NotFound) => {
                warnings.push(format!("icon `{path}` isn't in the repo"));
                let _ = write_file(&icon_none, b"");
                None
            }
            Err(FetchError::TooLarge) => {
                warnings.push(format!("icon `{path}` is larger than {} KB", MAX_ICON_BYTES / 1024));
                let _ = write_file(&icon_none, b"");
                None
            }
            // Offline or rate-limited: keep the icon this tag (or the one used before) had.
            Err(_) => [Some(key.as_str()), previous_key.as_deref()]
                .into_iter()
                .flatten()
                .find_map(|k| fs::read(dir.join(k).join("icon.png")).ok().filter(|b| is_png(b)))
                .map(Arc::from),
        }
    });
    Resolved { app, icon, warnings }
}

fn merge_warnings(mut resolved: Resolved, warnings: Vec<String>) -> Resolved {
    resolved.warnings.extend(warnings);
    resolved
}

fn apply_manifest(base: &AppEntry, bytes: Option<&[u8]>) -> (AppEntry, Vec<String>) {
    match bytes.map(Manifest::parse) {
        None => (base.clone(), Vec::new()),
        Some(Ok(manifest)) => (base.clone().with_manifest(&manifest), manifest.warnings),
        Some(Err(e)) => (base.clone(), vec![e]),
    }
}

fn apply_about(app: AppEntry, about: Option<&RepoAbout>) -> AppEntry {
    match about {
        Some(about) => app.with_repo_about(about.description.as_deref(), about.homepage.as_deref()),
        None => app,
    }
}

/// The saved About, if it was saved less than `ABOUT_MAX_AGE` ago (and not in the future).
fn fresh_about(dir: &Path) -> Option<RepoAbout> {
    let modified = fs::metadata(dir.join("about.json")).ok()?.modified().ok()?;
    let age = std::time::SystemTime::now().duration_since(modified).ok()?;
    if age >= ABOUT_MAX_AGE {
        return None;
    }
    read_about(dir)
}

fn read_about(dir: &Path) -> Option<RepoAbout> {
    serde_json::from_slice(&fs::read(dir.join("about.json")).ok()?).ok()
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_ICON_BYTES && bytes.starts_with(PNG_SIGNATURE)
}

/// `cache\meta\<owner>~<repo>`, lowercased (GitHub names aren't case-sensitive).
fn repo_dir(cache_dir: &Path, app: &AppEntry) -> PathBuf {
    let name = format!("{}~{}", app.repo.owner, app.repo.name).to_ascii_lowercase();
    cache_dir.join("meta").join(name)
}

/// A tag as a folder name: anything but letters, digits, `.`, `-` and `_` becomes `_`, and a
/// leading dot is escaped so `.`/`..` can't occur.
fn tag_key(tag: &str) -> String {
    let key: String =
        tag.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    let key = if key.starts_with('.') || key == HEAD_KEY { format!("t{key}") } else { key };
    key.chars().take(100).collect()
}

fn is_safe_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 100
        && !key.starts_with('.')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)
}

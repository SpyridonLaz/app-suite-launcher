//! The app catalog: `catalog/apps.json` in the launcher repo, plus its signature.
//!
//! Trust order: size limit → Ed25519 signature over the exact bytes → JSON parse → per-row
//! validation. A row that fails validation is skipped (and reported), so one bad entry can't
//! take the whole library down; a document with no valid rows is rejected.
//!
//! Format (schema 3): only which repos are in the suite.
//! ```json
//! { "schema": 3,
//!   "apps": [ { "repo": "owner/notepad-ai" } ] }
//! ```
//! Everything else (name, tagline, description, features, exe, icon, website) comes from the app's
//! own repo: its `launcher-entry.json` (see [`Manifest`]), its releases and its owner. Unknown
//! fields are ignored so newer catalogs still load in older launchers.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;

/// Largest catalog accepted, before anything else is done with it.
pub const MAX_CATALOG_BYTES: usize = 1024 * 1024;
/// Most apps one catalog may list.
pub const MAX_APPS: usize = 64;
/// Longest signature text accepted (base64 of 64 bytes is 88 chars, plus whitespace).
pub const MAX_SIGNATURE_CHARS: usize = 128;
/// The only schema this launcher understands.
pub const SCHEMA_VERSION: u32 = 3;
/// Name ending that marks a release asset as the app's Windows package, when the manifest gives no
/// `asset_pattern`.
pub const WINDOWS_PACKAGE_SUFFIX: &str = "-win-x64.zip";
/// Name ending of an app's installer (Inno Setup). When a release has one, the launcher runs it
/// (with a UAC prompt) instead of unpacking the zip.
pub const WINDOWS_SETUP_SUFFIX: &str = "-win-x64-setup.exe";
/// The manifest file an app keeps at the root of its repo.
pub const MANIFEST_PATH: &str = "launcher-entry.json";
/// Largest `launcher-entry.json` accepted.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// Most features a manifest may list.
pub const MAX_FEATURES: usize = 12;

/// An sRGB app colour (`#RRGGBB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

/// Accent for apps without a valid manifest colour.
pub const DEFAULT_COLOR: Rgb = Rgb([0x4F, 0x8C, 0xFF]);

/// A GitHub repository, `owner/name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub owner: String,
    pub name: String,
}

impl fmt::Display for Repo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// One numbered feature in the app's details ("01  Sketches and constraints — Lines, arcs…").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feature {
    pub title: String,
    pub text: String,
}

/// One app: the catalog repository plus what its repo says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    /// Machine name derived from the repo name: lowercase letters, digits and inner hyphens.
    /// Also the install folder name.
    pub id: String,
    /// Display name: the manifest's `name`, else the repo name.
    pub name: String,
    /// One line: the manifest's `tagline`, else the repo's GitHub description.
    pub tagline: String,
    /// A paragraph or two for the details view; may be empty.
    pub description: String,
    pub repo: Repo,
    /// The repo owner.
    pub publisher: String,
    pub color: Rgb,
    /// Release asset name with `{id}` and `{version}` placeholders, from the manifest. `None`:
    /// the release's single `*-win-x64.zip` is the package.
    pub asset_pattern: Option<String>,
    /// Path of the exe inside the package, `/`-separated, relative, no `..`. `None`: the single
    /// `.exe` at the package root.
    pub exe: Option<String>,
    /// Icon path inside the app's repo, `/`-separated, relative, `.png`.
    pub icon: Option<String>,
    /// The app's web page (`https://` only): the manifest's `website`, else the repo homepage.
    pub website: Option<String>,
    pub features: Vec<Feature>,
    /// Platforms the app runs on, as the manifest lists them (shown, not checked).
    pub platforms: Vec<String>,
}

/// Why a release has no package the launcher can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetIssue {
    /// The manifest's `asset_pattern` names a file the release doesn't have.
    Missing(String),
    /// No `*-win-x64.zip` in the release.
    NoWindowsPackage,
    /// More than one `*-win-x64.zip`, and no `asset_pattern` to choose.
    Ambiguous(Vec<String>),
}

impl fmt::Display for AssetIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(name) => write!(f, "no `{name}` in this release"),
            Self::NoWindowsPackage => write!(f, "no Windows package (*{WINDOWS_PACKAGE_SUFFIX}) in this release"),
            Self::Ambiguous(names) => {
                write!(f, "several Windows packages ({}); set `asset_pattern` in {MANIFEST_PATH}", names.join(", "))
            }
        }
    }
}

impl AppEntry {
    /// The entry for a catalog row before anything is known from the repo: name = repo name,
    /// publisher = owner, no tagline, exe and package found by convention.
    pub fn from_repo(repo: Repo, color: Rgb) -> Result<Self, String> {
        let id = id_from_repo_name(&repo.name)?;
        Ok(Self {
            id,
            name: repo.name.clone(),
            tagline: String::new(),
            description: String::new(),
            publisher: repo.owner.clone(),
            repo,
            color,
            asset_pattern: None,
            exe: None,
            icon: None,
            website: None,
            features: Vec::new(),
            platforms: Vec::new(),
        })
    }

    /// Takes every field the manifest sets. Id, repo and publisher never come from it.
    #[must_use]
    pub fn with_manifest(mut self, manifest: &Manifest) -> Self {
        let pick = |field: &Option<String>, current: &mut String| {
            if let Some(value) = field {
                current.clone_from(value);
            }
        };
        if let Some(color) = manifest.color {
            self.color = color;
        }
        pick(&manifest.name, &mut self.name);
        pick(&manifest.tagline, &mut self.tagline);
        pick(&manifest.description, &mut self.description);
        if manifest.asset_pattern.is_some() {
            self.asset_pattern.clone_from(&manifest.asset_pattern);
        }
        if manifest.exe.is_some() {
            self.exe.clone_from(&manifest.exe);
        }
        if manifest.icon.is_some() {
            self.icon.clone_from(&manifest.icon);
        }
        if manifest.website.is_some() {
            self.website.clone_from(&manifest.website);
        }
        if !manifest.features.is_empty() {
            self.features.clone_from(&manifest.features);
        }
        if !manifest.platforms.is_empty() {
            self.platforms.clone_from(&manifest.platforms);
        }
        self
    }

    /// Fills an empty tagline from the repo's GitHub description and a missing website from its
    /// homepage. Values that don't pass the usual checks are ignored.
    #[must_use]
    pub fn with_repo_about(mut self, description: Option<&str>, homepage: Option<&str>) -> Self {
        if self.tagline.is_empty()
            && let Some(Ok(tagline)) = description.map(|d| check_text("tagline", &clip_chars(d, 120), 120, false))
        {
            self.tagline = tagline;
        }
        if self.website.is_none() {
            self.website = homepage.filter(|h| !h.trim().is_empty()).and_then(|h| check_website(h.trim()).ok());
        }
        self
    }

    /// The release's installer (`*-win-x64-setup.exe`) among `names`: `Ok(None)` when it has none,
    /// an error when it has several (the launcher can't tell which one is the app's).
    pub fn pick_setup<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Result<Option<String>, AssetIssue> {
        let mut found: Vec<String> = names
            .into_iter()
            .filter(|n| n.to_ascii_lowercase().ends_with(WINDOWS_SETUP_SUFFIX))
            .map(str::to_owned)
            .collect();
        match found.len() {
            0 => Ok(None),
            1 => Ok(Some(found.remove(0))),
            _ => Err(AssetIssue::Ambiguous(found)),
        }
    }

    /// The release asset that is this app's package for `version`, among `names`.
    pub fn pick_asset<'a>(
        &self,
        version: &Version,
        names: impl IntoIterator<Item = &'a str>,
    ) -> Result<String, AssetIssue> {
        if let Some(pattern) = &self.asset_pattern {
            let wanted = pattern.replace("{id}", &self.id).replace("{version}", &version.to_string());
            return if names.into_iter().any(|n| n == wanted) { Ok(wanted) } else { Err(AssetIssue::Missing(wanted)) };
        }
        let mut found: Vec<String> = names
            .into_iter()
            .filter(|n| n.to_ascii_lowercase().ends_with(WINDOWS_PACKAGE_SUFFIX))
            .map(str::to_owned)
            .collect();
        match found.len() {
            0 => Err(AssetIssue::NoWindowsPackage),
            1 => Ok(found.remove(0)),
            _ => Err(AssetIssue::Ambiguous(found)),
        }
    }
}

/// `launcher-entry.json` at the root of an app's repo, read at the release tag. Every field is
/// optional; a field that fails its check is left out (and listed in `warnings`) instead of
/// rejecting the whole file. `id`, `repo` and `publisher` are ignored: those come from
/// the catalog and the repo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    pub color: Option<Rgb>,
    pub name: Option<String>,
    pub tagline: Option<String>,
    pub description: Option<String>,
    pub website: Option<String>,
    pub icon: Option<String>,
    pub exe: Option<String>,
    pub asset_pattern: Option<String>,
    pub features: Vec<Feature>,
    pub platforms: Vec<String>,
    /// Fields that were present but left out, and why.
    pub warnings: Vec<String>,
}

impl Manifest {
    /// Fails only when the bytes aren't a JSON object (or are too large).
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(format!("{MANIFEST_PATH} is {} bytes; the limit is {MAX_MANIFEST_BYTES}", bytes.len()));
        }
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| format!("{MANIFEST_PATH} is not valid JSON: {e}"))?;
        let object = value.as_object().ok_or_else(|| format!("{MANIFEST_PATH} is not a JSON object"))?;
        let mut m = Self::default();
        let text = |key: &str, check: &dyn Fn(&str) -> Result<String, String>, warnings: &mut Vec<String>| match object
            .get(key)
        {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(s)) if s.trim().is_empty() => None,
            Some(serde_json::Value::String(s)) => match check(s) {
                Ok(v) if v.is_empty() => None,
                Ok(v) => Some(v),
                Err(e) => {
                    warnings.push(e);
                    None
                }
            },
            Some(_) => {
                warnings.push(format!("`{key}` is not a string"));
                None
            }
        };
        let mut warnings = Vec::new();
        m.color = match object.get("color") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(s)) if s.trim().is_empty() => None,
            Some(serde_json::Value::String(s)) => parse_color(s).map_err(|e| warnings.push(e)).ok(),
            Some(_) => {
                warnings.push("color is not a string".into());
                None
            }
        };
        m.name = text("name", &|s| check_text("name", s, 60, false), &mut warnings);
        m.tagline = text("tagline", &|s| check_text("tagline", s, 120, false), &mut warnings);
        m.description = text("description", &|s| check_paragraphs("description", s, 2000), &mut warnings);
        m.website = text("website", &check_website, &mut warnings);
        m.icon = text("icon", &|s| check_relative_path("icon", s, ".png"), &mut warnings);
        m.exe = text("exe", &|s| check_relative_path("exe", s, ".exe"), &mut warnings);
        m.asset_pattern = text("asset_pattern", &check_asset_pattern, &mut warnings);
        m.features = parse_features(object.get("features"), &mut warnings);
        m.platforms = parse_platforms(object.get("platforms"), &mut warnings);
        m.warnings = warnings;
        Ok(m)
    }
}

fn parse_features(value: Option<&serde_json::Value>, warnings: &mut Vec<String>) -> Vec<Feature> {
    let Some(value) = value.filter(|v| !v.is_null()) else { return Vec::new() };
    let Some(items) = value.as_array() else {
        warnings.push("`features` is not a list".into());
        return Vec::new();
    };
    if items.len() > MAX_FEATURES {
        warnings.push(format!("`features` lists {} items; only the first {MAX_FEATURES} are shown", items.len()));
    }
    let mut features = Vec::new();
    for (i, item) in items.iter().take(MAX_FEATURES).enumerate() {
        let field = |key: &str| item.get(key).and_then(serde_json::Value::as_str).unwrap_or("");
        let parsed = check_text("features.title", field("title"), 60, true).and_then(|title| {
            check_paragraphs("features.text", field("text"), 400).map(|text| Feature { title, text })
        });
        match parsed {
            Ok(feature) => features.push(feature),
            Err(e) => warnings.push(format!("feature {}: {e}", i + 1)),
        }
    }
    features
}

fn parse_platforms(value: Option<&serde_json::Value>, warnings: &mut Vec<String>) -> Vec<String> {
    let Some(value) = value.filter(|v| !v.is_null()) else { return Vec::new() };
    let Some(items) = value.as_array() else {
        warnings.push("`platforms` is not a list".into());
        return Vec::new();
    };
    items
        .iter()
        .take(8)
        .filter_map(|p| match p.as_str().map(|s| check_text("platforms", s, 24, true)) {
            Some(Ok(p)) => Some(p),
            _ => {
                warnings.push("`platforms` has an entry that isn't a short text".into());
                None
            }
        })
        .collect()
}

/// The install id for a repo name: lowercased, runs of anything but letters and digits become one
/// hyphen, cut to 40 characters (`My_App.rs` → `my-app-rs`).
pub fn id_from_repo_name(name: &str) -> Result<String, String> {
    let mut id = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    id.truncate(40);
    let id = id.trim_end_matches('-').to_owned();
    if is_reserved_device_name(&id) {
        return Err(format!("repo name `{name}` gives `{id}`, a name Windows reserves for devices"));
    }
    check_id(&id).map(|()| id).map_err(|_| format!("repo name `{name}` gives no usable id"))
}

/// The first `max` characters of `text`.
fn clip_chars(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(max.saturating_sub(1)).collect();
    clipped.truncate(clipped.trim_end().len());
    clipped.push('…');
    clipped
}

/// A row that was left out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowError {
    /// Position in the `apps` array.
    pub index: usize,
    /// The row's `repo`, when it had a readable one.
    pub id: Option<String>,
    pub reason: String,
}

/// A parsed catalog: the valid apps in catalog order, and the rows that were skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub apps: Vec<AppEntry>,
    pub skipped: Vec<RowError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureError {
    /// The public key isn't 32 bytes of hex, or isn't a valid Ed25519 point.
    BadKey,
    /// The signature text isn't base64 of exactly 64 bytes.
    Malformed,
    /// Well-formed, but it doesn't match these bytes and this key.
    Mismatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    TooLarge(usize),
    Signature(SignatureError),
    Json(String),
    UnsupportedSchema(u32),
    TooManyApps(usize),
    NoValidApps(Vec<RowError>),
}

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BadKey => "the catalog public key is invalid",
            Self::Malformed => "the catalog signature is malformed",
            Self::Mismatch => "the catalog signature does not match",
        })
    }
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge(n) => write!(f, "catalog is {n} bytes; the limit is {MAX_CATALOG_BYTES}"),
            Self::Signature(e) => e.fmt(f),
            Self::Json(e) => write!(f, "catalog is not valid JSON: {e}"),
            Self::UnsupportedSchema(v) => write!(f, "catalog schema {v} is not supported (expected {SCHEMA_VERSION})"),
            Self::TooManyApps(n) => write!(f, "catalog lists {n} apps; the limit is {MAX_APPS}"),
            Self::NoValidApps(_) => f.write_str("catalog has no valid apps"),
        }
    }
}

impl std::error::Error for SignatureError {}
impl std::error::Error for CatalogError {}

/// The pinned Ed25519 public key the catalog must be signed with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogKey(VerifyingKey);

impl CatalogKey {
    /// From 64 hex characters (32 bytes), surrounding whitespace allowed.
    pub fn from_hex(text: &str) -> Result<Self, SignatureError> {
        let mut bytes = [0u8; 32];
        hex::decode_to_slice(text.trim(), &mut bytes).map_err(|_| SignatureError::BadKey)?;
        VerifyingKey::from_bytes(&bytes).map(Self).map_err(|_| SignatureError::BadKey)
    }

    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, SignatureError> {
        VerifyingKey::from_bytes(bytes).map(Self).map_err(|_| SignatureError::BadKey)
    }

    /// Checks `signature_text` (base64 of a 64-byte Ed25519 signature) over the exact `bytes`.
    pub fn verify(&self, bytes: &[u8], signature_text: &str) -> Result<(), SignatureError> {
        if signature_text.len() > MAX_SIGNATURE_CHARS {
            return Err(SignatureError::Malformed);
        }
        let raw = BASE64.decode(signature_text.trim()).map_err(|_| SignatureError::Malformed)?;
        let raw: [u8; 64] = raw.try_into().map_err(|_| SignatureError::Malformed)?;
        let signature = Signature::from_bytes(&raw);
        self.0.verify_strict(bytes, &signature).map_err(|_| SignatureError::Mismatch)
    }
}

impl Catalog {
    /// The only way to load a catalog from the network or a cache: size, then signature, then parse.
    pub fn parse_signed(bytes: &[u8], signature_text: &str, key: &CatalogKey) -> Result<Self, CatalogError> {
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge(bytes.len()));
        }
        key.verify(bytes, signature_text).map_err(CatalogError::Signature)?;
        Self::parse_unverified(bytes)
    }

    /// Parses without a signature check. For the copy bundled into the binary and for tests only.
    pub fn parse_unverified(bytes: &[u8]) -> Result<Self, CatalogError> {
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge(bytes.len()));
        }
        let raw: RawCatalog = serde_json::from_slice(bytes).map_err(|e| CatalogError::Json(e.to_string()))?;
        if raw.schema != SCHEMA_VERSION {
            return Err(CatalogError::UnsupportedSchema(raw.schema));
        }
        if raw.apps.len() > MAX_APPS {
            return Err(CatalogError::TooManyApps(raw.apps.len()));
        }

        let mut apps: Vec<AppEntry> = Vec::with_capacity(raw.apps.len());
        let mut skipped = Vec::new();
        for (index, value) in raw.apps.into_iter().enumerate() {
            let repo_text = value.get("repo").and_then(|v| v.as_str()).map(str::to_owned);
            let result = serde_json::from_value::<RawRow>(value)
                .map_err(|e| e.to_string())
                .and_then(RawRow::validate)
                .and_then(|app| {
                    if apps.iter().any(|a| a.repo.to_string().eq_ignore_ascii_case(&app.repo.to_string())) {
                        Err(format!("`{}` is listed twice", app.repo))
                    } else if let Some(other) = apps.iter().find(|a| a.id == app.id) {
                        Err(format!("`{}` and `{}` would both install as `{}`", other.repo, app.repo, app.id))
                    } else {
                        Ok(app)
                    }
                });
            match result {
                Ok(app) => apps.push(app),
                Err(reason) => skipped.push(RowError { index, id: repo_text, reason }),
            }
        }
        if apps.is_empty() {
            return Err(CatalogError::NoValidApps(skipped));
        }
        Ok(Self { apps, skipped })
    }

    pub fn get(&self, id: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|a| a.id == id)
    }
}

#[derive(Deserialize)]
struct RawCatalog {
    schema: u32,
    apps: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawRow {
    repo: String,
}

impl RawRow {
    fn validate(self) -> Result<AppEntry, String> {
        let repo = parse_repo(&self.repo)?;
        AppEntry::from_repo(repo, DEFAULT_COLOR)
    }
}

/// Like `check_text`, but line breaks and tabs are allowed (a description, a feature's text).
fn check_paragraphs(field: &str, value: &str, max_chars: usize) -> Result<String, String> {
    let value = value.trim().replace("\r\n", "\n");
    if value.chars().count() > max_chars {
        return Err(format!("`{field}` is longer than {max_chars} characters"));
    }
    if value.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(format!("`{field}` contains control characters"));
    }
    Ok(value)
}

fn check_id(id: &str) -> Result<(), String> {
    let ok_len = (1..=40).contains(&id.len());
    let ok_chars = id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let ok_ends = !id.starts_with('-') && !id.ends_with('-') && !id.contains("--");
    if ok_len && ok_chars && ok_ends {
        Ok(())
    } else {
        Err(format!("invalid id `{id}`: use 1-40 lowercase letters, digits and single inner hyphens"))
    }
}

fn check_text(field: &str, value: &str, max_chars: usize, required: bool) -> Result<String, String> {
    let value = value.trim();
    if required && value.is_empty() {
        return Err(format!("`{field}` is empty"));
    }
    if value.chars().count() > max_chars {
        return Err(format!("`{field}` is longer than {max_chars} characters"));
    }
    if value.chars().any(char::is_control) {
        return Err(format!("`{field}` contains control characters"));
    }
    Ok(value.to_owned())
}

fn parse_repo(text: &str) -> Result<Repo, String> {
    let bad = || format!("invalid repo `{text}`: expected `owner/name`");
    let (owner, name) = text.split_once('/').ok_or_else(bad)?;
    let owner_ok = (1..=39).contains(&owner.len())
        && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !owner.starts_with('-');
    let name_ok = (1..=100).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && name != "."
        && name != "..";
    if owner_ok && name_ok { Ok(Repo { owner: owner.to_owned(), name: name.to_owned() }) } else { Err(bad()) }
}

fn parse_color(text: &str) -> Result<Rgb, String> {
    let bad = || format!("invalid color `{text}`: expected `#RRGGBB`");
    let hex_part = text.strip_prefix('#').ok_or_else(bad)?;
    let mut rgb = [0u8; 3];
    if hex_part.len() != 6 {
        return Err(bad());
    }
    hex::decode_to_slice(hex_part, &mut rgb).map_err(|_| bad())?;
    Ok(Rgb(rgb))
}

/// An `https://` address with a host, ≤ 200 characters, no spaces or control characters.
/// Opened in the user's browser, never fetched by the launcher.
fn check_website(url: &str) -> Result<String, String> {
    let bad = |why: &str| format!("invalid website `{url}`: {why}");
    if url.len() > 200 {
        return Err(bad("longer than 200 characters"));
    }
    let rest = url.strip_prefix("https://").ok_or_else(|| bad("must start with https://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.contains('@') {
        return Err(bad("needs a host and no user info"));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad("contains spaces or control characters"));
    }
    Ok(url.to_owned())
}

fn check_asset_pattern(pattern: &str) -> Result<String, String> {
    let bad = |why: &str| format!("invalid asset_pattern `{pattern}`: {why}");
    if pattern.len() > 100 {
        return Err(bad("too long"));
    }
    if !pattern.contains("{version}") {
        return Err(bad("must contain {version}"));
    }
    if !pattern.ends_with(".zip") {
        return Err(bad("must end in .zip"));
    }
    let literal = pattern.replace("{id}", "").replace("{version}", "");
    if !literal.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
        return Err(bad("only letters, digits, `.`, `_`, `-` and the {id}/{version} placeholders are allowed"));
    }
    Ok(pattern.to_owned())
}

/// A relative path inside a package or repo: `/` or `\` separators, normalised to `/`,
/// no empty, `.` or `..` parts, no drive letters, streams or reserved characters.
fn check_relative_path(field: &str, path: &str, extension: &str) -> Result<String, String> {
    let bad = |why: &str| format!("invalid {field} `{path}`: {why}");
    if path.is_empty() || path.len() > 200 {
        return Err(bad("must be 1-200 characters"));
    }
    if !path.to_ascii_lowercase().ends_with(extension) {
        return Err(bad(&format!("must end in {extension}")));
    }
    let mut parts = Vec::new();
    for part in path.split(['/', '\\']) {
        if part.is_empty() || part == "." || part == ".." {
            return Err(bad("must be relative, without empty, `.` or `..` parts"));
        }
        if part.chars().any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
            return Err(bad("contains a character Windows doesn't allow"));
        }
        if part.ends_with('.') || part.ends_with(' ') || part.starts_with(' ') {
            return Err(bad("a part starts with a space or ends in a dot or space"));
        }
        if is_reserved_device_name(part) {
            return Err(bad("uses a name Windows reserves for devices (CON, NUL, COM1…)"));
        }
        parts.push(part);
    }
    Ok(parts.join("/"))
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9` (any case, any extension, also with
/// superscript digits): Windows opens a device instead of a file for these names.
fn is_reserved_device_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end().to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        // Prefix stripping, not byte slicing: a multi-byte character at byte 3 must not panic.
        _ => matches!(
            stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        ),
    }
}

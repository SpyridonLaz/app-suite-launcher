//! The app catalog: `catalog/apps.json` in the launcher repo, plus `apps.json.sig`.
//!
//! Trust order: size limit → Ed25519 signature over the exact bytes → JSON parse → per-row
//! validation. A row that fails validation is skipped (and reported), so one bad entry can't
//! take the whole library down; a document with no valid rows is rejected.
//!
//! Format (schema 1):
//! ```json
//! { "schema": 1,
//!   "apps": [ { "id": "notepad-ai", "name": "Notepad AI", "tagline": "Notes with an assistant",
//!               "repo": "owner/notepad-ai", "publisher": "Me", "color": "#4F8CFF",
//!               "exe": "NotepadAI.exe", "asset_pattern": "{id}-{version}-win-x64.zip",
//!               "icon": "icons/notepad-ai.png" } ] }
//! ```
//! `tagline`, `asset_pattern`, `icon` and `website` are optional. Unknown fields are ignored so newer
//! catalogs still load in older launchers.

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
pub const SCHEMA_VERSION: u32 = 1;
/// Release asset name used when an entry gives none.
pub const DEFAULT_ASSET_PATTERN: &str = "{id}-{version}-win-x64.zip";

/// An sRGB colour from the catalog (`#RRGGBB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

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

/// One validated app from the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    /// Machine name: lowercase letters, digits and inner hyphens. Also the install folder name.
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub repo: Repo,
    pub publisher: String,
    pub color: Rgb,
    /// Release asset name with `{id}` and `{version}` placeholders; always ends in `.zip`.
    pub asset_pattern: String,
    /// Path of the exe inside the package, `/`-separated, relative, no `..`.
    pub exe: String,
    /// Icon path inside the launcher repo, `/`-separated, relative, `.png`.
    pub icon: Option<String>,
    /// The app's web page (`https://` only), for the ⋯ menu's "Website".
    pub website: Option<String>,
}

impl AppEntry {
    /// The release asset this app ships for `version`, e.g. `notepad-ai-1.2.0-win-x64.zip`.
    pub fn asset_name(&self, version: &Version) -> String {
        self.asset_pattern.replace("{id}", &self.id).replace("{version}", &version.to_string())
    }
}

/// A row that was left out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowError {
    /// Position in the `apps` array.
    pub index: usize,
    /// The row's `id`, when it had a readable one.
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
            let id = value.get("id").and_then(|v| v.as_str()).map(str::to_owned);
            let result = serde_json::from_value::<RawApp>(value)
                .map_err(|e| e.to_string())
                .and_then(RawApp::validate)
                .and_then(|app| {
                    if apps.iter().any(|a| a.id == app.id) {
                        Err(format!("duplicate id `{}`", app.id))
                    } else {
                        Ok(app)
                    }
                });
            match result {
                Ok(app) => apps.push(app),
                Err(reason) => skipped.push(RowError { index, id, reason }),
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
struct RawApp {
    id: String,
    name: String,
    #[serde(default)]
    tagline: Option<String>, // `null` treated like a missing tagline
    repo: String,
    publisher: String,
    color: String,
    exe: String,
    asset_pattern: Option<String>,
    icon: Option<String>,
    website: Option<String>,
}

impl RawApp {
    fn validate(self) -> Result<AppEntry, String> {
        check_id(&self.id)?;
        let name = check_text("name", &self.name, 60, true)?;
        let tagline = check_text("tagline", self.tagline.as_deref().unwrap_or(""), 120, false)?;
        let publisher = check_text("publisher", &self.publisher, 60, true)?;
        let repo = parse_repo(&self.repo)?;
        let color = parse_color(&self.color)?;
        let asset_pattern = check_asset_pattern(self.asset_pattern.as_deref().unwrap_or(DEFAULT_ASSET_PATTERN))?;
        let exe = check_relative_path("exe", &self.exe, ".exe")?;
        let icon = self.icon.as_deref().map(|p| check_relative_path("icon", p, ".png")).transpose()?;
        let website = self.website.as_deref().map(check_website).transpose()?;
        Ok(AppEntry { id: self.id, name, tagline, repo, publisher, color, asset_pattern, exe, icon, website })
    }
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

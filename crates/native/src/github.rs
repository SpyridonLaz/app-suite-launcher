//! The GitHub REST calls the launcher needs: releases of a repo, a file of a repo, and
//! release-asset downloads.
//!
//! Token rules (architecture.md): the token is sent only to the API host, never in a URL, never
//! logged; asset downloads follow GitHub's redirect to its storage host **without** the token.

use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

pub const API_BASE: &str = "https://api.github.com";
/// Raw files of public repos. Not counted against the API rate limit.
pub const RAW_BASE: &str = "https://raw.githubusercontent.com";
/// How long to stop calling the API after a rate-limit answer that names no reset time.
const DEFAULT_LIMIT_WAIT: Duration = Duration::from_secs(60);
/// The longest stop honoured, whatever GitHub's headers say.
const MAX_LIMIT_WAIT: Duration = Duration::from_secs(60 * 60);
const USER_AGENT: &str = concat!("app-suite-launcher/", env!("CARGO_PKG_VERSION"));
/// Largest JSON or text body read into memory (releases list, catalog, checksums).
pub const MAX_TEXT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// 404: the repo/file doesn't exist, or it is private and this account (or no account) can't read it.
    NotFound,
    /// 401/403 without a rate-limit reason: the token was refused or lacks access.
    Denied,
    RateLimited,
    /// 301/302/307/308 from the API: the repo was renamed or moved (redirects aren't followed).
    Moved,
    Http(u16),
    Network(String),
    TooLarge,
    Cancelled,
    Io(String),
    BadResponse(String),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found, or no access"),
            Self::Denied => f.write_str("access denied"),
            Self::RateLimited => f.write_str("GitHub rate limit reached; sign in or try again later"),
            Self::Moved => f.write_str("the repo was renamed or moved; update its name in the catalog"),
            Self::Http(code) => write!(f, "GitHub answered HTTP {code}"),
            Self::Network(e) => write!(f, "network error: {e}"),
            Self::TooLarge => f.write_str("response too large"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Io(e) => write!(f, "disk error: {e}"),
            Self::BadResponse(e) => write!(f, "unexpected response: {e}"),
        }
    }
}

impl std::error::Error for FetchError {}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// The parts of `GET /repos/{repo}` the launcher uses.
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
pub struct RepoAbout {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
}

/// Percent-encodes everything but `A-Z a-z 0-9 - . _ ~` (one path segment or query value).
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One authenticated-or-anonymous GitHub client. Cheap to share behind an `Arc`.
pub struct Client {
    api: ureq::Agent,
    storage: ureq::Agent,
    /// Small raw-file reads with short timeouts: a slow raw host must not hold up a refresh.
    raw: ureq::Agent,
    api_base: String,
    token: Option<String>,
    /// URL → (ETag, body): a `304 Not Modified` reuses the body and doesn't use up the rate limit.
    etags: Mutex<HashMap<String, (String, Vec<u8>)>>,
    /// Raw-file host for public repos (`None`: always use the API).
    raw_base: Option<String>,
    /// Set by a rate-limit answer: no API call is made before this time.
    limited_until: Mutex<Option<SystemTime>>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print the token.
        f.debug_struct("Client").field("api_base", &self.api_base).field("signed_in", &self.token.is_some()).finish()
    }
}

impl Client {
    pub fn new(token: Option<String>) -> Self {
        Self::with_base(API_BASE, token).with_raw_base(RAW_BASE)
    }

    /// Fetch public files from `raw_base` (`{raw_base}/{owner}/{repo}/{ref}/{path}`) before
    /// falling back to the API. Without it (the default for `with_base`), only the API is used.
    #[must_use]
    pub fn with_raw_base(mut self, raw_base: &str) -> Self {
        self.raw_base = Some(raw_base.trim_end_matches('/').to_owned());
        self
    }

    /// A client against another API host (a local fake server in tests).
    pub fn with_base(api_base: &str, token: Option<String>) -> Self {
        let api = ureq::AgentBuilder::new()
            .user_agent(USER_AGENT)
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            // Redirects are followed by hand, so the token can be dropped first.
            .redirects(0)
            .build();
        let storage = ureq::AgentBuilder::new()
            .user_agent(USER_AGENT)
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .redirects(5)
            .build();
        let raw = ureq::AgentBuilder::new()
            .user_agent(USER_AGENT)
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(15))
            .redirects(0)
            .build();
        Self {
            api,
            storage,
            raw,
            api_base: api_base.trim_end_matches('/').to_owned(),
            token: token.filter(|t| !t.is_empty()),
            etags: Mutex::new(HashMap::new()),
            raw_base: None,
            limited_until: Mutex::new(None),
        }
    }

    /// When the API may be called again, while a rate limit is in force.
    pub fn rate_limited_until(&self) -> Option<SystemTime> {
        let until = (*self.limited_until.lock().ok()?)?;
        (until > SystemTime::now()).then_some(until)
    }

    /// Every API call goes through here: refused without a request while rate limited, and a
    /// rate-limit answer starts that stop.
    fn api_call(&self, request: ureq::Request) -> Result<ureq::Response, FetchError> {
        if self.rate_limited_until().is_some() {
            return Err(FetchError::RateLimited);
        }
        match request.call() {
            Ok(response) => Ok(response),
            Err(ureq::Error::Status(code, response)) => {
                let error = status_error(code, &response);
                if error == FetchError::RateLimited
                    && let Ok(mut slot) = self.limited_until.lock()
                {
                    *slot = Some(limit_end(&response, SystemTime::now()));
                }
                Err(error)
            }
            Err(ureq::Error::Transport(t)) => Err(FetchError::Network(t.kind().to_string())),
        }
    }

    pub fn is_signed_in(&self) -> bool {
        self.token.is_some()
    }

    fn api_request(&self, path: &str, accept: &str) -> ureq::Request {
        let mut request = self
            .api
            .get(&format!("{}{path}", self.api_base))
            .set("Accept", accept)
            .set("X-GitHub-Api-Version", "2022-11-28");
        if let Some(token) = &self.token {
            request = request.set("Authorization", &format!("Bearer {token}"));
        }
        request
    }

    /// GET an API path; small bodies only. Uses the ETag cache.
    pub fn get_api_bytes(&self, path: &str, accept: &str) -> Result<Vec<u8>, FetchError> {
        let key = format!("{accept} {path}");
        let cached = self.etags.lock().ok().and_then(|m| m.get(&key).cloned());
        let mut request = self.api_request(path, accept);
        if let Some((etag, _)) = &cached {
            request = request.set("If-None-Match", etag);
        }
        let response = self.api_call(request)?;
        if response.status() == 304 {
            return cached
                .map(|(_, body)| body)
                .ok_or_else(|| FetchError::BadResponse("304 without a cached copy".into()));
        }
        if matches!(response.status(), 301 | 302 | 307 | 308) {
            return Err(FetchError::Moved);
        }
        if response.status() != 200 {
            return Err(FetchError::Http(response.status()));
        }
        let etag = response.header("ETag").map(str::to_owned);
        let body = read_limited(response.into_reader(), MAX_TEXT_BYTES)?;
        if let (Some(etag), Ok(mut map)) = (etag, self.etags.lock()) {
            map.insert(key, (etag, body.clone()));
        }
        Ok(body)
    }

    /// The newest releases of `owner/name`, drafts left out.
    pub fn releases(&self, repo: &str) -> Result<Vec<Release>, FetchError> {
        let body = self.get_api_bytes(&format!("/repos/{repo}/releases?per_page=50"), "application/vnd.github+json")?;
        let releases: Vec<Release> =
            serde_json::from_slice(&body).map_err(|e| FetchError::BadResponse(e.to_string()))?;
        Ok(releases.into_iter().filter(|r| !r.draft).collect())
    }

    /// The raw bytes of `path` in `repo` at `branch` (Contents API).
    pub fn repo_file(&self, repo: &str, path: &str, branch: &str) -> Result<Vec<u8>, FetchError> {
        self.get_api_bytes(&format!("/repos/{repo}/contents/{path}?ref={branch}"), "application/vnd.github.raw")
    }

    /// The raw bytes of `path` in public `repo` at `branch`, from the raw-file host (no token, not
    /// counted against the API rate limit). `None` when this client has no raw host.
    pub fn public_raw_file(&self, repo: &str, path: &str, branch: &str) -> Option<Result<Vec<u8>, FetchError>> {
        let base = self.raw_base.as_ref()?;
        let path = path.split('/').map(encode_component).collect::<Vec<_>>().join("/");
        let url = format!("{base}/{repo}/{}/{path}", encode_component(branch));
        // Never sends the token.
        let result = call(self.raw.get(&url)).and_then(|response| match response.status() {
            200 => read_limited(response.into_reader(), MAX_TEXT_BYTES),
            code => Err(FetchError::Http(code)),
        });
        Some(result)
    }

    /// The raw bytes of `path` in `repo` at `reference` (a tag or branch; `None`: the default
    /// branch). Path parts and the reference are percent-encoded.
    pub fn repo_file_at(&self, repo: &str, path: &str, reference: Option<&str>) -> Result<Vec<u8>, FetchError> {
        let path = path.split('/').map(encode_component).collect::<Vec<_>>().join("/");
        let query = reference.map(|r| format!("?ref={}", encode_component(r))).unwrap_or_default();
        self.get_api_bytes(&format!("/repos/{repo}/contents/{path}{query}"), "application/vnd.github.raw")
    }

    /// The repo's GitHub "About": description and homepage.
    pub fn repo_about(&self, repo: &str) -> Result<RepoAbout, FetchError> {
        let body = self.get_api_bytes(&format!("/repos/{repo}"), "application/vnd.github+json")?;
        serde_json::from_slice(&body).map_err(|e| FetchError::BadResponse(e.to_string()))
    }

    /// Downloads a release asset into `out`, at most `max_bytes`. `on_chunk(bytes_so_far)` is
    /// called as data arrives and returns false to cancel.
    pub fn download_asset(
        &self,
        repo: &str,
        asset: &Asset,
        max_bytes: u64,
        out: &mut dyn Write,
        on_chunk: &mut dyn FnMut(u64) -> bool,
    ) -> Result<u64, FetchError> {
        let path = format!("/repos/{repo}/releases/assets/{}", asset.id);
        let response = self.api_call(self.api_request(&path, "application/octet-stream"))?;
        let response = match response.status() {
            200 => response,
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .header("Location")
                    .ok_or_else(|| FetchError::BadResponse("redirect without a Location".into()))?
                    .to_owned();
                if !allowed_redirect(&location) {
                    return Err(FetchError::BadResponse("redirect to a non-HTTPS address".into()));
                }
                // No Authorization header here: the storage host must never see the token.
                call(self.storage.get(&location).set("Accept", "application/octet-stream"))?
            }
            code => return Err(FetchError::Http(code)),
        };
        if response.status() != 200 {
            return Err(FetchError::Http(response.status()));
        }
        copy_limited(response.into_reader(), out, max_bytes, on_chunk)
    }

    /// The signed-in account's login, to show "Signed in as …".
    pub fn login(&self) -> Result<String, FetchError> {
        #[derive(Deserialize)]
        struct User {
            login: String,
        }
        let body = self.get_api_bytes("/user", "application/vnd.github+json")?;
        let user: User = serde_json::from_slice(&body).map_err(|e| FetchError::BadResponse(e.to_string()))?;
        Ok(user.login)
    }
}

/// Asset downloads may only be redirected to HTTPS, or to plain HTTP on exactly `127.0.0.1`
/// (the local fake server in tests). The host is parsed, not prefix-matched, so
/// `127.0.0.1.evil.example`, `127.0.0.1@evil.example` and `127.0.0.10` are refused.
pub fn allowed_redirect(location: &str) -> bool {
    if location.starts_with("https://") {
        return true;
    }
    let Some(rest) = location.strip_prefix("http://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    host == "127.0.0.1" && port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn call(request: ureq::Request) -> Result<ureq::Response, FetchError> {
    match request.call() {
        Ok(response) => Ok(response),
        Err(ureq::Error::Status(code, response)) => Err(status_error(code, &response)),
        Err(ureq::Error::Transport(t)) => Err(FetchError::Network(t.kind().to_string())),
    }
}

/// When a rate limit ends: `retry-after` (seconds) or `x-ratelimit-reset` (epoch seconds), else
/// a minute; never more than an hour ahead, so a wrong clock or header can't stop it for long.
fn limit_end(response: &ureq::Response, now: SystemTime) -> SystemTime {
    let header = |name| response.header(name).and_then(|v: &str| v.trim().parse::<u64>().ok());
    let wait = if let Some(secs) = header("retry-after") {
        Duration::from_secs(secs)
    } else if let Some(reset) = header("x-ratelimit-reset") {
        let now_secs = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Duration::from_secs(reset.saturating_sub(now_secs))
    } else {
        DEFAULT_LIMIT_WAIT
    };
    now + wait.clamp(Duration::from_secs(1), MAX_LIMIT_WAIT)
}

fn status_error(code: u16, response: &ureq::Response) -> FetchError {
    let out_of_quota = response.header("x-ratelimit-remaining") == Some("0");
    match code {
        404 => FetchError::NotFound,
        429 => FetchError::RateLimited,
        403 if out_of_quota => FetchError::RateLimited,
        401 | 403 => FetchError::Denied,
        _ => FetchError::Http(code),
    }
}

/// Reads at most `max` bytes; more is an error, not a silent cut.
pub fn read_limited(reader: impl Read, max: u64) -> Result<Vec<u8>, FetchError> {
    let mut body = Vec::new();
    reader.take(max.saturating_add(1)).read_to_end(&mut body).map_err(|e| FetchError::Network(e.to_string()))?;
    if body.len() as u64 > max {
        return Err(FetchError::TooLarge);
    }
    Ok(body)
}

/// Streams `reader` into `out`, refusing more than `max` bytes. `on_chunk` returning false cancels.
pub fn copy_limited(
    mut reader: impl Read,
    out: &mut dyn Write,
    max: u64,
    on_chunk: &mut dyn FnMut(u64) -> bool,
) -> Result<u64, FetchError> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| FetchError::Network(e.to_string()))?;
        if n == 0 {
            return Ok(total);
        }
        total += n as u64;
        if total > max {
            return Err(FetchError::TooLarge);
        }
        out.write_all(&buf[..n]).map_err(|e| FetchError::Io(e.to_string()))?;
        if !on_chunk(total) {
            return Err(FetchError::Cancelled);
        }
    }
}

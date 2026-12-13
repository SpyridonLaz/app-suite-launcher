//! Optional GitHub sign-in (OAuth device flow). Signed out, the launcher sees public repos only;
//! signed in, it also sees the private repos that account can read.
//!
//! The token lives only in Windows Credential Manager: never on disk, in a log, or in a URL.
//! The client ID is public by design (device flow has no client secret). It is set at build time
//! with `APP_SUITE_GITHUB_CLIENT_ID`; a build without it simply can't sign in.

use std::time::{Duration, Instant};

use serde::Deserialize;

const KEYRING_SERVICE: &str = "app-suite-launcher";
const KEYRING_USER: &str = "github-token";
const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";

/// The OAuth / GitHub App client ID, if this build has one.
pub fn client_id() -> Option<&'static str> {
    option_env!("APP_SUITE_GITHUB_CLIENT_ID").filter(|id| !id.trim().is_empty())
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    #[serde(default = "default_interval")]
    pub interval: u64,
}

fn default_interval() -> u64 {
    5
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    error: Option<String>,
    interval: Option<u64>,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(concat!("app-suite-launcher/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()
}

/// Step 1: ask GitHub for a code the user types at `verification_uri`.
pub fn start(client_id: &str) -> Result<DeviceCode, String> {
    // `repo` lets the token read private repos; GitHub Apps ignore scopes and use their own permissions.
    let response = agent()
        .post(DEVICE_CODE_URL)
        .set("Accept", "application/json")
        .send_form(&[("client_id", client_id), ("scope", "repo")])
        .map_err(|e| format!("couldn't start sign-in: {}", short(&e)))?;
    parse_json::<DeviceCode>(response)
}

/// Step 2: wait until the user approves (or the code expires, or `keep_going` returns false).
pub fn wait_for_token(client_id: &str, code: &DeviceCode, keep_going: &dyn Fn() -> bool) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(code.expires_in.min(30 * 60));
    let mut interval = code.interval.clamp(1, 60);
    while Instant::now() < deadline {
        // Sleep in small steps so cancelling is quick.
        for _ in 0..interval * 4 {
            if !keep_going() {
                return Err("sign-in cancelled".into());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let response = agent()
            .post(TOKEN_URL)
            .set("Accept", "application/json")
            .send_form(&[
                ("client_id", client_id),
                ("device_code", code.device_code.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .map_err(|e| format!("sign-in failed: {}", short(&e)))?;
        let body: TokenResponse = parse_json(response)?;
        if let Some(token) = body.access_token.filter(|t| !t.is_empty()) {
            return Ok(token);
        }
        match body.error.as_deref() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval = body.interval.unwrap_or(interval + 5).clamp(1, 60),
            Some("expired_token") => return Err("the code expired; try again".into()),
            Some("access_denied") => return Err("sign-in was declined".into()),
            Some(other) => return Err(format!("sign-in failed: {other}")),
            None => return Err("sign-in failed: no token in the answer".into()),
        }
    }
    Err("the code expired; try again".into())
}

fn parse_json<T: serde::de::DeserializeOwned>(response: ureq::Response) -> Result<T, String> {
    let body = crate::github::read_limited(response.into_reader(), 64 * 1024).map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map_err(|e| format!("unexpected sign-in response: {e}"))
}

fn short(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        ureq::Error::Transport(t) => t.kind().to_string(),
    }
}

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|e| format!("Credential Manager unavailable: {e}"))
}

pub fn load_token() -> Option<String> {
    entry().ok()?.get_password().ok().filter(|t| !t.is_empty())
}

pub fn save_token(token: &str) -> Result<(), String> {
    entry()?.set_password(token).map_err(|e| format!("couldn't save the sign-in: {e}"))
}

pub fn delete_token() -> Result<(), String> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("couldn't remove the sign-in: {e}")),
    }
}

//! Rate-limit stop, the raw host, About freshness and the backend helpers.

mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{Reply, Server, TempDir};
use suite_native::app_meta::{self, ABOUT_MAX_AGE};
use suite_native::backend::{LAUNCHER_CHECK_EVERY, launcher_checked_recently, rate_limit_message};
use suite_native::catalog::{self, Source};
use suite_native::github::{Asset, Client, FetchError};

const RELEASES: &str = "/repos/o/app/releases?per_page=50";
const OTHER: &str = "/repos/o/app";

fn epoch_secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn limited_reply() -> Reply {
    Reply::status(403).header("x-ratelimit-remaining", "0")
}

/// Trips the limit with `reply` and returns the client, the server and the stop time.
fn tripped(reply: Reply) -> (Client, Server, SystemTime) {
    let server = Server::start();
    server.route(RELEASES, reply);
    server.route(OTHER, Reply::ok(r#"{"description":"d"}"#));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(client.releases("o/app").unwrap_err(), FetchError::RateLimited);
    let until = client.rate_limited_until().expect("a stop must be set");
    (client, server, until)
}

fn secs_ahead(until: SystemTime) -> f64 {
    until.duration_since(SystemTime::now()).map_or(0.0, |d| d.as_secs_f64())
}

// ---- stop behaviour ----

#[test]
fn no_stop_before_any_limit() {
    let server = Server::start();
    server.route(RELEASES, Reply::ok("[]"));
    let client = Client::with_base(&server.base(), None);
    client.releases("o/app").unwrap();
    assert!(client.rate_limited_until().is_none());
}

#[test]
fn after_a_limit_other_calls_send_no_request() {
    let (client, server, _) = tripped(limited_reply());
    assert_eq!(server.requests().len(), 1);
    assert_eq!(client.repo_about("o/app").unwrap_err(), FetchError::RateLimited);
    assert_eq!(client.releases("o/app").unwrap_err(), FetchError::RateLimited);
    assert_eq!(client.repo_file("o/app", "a.json", "main").unwrap_err(), FetchError::RateLimited);
    assert_eq!(client.repo_file_at("o/app", "a.json", Some("v1")).unwrap_err(), FetchError::RateLimited);
    assert_eq!(client.login().unwrap_err(), FetchError::RateLimited);
    assert_eq!(server.requests().len(), 1, "no further request may be sent");
}

#[test]
fn download_asset_is_refused_while_limited() {
    let (client, server, _) = tripped(limited_reply());
    let mut out = Vec::new();
    let asset = Asset { id: 5, name: "x.zip".into(), size: 0 };
    let r = client.download_asset("o/app", &asset, 1000, &mut out, &mut |_| true);
    assert_eq!(r.unwrap_err(), FetchError::RateLimited);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn status_429_sets_a_stop() {
    let (_, _, until) = tripped(Reply::status(429));
    assert!(secs_ahead(until) > 0.0);
}

#[test]
fn plain_403_is_denied_and_sets_no_stop() {
    let server = Server::start();
    server.route(RELEASES, Reply::status(403));
    server.route(OTHER, Reply::ok(r#"{"description":"d"}"#));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(client.releases("o/app").unwrap_err(), FetchError::Denied);
    assert!(client.rate_limited_until().is_none());
    assert!(client.repo_about("o/app").is_ok());
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn quota_left_403_sets_no_stop() {
    let server = Server::start();
    server.route(RELEASES, Reply::status(403).header("x-ratelimit-remaining", "5"));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(client.releases("o/app").unwrap_err(), FetchError::Denied);
    assert!(client.rate_limited_until().is_none());
}

#[test]
fn a_non_limit_error_sets_no_stop() {
    let server = Server::start();
    server.route(RELEASES, Reply::status(500));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(client.releases("o/app").unwrap_err(), FetchError::Http(500));
    assert!(client.rate_limited_until().is_none());
}

// ---- stop length ----

#[test]
fn retry_after_sets_the_stop() {
    let (_, _, until) = tripped(Reply::status(429).header("retry-after", "120"));
    let s = secs_ahead(until);
    assert!((115.0..=121.0).contains(&s), "{s}");
}

#[test]
fn retry_after_wins_over_reset() {
    let reset = epoch_secs(SystemTime::now()) + 1800;
    let (_, _, until) =
        tripped(limited_reply().header("retry-after", "90").header("x-ratelimit-reset", &reset.to_string()));
    let s = secs_ahead(until);
    assert!((85.0..=91.0).contains(&s), "{s}");
}

#[test]
fn reset_header_sets_the_stop() {
    let reset = epoch_secs(SystemTime::now()) + 600;
    let (_, _, until) = tripped(limited_reply().header("x-ratelimit-reset", &reset.to_string()));
    let s = secs_ahead(until);
    assert!((595.0..=601.0).contains(&s), "{s}");
}

#[test]
fn no_headers_defaults_to_about_a_minute() {
    let (_, _, until) = tripped(limited_reply());
    let s = secs_ahead(until);
    assert!((55.0..=61.0).contains(&s), "{s}");
}

#[test]
fn garbage_headers_fall_back_to_the_default() {
    let (_, _, until) = tripped(limited_reply().header("retry-after", "soon").header("x-ratelimit-reset", "never"));
    let s = secs_ahead(until);
    assert!((55.0..=61.0).contains(&s), "{s}");
}

#[test]
fn huge_retry_after_is_clamped_to_an_hour() {
    let (_, _, until) = tripped(Reply::status(429).header("retry-after", "999999"));
    let s = secs_ahead(until);
    assert!((3590.0..=3601.0).contains(&s), "{s}");
}

#[test]
fn far_future_reset_is_clamped_to_an_hour() {
    let reset = epoch_secs(SystemTime::now()) + 86_400;
    let (_, _, until) = tripped(limited_reply().header("x-ratelimit-reset", &reset.to_string()));
    let s = secs_ahead(until);
    assert!((3590.0..=3601.0).contains(&s), "{s}");
}

#[test]
fn reset_in_the_past_is_clamped_to_one_second() {
    let reset = epoch_secs(SystemTime::now()) - 500;
    let (client, _, until) = tripped(limited_reply().header("x-ratelimit-reset", &reset.to_string()));
    assert!(secs_ahead(until) <= 1.01);
    // Once the second passes the stop ends and requests go out again.
    std::thread::sleep(Duration::from_millis(1300));
    assert!(client.rate_limited_until().is_none());
}

#[test]
fn zero_retry_after_is_clamped_to_one_second() {
    let (client, server, until) = tripped(Reply::status(429).header("retry-after", "0"));
    assert!(secs_ahead(until) <= 1.01);
    std::thread::sleep(Duration::from_millis(1300));
    assert!(client.rate_limited_until().is_none());
    assert!(client.repo_about("o/app").is_ok());
    assert_eq!(server.requests().len(), 2);
}

// ---- raw host ----

fn catalog_paths() -> (&'static str, &'static str, &'static str, &'static str) {
    (
        "/o/launcher/main/catalog/apps.v3.json",
        "/o/launcher/main/catalog/apps.v3.json.sig",
        "/repos/o/launcher/contents/catalog/apps.v3.json?ref=main",
        "/repos/o/launcher/contents/catalog/apps.v3.json.sig?ref=main",
    )
}

#[test]
fn raw_file_is_none_without_a_raw_host() {
    let server = Server::start();
    let client = Client::with_base(&server.base(), None);
    assert!(client.public_raw_file("o/app", "a.txt", "main").is_none());
    assert!(server.requests().is_empty());
}

#[test]
fn raw_file_returns_the_body_from_the_raw_host() {
    let server = Server::start();
    server.route("/o/app/main/dir/a.txt", Reply::ok("hello"));
    let client = Client::with_base("http://127.0.0.1:1", None).with_raw_base(&server.base());
    assert_eq!(client.public_raw_file("o/app", "dir/a.txt", "main").unwrap().unwrap(), b"hello");
}

#[test]
fn raw_file_404_is_not_found() {
    let server = Server::start();
    let client = Client::with_base("http://127.0.0.1:1", None).with_raw_base(&server.base());
    assert_eq!(client.public_raw_file("o/app", "x", "main").unwrap().unwrap_err(), FetchError::NotFound);
}

#[test]
fn raw_file_trailing_slash_on_base_is_ignored() {
    let server = Server::start();
    server.route("/o/app/main/a", Reply::ok("x"));
    let client = Client::with_base("http://127.0.0.1:1", None).with_raw_base(&format!("{}/", server.base()));
    assert_eq!(client.public_raw_file("o/app", "a", "main").unwrap().unwrap(), b"x");
}

#[test]
fn raw_file_encodes_path_segments_and_branch() {
    let server = Server::start();
    server.route("/o/app/feat%2Fx/my%20dir/a%20b.txt", Reply::ok("enc"));
    let client = Client::with_base("http://127.0.0.1:1", None).with_raw_base(&server.base());
    assert_eq!(client.public_raw_file("o/app", "my dir/a b.txt", "feat/x").unwrap().unwrap(), b"enc");
}

#[test]
fn raw_file_never_sends_the_token() {
    let server = Server::start();
    server.route("/o/app/main/a", Reply::ok("x"));
    let client = Client::with_base("http://127.0.0.1:1", Some("sekrit".into())).with_raw_base(&server.base());
    client.public_raw_file("o/app", "a", "main").unwrap().unwrap();
    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    assert!(!reqs[0].headers.contains_key("authorization"), "{:?}", reqs[0].headers);
}

#[test]
fn raw_file_oversized_body_is_refused() {
    let server = Server::start();
    server.route("/o/app/main/big", Reply::ok(vec![0u8; (suite_native::github::MAX_TEXT_BYTES + 1) as usize]));
    let client = Client::with_base("http://127.0.0.1:1", None).with_raw_base(&server.base());
    assert!(client.public_raw_file("o/app", "big", "main").unwrap().is_err());
}

#[test]
fn raw_file_works_while_api_is_limited_and_leaves_the_stop_alone() {
    let server = Server::start();
    server.route(RELEASES, limited_reply());
    server.route("/o/app/main/a", Reply::ok("x"));
    server.route("/o/app/main/missing", Reply::status(429));
    let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
    client.releases("o/app").unwrap_err();
    let before = client.rate_limited_until().unwrap();
    assert_eq!(client.public_raw_file("o/app", "a", "main").unwrap().unwrap(), b"x");
    // A rate-limit-looking answer from the raw host doesn't change the API stop.
    assert!(client.public_raw_file("o/app", "missing", "main").unwrap().is_err());
    assert_eq!(client.rate_limited_until().unwrap(), before);
}

#[test]
fn raw_429_does_not_start_a_stop() {
    let server = Server::start();
    server.route("/o/app/main/a", Reply::status(429));
    let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
    assert!(client.public_raw_file("o/app", "a", "main").unwrap().is_err());
    assert!(client.rate_limited_until().is_none());
}

// ---- catalog: raw first, then API ----

#[test]
fn catalog_without_raw_host_uses_only_the_api() {
    let server = Server::start();
    let client = Client::with_base(&server.base(), None);
    let dir = TempDir::new("cat");
    let loaded = catalog::load(&client, "o/launcher", "main", dir.path());
    assert_eq!(loaded.source, Source::Bundled);
    let (raw_c, raw_s, api_c, _) = catalog_paths();
    assert!(server.requests_to(raw_c).is_empty() && server.requests_to(raw_s).is_empty());
    assert_eq!(server.requests_to(api_c).len(), 1);
}

#[test]
fn catalog_with_a_bad_raw_signature_falls_back_to_the_api() {
    let server = Server::start();
    let (raw_c, raw_s, api_c, _) = catalog_paths();
    server.route(raw_c, Reply::ok(r##"{"schema":3,"apps":[{"repo":"o/demo","color":"#112233"}]}"##));
    server.route(raw_s, Reply::ok("AAAA"));
    let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
    let dir = TempDir::new("cat");
    let loaded = catalog::load(&client, "o/launcher", "main", dir.path());
    assert_eq!(loaded.source, Source::Bundled, "unverified raw data must never be used");
    assert_eq!(server.requests_to(raw_c).len(), 1);
    assert_eq!(server.requests_to(api_c).len(), 1, "the API fallback must be tried");
}

#[test]
fn catalog_with_raw_404_falls_back_to_the_api() {
    let server = Server::start();
    let (raw_c, _, api_c, _) = catalog_paths();
    let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
    let dir = TempDir::new("cat");
    let loaded = catalog::load(&client, "o/launcher", "main", dir.path());
    assert_eq!(loaded.source, Source::Bundled);
    assert_eq!(server.requests_to(raw_c).len(), 1);
    assert_eq!(server.requests_to(api_c).len(), 1);
}

#[test]
fn catalog_with_raw_404_never_requests_the_raw_signature() {
    let server = Server::start();
    let (raw_c, raw_s, api_c, _) = catalog_paths();
    let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
    let dir = TempDir::new("cat");
    let _ = catalog::load(&client, "o/launcher", "main", dir.path());
    assert_eq!(server.requests_to(raw_c).len(), 1);
    assert!(server.requests_to(raw_s).is_empty(), "signature asked for although the list failed");
    assert_eq!(server.requests_to(api_c).len(), 1, "the API must be used");
}

#[test]
fn catalog_with_unreachable_raw_host_falls_back_to_the_api() {
    let server = Server::start();
    let (_, _, api_c, _) = catalog_paths();
    let client = Client::with_base(&server.base(), None).with_raw_base("http://127.0.0.1:1");
    let dir = TempDir::new("cat");
    let _ = catalog::load(&client, "o/launcher", "main", dir.path());
    assert_eq!(server.requests_to(api_c).len(), 1);
}

#[test]
fn catalog_raw_does_not_leak_the_token() {
    let server = Server::start();
    let (raw_c, raw_s, _, _) = catalog_paths();
    let client = Client::with_base(&server.base(), Some("sekrit".into())).with_raw_base(&server.base());
    let dir = TempDir::new("cat");
    let _ = catalog::load(&client, "o/launcher", "main", dir.path());
    for p in [raw_c, raw_s] {
        for r in server.requests_to(p) {
            assert!(!r.headers.contains_key("authorization"), "{p}");
        }
    }
}

// ---- About freshness ----

fn base_entry() -> suite_core::AppEntry {
    suite_core::AppEntry::from_repo(
        suite_core::Repo { owner: "o".into(), name: "app".into() },
        suite_core::Rgb([1, 2, 3]),
    )
    .unwrap()
}

fn age_about(cache: &std::path::Path, by: Duration) {
    let f = std::fs::OpenOptions::new().write(true).open(cache.join("meta/o~app/about.json")).unwrap();
    f.set_modified(SystemTime::now() - by).unwrap();
}

fn set_about_mtime(cache: &std::path::Path, t: SystemTime) {
    let f = std::fs::OpenOptions::new().write(true).open(cache.join("meta/o~app/about.json")).unwrap();
    f.set_modified(t).unwrap();
}

fn about_setup() -> (Server, Client, TempDir) {
    let server = Server::start();
    server.route(OTHER, Reply::ok(r#"{"description":"From About","homepage":"https://about.example"}"#));
    let client = Client::with_base(&server.base(), None);
    let dir = TempDir::new("about");
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(r.app.tagline, "From About");
    assert_eq!(server.requests_to(OTHER).len(), 1);
    (server, client, dir)
}

#[test]
fn fresh_about_is_not_requested_again() {
    let (server, client, dir) = about_setup();
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests_to(OTHER).len(), 1);
    assert_eq!(r.app.tagline, "From About");
    assert_eq!(r.app.website.as_deref(), Some("https://about.example"));
}

#[test]
fn about_just_under_the_max_age_is_still_fresh() {
    let (server, client, dir) = about_setup();
    age_about(dir.path(), ABOUT_MAX_AGE - Duration::from_secs(120));
    app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests_to(OTHER).len(), 1);
}

#[test]
fn stale_about_is_requested_and_rewritten() {
    let (server, client, dir) = about_setup();
    server.route(OTHER, Reply::ok(r#"{"description":"Newer","homepage":"https://about.example"}"#));
    age_about(dir.path(), Duration::from_secs(25 * 3600));
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests_to(OTHER).len(), 2);
    assert_eq!(r.app.tagline, "Newer");
    // Rewritten, so now fresh again.
    app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests_to(OTHER).len(), 2);
}

#[test]
fn about_with_a_future_mtime_is_not_fresh() {
    let (server, client, dir) = about_setup();
    set_about_mtime(dir.path(), SystemTime::now() + Duration::from_secs(3600));
    app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests_to(OTHER).len(), 2);
}

#[test]
fn stale_about_with_a_failing_request_uses_the_saved_one() {
    let (server, client, dir) = about_setup();
    server.route(OTHER, Reply::status(500));
    age_about(dir.path(), Duration::from_secs(48 * 3600));
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(r.app.tagline, "From About");
}

#[test]
fn stale_about_while_rate_limited_uses_the_saved_one_without_a_request() {
    let (server, client, dir) = about_setup();
    server.route(RELEASES, limited_reply());
    client.releases("o/app").unwrap_err();
    age_about(dir.path(), Duration::from_secs(48 * 3600));
    let before = server.requests().len();
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests().len(), before);
    assert_eq!(r.app.tagline, "From About");
}

#[test]
fn corrupt_fresh_about_is_requested() {
    let (server, client, dir) = about_setup();
    std::fs::write(dir.join("meta/o~app/about.json"), "{not json").unwrap();
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests_to(OTHER).len(), 2);
    assert_eq!(r.app.tagline, "From About");
}

// ---- launcher_checked_recently ----

fn stamp(dir: &TempDir, content: &str) {
    std::fs::write(dir.join("launcher-check"), content).unwrap();
}

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn checked_recently_false_without_a_stamp() {
    let dir = TempDir::new("lc");
    assert!(!launcher_checked_recently(dir.path(), at(1_000_000)));
    assert!(!launcher_checked_recently(&dir.join("nope"), at(1_000_000)));
}

#[test]
fn checked_recently_true_inside_the_window() {
    let dir = TempDir::new("lc");
    stamp(&dir, "1000000");
    assert!(launcher_checked_recently(dir.path(), at(1_000_000)));
    assert!(launcher_checked_recently(dir.path(), at(1_000_000 + LAUNCHER_CHECK_EVERY.as_secs() - 1)));
}

#[test]
fn checked_recently_false_at_and_after_the_boundary() {
    let dir = TempDir::new("lc");
    stamp(&dir, "1000000");
    assert!(!launcher_checked_recently(dir.path(), at(1_000_000 + LAUNCHER_CHECK_EVERY.as_secs())));
    assert!(!launcher_checked_recently(dir.path(), at(1_000_000 + 7 * 3600)));
}

#[test]
fn checked_recently_tolerates_whitespace() {
    let dir = TempDir::new("lc");
    stamp(&dir, " 1000000\n");
    assert!(launcher_checked_recently(dir.path(), at(1_000_010)));
}

#[test]
fn checked_recently_false_for_a_future_stamp() {
    let dir = TempDir::new("lc");
    stamp(&dir, "2000000");
    assert!(!launcher_checked_recently(dir.path(), at(1_000_000)));
}

#[test]
fn checked_recently_false_for_garbage() {
    for g in ["", "abc", "-5", "1.5", "99999999999999999999999"] {
        let dir = TempDir::new("lc");
        stamp(&dir, g);
        assert!(!launcher_checked_recently(dir.path(), at(1_000_000)), "{g:?}");
    }
}

// ---- rate_limit_message ----

fn msg(secs: u64, signed_in: bool) -> String {
    let now = at(1_000_000);
    rate_limit_message(now + Duration::from_secs(secs), now, signed_in)
}

#[test]
fn message_rounds_minutes_up() {
    assert!(msg(61, false).contains("about 2 minutes"));
    assert!(msg(120, false).contains("about 2 minutes"));
    assert!(msg(121, false).contains("about 3 minutes"));
    assert!(msg(3600, true).contains("about 60 minutes"));
}

#[test]
fn message_says_about_a_minute_for_one_minute_or_less() {
    for s in [0, 1, 30, 60] {
        let m = msg(s, false);
        assert!(m.contains("about a minute"), "{s}: {m}");
        assert!(!m.contains("1 minutes"));
    }
}

#[test]
fn message_for_a_time_already_past_is_a_minute() {
    let now = at(1_000_000);
    let m = rate_limit_message(now - Duration::from_secs(500), now, true);
    assert!(m.contains("about a minute"), "{m}");
}

#[test]
fn signed_out_message_suggests_signing_in_and_signed_in_does_not() {
    let out = msg(300, false);
    assert!(out.contains("Sign in with GitHub") && out.contains("Settings"), "{out}");
    let signed = msg(300, true);
    assert!(!signed.to_lowercase().contains("sign in"), "{signed}");
    assert!(signed.contains("about 5 minutes"));
}

// ---- raw success path (test key) ----

mod signed {
    use super::*;
    use base64::Engine as _;
    use ed25519_dalek::{Signer, SigningKey};
    use suite_core::CatalogKey;

    const DOC: &[u8] = br##"{"schema":3,"apps":[{"repo":"o/demo","color":"#112233"}]}"##;

    fn sk(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }
    fn key(seed: u8) -> CatalogKey {
        CatalogKey::from_bytes(&sk(seed).verifying_key().to_bytes()).unwrap()
    }
    fn sign(seed: u8, b: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(sk(seed).sign(b).to_bytes())
    }

    #[test]
    fn verified_raw_catalog_is_used_with_no_api_request_and_cached() {
        let server = Server::start();
        let (raw_c, raw_s, _, _) = catalog_paths();
        server.route(raw_c, Reply::ok(DOC));
        server.route(raw_s, Reply::ok(sign(1, DOC)));
        let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
        let dir = TempDir::new("rawok");
        let loaded = catalog::load_with_key(&client, "o/launcher", "main", dir.path(), &key(1));
        assert_eq!(loaded.source, Source::Network);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.catalog.apps[0].id, "demo");
        assert!(server.requests().iter().all(|r| !r.path.starts_with("/repos/")), "{:?}", server.requests());
        assert!(catalog::load_cache(dir.path(), &key(1)).is_some(), "cache must be written");
    }

    #[test]
    fn raw_signed_by_another_key_falls_back_to_the_api() {
        let server = Server::start();
        let (raw_c, raw_s, api_c, api_s) = catalog_paths();
        server.route(raw_c, Reply::ok(DOC));
        server.route(raw_s, Reply::ok(sign(9, DOC)));
        server.route(api_c, Reply::ok(DOC));
        server.route(api_s, Reply::ok(sign(1, DOC)));
        let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
        let dir = TempDir::new("rawfb");
        let loaded = catalog::load_with_key(&client, "o/launcher", "main", dir.path(), &key(1));
        assert_eq!(loaded.source, Source::Network);
        assert_eq!(server.requests_to(api_c).len(), 1);
        assert_eq!(server.requests_to(api_s).len(), 1);
    }

    #[test]
    fn raw_only_catalog_without_raw_sig_falls_back_to_the_api() {
        let server = Server::start();
        let (raw_c, _, api_c, api_s) = catalog_paths();
        server.route(raw_c, Reply::ok(DOC));
        server.route(api_c, Reply::ok(DOC));
        server.route(api_s, Reply::ok(sign(1, DOC)));
        let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
        let dir = TempDir::new("rawnosig");
        let loaded = catalog::load_with_key(&client, "o/launcher", "main", dir.path(), &key(1));
        assert_eq!(loaded.source, Source::Network);
        assert_eq!(server.requests_to(api_c).len(), 1);
    }

    #[test]
    fn verified_raw_catalog_is_used_even_while_the_api_is_limited() {
        let server = Server::start();
        let (raw_c, raw_s, _, _) = catalog_paths();
        server.route(raw_c, Reply::ok(DOC));
        server.route(raw_s, Reply::ok(sign(1, DOC)));
        server.route(RELEASES, limited_reply());
        let client = Client::with_base(&server.base(), None).with_raw_base(&server.base());
        client.releases("o/app").unwrap_err();
        let dir = TempDir::new("rawlim");
        let loaded = catalog::load_with_key(&client, "o/launcher", "main", dir.path(), &key(1));
        assert_eq!(loaded.source, Source::Network);
    }
}

// ---- record_launcher_check ----

#[test]
fn record_no_update_writes_a_stamp_and_creates_the_dir() {
    let dir = TempDir::new("rec");
    let cache = dir.join("deep/cache");
    let now = at(5_000_000);
    suite_native::backend::record_launcher_check(&cache, false, now);
    assert!(launcher_checked_recently(&cache, now + Duration::from_secs(60)));
    assert!(!launcher_checked_recently(&cache, now + LAUNCHER_CHECK_EVERY));
}

#[test]
fn record_update_found_deletes_the_stamp() {
    let dir = TempDir::new("rec");
    let now = at(5_000_000);
    suite_native::backend::record_launcher_check(dir.path(), false, now);
    assert!(launcher_checked_recently(dir.path(), now));
    suite_native::backend::record_launcher_check(dir.path(), true, now);
    assert!(!launcher_checked_recently(dir.path(), now));
    assert!(!dir.join("launcher-check").exists());
}

#[test]
fn record_update_found_without_a_stamp_is_harmless() {
    let dir = TempDir::new("rec");
    suite_native::backend::record_launcher_check(&dir.join("nope"), true, at(5_000_000));
    assert!(!dir.join("nope").exists());
}

#[test]
fn record_overwrites_an_older_stamp() {
    let dir = TempDir::new("rec");
    suite_native::backend::record_launcher_check(dir.path(), false, at(1_000_000));
    suite_native::backend::record_launcher_check(dir.path(), false, at(9_000_000));
    assert!(launcher_checked_recently(dir.path(), at(9_000_100)));
}

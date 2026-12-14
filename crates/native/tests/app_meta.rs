//! `app_meta`: the manifest, icon and About cache, against the local fake GitHub.

mod common;

use std::path::{Path, PathBuf};

use common::{Reply, Server, TempDir, release};
use suite_core::{AppEntry, Repo, Rgb};
use suite_native::app_meta::{self, MAX_ICON_BYTES, headline_tag};
use suite_native::github::{Client, Release};

fn base_entry() -> AppEntry {
    AppEntry::from_repo(Repo { owner: "o".into(), name: "app".into() }, Rgb([1, 2, 3])).unwrap()
}

fn rel(tag: &str) -> Release {
    release(tag, &[])
}

fn dead_client() -> Client {
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    Client::with_base(&format!("http://127.0.0.1:{port}"), None)
}

fn manifest_path(tag: &str) -> String {
    format!("/repos/o/app/contents/launcher-entry.json?ref={tag}")
}

const HEAD_MANIFEST: &str = "/repos/o/app/contents/launcher-entry.json";
const ABOUT: &str = "/repos/o/app";
const ABOUT_JSON: &str = r#"{"description":"From About","homepage":"https://about.example"}"#;
const ICON: &str = "/repos/o/app/contents/art/icon.png?ref=v1.0.0";
const FULL: &str = r#"{"tagline":"t","website":"https://w.example"}"#;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest-of-image";

fn tag_dir(cache: &Path, tag: &str) -> PathBuf {
    cache.join("meta").join("o~app").join(tag)
}

fn icon_manifest(server: &Server) {
    server.route(
        &manifest_path("v1.0.0"),
        Reply::ok(r#"{"tagline":"t","website":"https://w.example","icon":"art/icon.png"}"#),
    );
}

// ================= headline_tag =================

#[test]
fn headline_is_newest_stable_semver() {
    assert_eq!(headline_tag(&[rel("v1.0.0"), rel("v1.2.0"), rel("v1.1.0")]), Some("v1.2.0"));
}

#[test]
fn headline_prefers_stable_over_a_newer_prerelease() {
    assert_eq!(headline_tag(&[rel("v2.0.0-beta.1"), rel("v1.0.0")]), Some("v1.0.0"));
}

#[test]
fn headline_falls_back_to_newest_prerelease() {
    assert_eq!(
        headline_tag(&[rel("v1.0.0-alpha"), rel("v1.0.0-beta.2"), rel("v1.0.0-beta.10")]),
        Some("v1.0.0-beta.10")
    );
}

#[test]
fn headline_treats_the_github_prerelease_flag_as_prerelease() {
    let mut flagged = rel("v3.0.0");
    flagged.prerelease = true;
    assert_eq!(headline_tag(&[flagged.clone(), rel("v1.0.0")]), Some("v1.0.0"));
    assert_eq!(headline_tag(&[flagged]), Some("v3.0.0"));
}

#[test]
fn headline_ignores_drafts_and_non_semver_tags() {
    let mut draft = rel("v9.0.0");
    draft.draft = true;
    assert_eq!(headline_tag(&[draft, rel("latest"), rel("v1.2"), rel("nightly"), rel("v1.0.0")]), Some("v1.0.0"));
}

#[test]
fn headline_is_none_without_usable_releases() {
    assert_eq!(headline_tag(&[]), None);
    let mut draft = rel("v1.0.0");
    draft.draft = true;
    assert_eq!(headline_tag(&[draft, rel("latest")]), None);
}

// ================= manifest =================

#[test]
fn manifest_is_fetched_once_per_tag_then_served_from_disk() {
    let server = Server::start();
    server
        .route(&manifest_path("v1.0.0"), Reply::ok(r#"{"name":"Pretty","tagline":"T","website":"https://w.example"}"#));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let releases = [rel("v1.0.0")];

    let first = app_meta::resolve(&client, dir.path(), &base_entry(), &releases);
    assert_eq!(first.app.name, "Pretty");
    assert_eq!(server.requests_to(&manifest_path("v1.0.0")).len(), 1);
    assert!(tag_dir(dir.path(), "v1.0.0").join("manifest.json").is_file());

    let before = server.requests().len();
    let second = app_meta::resolve(&client, dir.path(), &base_entry(), &releases);
    assert_eq!(second.app.name, "Pretty");
    assert_eq!(server.requests().len(), before, "second resolve must make no request");
}

#[test]
fn a_new_tag_fetches_its_own_manifest() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok(r#"{"name":"One","tagline":"t","website":"https://w.example"}"#));
    server.route(&manifest_path("v1.1.0"), Reply::ok(r#"{"name":"Two","tagline":"t","website":"https://w.example"}"#));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    assert_eq!(app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]).app.name, "One");
    assert_eq!(app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0"), rel("v1.1.0")]).app.name, "Two");
    assert_eq!(server.requests_to(&manifest_path("v1.1.0")).len(), 1);
}

#[test]
fn a_404_manifest_leaves_a_none_marker_and_is_not_asked_again() {
    let server = Server::start();
    server.route(ABOUT, Reply::ok(ABOUT_JSON));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let releases = [rel("v1.0.0")];
    let first = app_meta::resolve(&client, dir.path(), &base_entry(), &releases);
    assert_eq!(first.app.name, "app");
    assert!(tag_dir(dir.path(), "v1.0.0").join("manifest.none").is_file());
    assert!(!tag_dir(dir.path(), "v1.0.0").join("manifest.json").exists());
    let second = app_meta::resolve(&client, dir.path(), &base_entry(), &releases);
    assert_eq!(second.app.name, "app");
    assert_eq!(server.requests_to(&manifest_path("v1.0.0")).len(), 1);
}

#[test]
fn an_unreadable_manifest_keeps_the_base_entry_and_warns() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok("not json"));
    server.route(ABOUT, Reply::ok(ABOUT_JSON));
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.name, "app");
    assert!(!r.warnings.is_empty());
}

#[test]
fn manifest_field_warnings_are_passed_on() {
    let server = Server::start();
    server.route(
        &manifest_path("v1.0.0"),
        Reply::ok(r#"{"name":"N","tagline":"t","website":"https://w.example","exe":"../x.exe"}"#),
    );
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.exe, None);
    assert!(!r.warnings.is_empty());
}

#[test]
fn network_error_falls_back_to_the_cache_and_warns() {
    let server = Server::start();
    server.route(
        &manifest_path("v1.0.0"),
        Reply::ok(r#"{"name":"Cached Name","tagline":"t","website":"https://w.example","icon":"i.png"}"#),
    );
    server.route("/repos/o/app/contents/i.png?ref=v1.0.0", Reply::ok(PNG));
    let dir = TempDir::new("meta");
    let first =
        app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert!(first.icon.is_some());

    // A newer tag that was never cached: its manifest fetch fails with a network error.
    let r = app_meta::resolve(&dead_client(), dir.path(), &base_entry(), &[rel("v1.0.0"), rel("v1.1.0")]);
    assert_eq!(r.app.name, "Cached Name");
    assert!(r.icon.is_some());
    assert!(!r.warnings.is_empty());
}

#[test]
fn network_error_with_nothing_cached_gives_the_base_entry_and_no_marker() {
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&dead_client(), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.name, "app");
    assert!(r.icon.is_none());
    assert!(!tag_dir(dir.path(), "v1.0.0").join("manifest.none").exists(), "a network error is not a 404");
}

#[test]
fn http_500_is_not_remembered_as_missing() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::status(500));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert!(!tag_dir(dir.path(), "v1.0.0").join("manifest.none").exists());
    server
        .route(&manifest_path("v1.0.0"), Reply::ok(r#"{"name":"Later","tagline":"t","website":"https://w.example"}"#));
    assert_eq!(app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]).app.name, "Later");
}

#[test]
fn without_a_release_the_head_manifest_is_refetched_each_time() {
    let server = Server::start();
    server.route(HEAD_MANIFEST, Reply::ok(r#"{"name":"Head 1","tagline":"t","website":"https://w.example"}"#));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    assert_eq!(app_meta::resolve(&client, dir.path(), &base_entry(), &[]).app.name, "Head 1");
    server.route(HEAD_MANIFEST, Reply::ok(r#"{"name":"Head 2","tagline":"t","website":"https://w.example"}"#));
    assert_eq!(app_meta::resolve(&client, dir.path(), &base_entry(), &[]).app.name, "Head 2");
    assert_eq!(server.requests_to(HEAD_MANIFEST).len(), 2);
    assert!(tag_dir(dir.path(), "_head").join("manifest.json").is_file());
}

#[test]
fn head_manifest_turning_404_clears_the_stale_copy() {
    let server = Server::start();
    server.route(HEAD_MANIFEST, Reply::ok(r#"{"name":"Head","tagline":"t","website":"https://w.example"}"#));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    server.route(HEAD_MANIFEST, Reply::status(404));
    assert_eq!(app_meta::resolve(&client, dir.path(), &base_entry(), &[]).app.name, "app");
    assert!(!tag_dir(dir.path(), "_head").join("manifest.json").exists());
}

// ================= icon =================

#[test]
fn icon_is_fetched_once_and_then_read_from_disk() {
    let server = Server::start();
    icon_manifest(&server);
    server.route(ICON, Reply::ok(PNG));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let first = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(first.icon.as_deref(), Some(PNG));
    let before = server.requests().len();
    let second = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(second.icon.as_deref(), Some(PNG));
    assert_eq!(server.requests().len(), before);
}

#[test]
fn a_non_png_icon_is_rejected_and_remembered() {
    let server = Server::start();
    icon_manifest(&server);
    server.route(ICON, Reply::ok("<html>not a png</html>"));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert!(r.icon.is_none());
    assert!(r.warnings.iter().any(|w| w.contains("PNG")), "{:?}", r.warnings);
    assert!(!tag_dir(dir.path(), "v1.0.0").join("icon.png").exists());
    assert!(tag_dir(dir.path(), "v1.0.0").join("icon.none").is_file());
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(server.requests_to(ICON).len(), 1);
}

#[test]
fn a_missing_icon_is_remembered_as_none() {
    let server = Server::start();
    icon_manifest(&server);
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert!(r.icon.is_none());
    assert!(tag_dir(dir.path(), "v1.0.0").join("icon.none").is_file());
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(server.requests_to(ICON).len(), 1);
}

#[test]
fn an_icon_at_the_size_limit_is_kept_and_one_byte_over_is_rejected() {
    let mut at_limit = PNG.to_vec();
    at_limit.resize(MAX_ICON_BYTES, 0);
    let mut over = at_limit.clone();
    over.push(0);
    for (body, expect) in [(at_limit, true), (over, false)] {
        let server = Server::start();
        icon_manifest(&server);
        server.route(ICON, Reply::ok(body));
        let dir = TempDir::new("meta");
        let r =
            app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
        assert_eq!(r.icon.is_some(), expect);
    }
}

#[test]
fn the_full_png_signature_is_required() {
    let server = Server::start();
    icon_manifest(&server);
    server.route(ICON, Reply::ok(b"\x89PNG-but-not-quite".to_vec()));
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert!(r.icon.is_none());
}

#[test]
fn a_manifest_without_an_icon_requests_no_icon() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok(FULL));
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert!(r.icon.is_none());
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn the_head_icon_is_refetched_each_time() {
    let server = Server::start();
    server.route(HEAD_MANIFEST, Reply::ok(r#"{"tagline":"t","website":"https://w.example","icon":"i.png"}"#));
    server.route("/repos/o/app/contents/i.png", Reply::ok(PNG));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[]);
    assert_eq!(server.requests_to("/repos/o/app/contents/i.png").len(), 2);
}

// ================= About =================

#[test]
fn about_is_not_requested_when_the_manifest_has_tagline_and_website() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok(FULL));
    server.route(ABOUT, Reply::ok(ABOUT_JSON));
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.tagline, "t");
    assert!(server.requests_to(ABOUT).is_empty());
}

#[test]
fn about_fills_a_missing_tagline_and_website() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok(r#"{"name":"N"}"#));
    server.route(ABOUT, Reply::ok(ABOUT_JSON));
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.tagline, "From About");
    assert_eq!(r.app.website.as_deref(), Some("https://about.example"));
    assert!(dir.path().join("meta/o~app/about.json").is_file());
}

#[test]
fn about_is_requested_when_only_one_of_tagline_or_website_is_missing() {
    for manifest in [r#"{"tagline":"t"}"#, r#"{"website":"https://w.example"}"#] {
        let server = Server::start();
        server.route(&manifest_path("v1.0.0"), Reply::ok(manifest));
        server.route(ABOUT, Reply::ok(ABOUT_JSON));
        let dir = TempDir::new("meta");
        let r =
            app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
        assert_eq!(server.requests_to(ABOUT).len(), 1, "{manifest}");
        // The manifest's own value is never overridden.
        if manifest.contains("tagline") {
            assert_eq!(r.app.tagline, "t");
            assert_eq!(r.app.website.as_deref(), Some("https://about.example"));
        } else {
            assert_eq!(r.app.website.as_deref(), Some("https://w.example"));
            assert_eq!(r.app.tagline, "From About");
        }
    }
}

#[test]
fn about_failure_uses_the_last_cached_about() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok(r#"{"name":"N"}"#));
    server.route(ABOUT, Reply::ok(ABOUT_JSON));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    server.route(ABOUT, Reply::status(500));
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.tagline, "From About");
}

#[test]
fn about_failure_with_nothing_cached_leaves_the_tagline_empty() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok(r#"{"name":"N"}"#));
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.tagline, "");
    assert_eq!(r.app.name, "N");
}

#[test]
fn an_insecure_about_homepage_is_ignored() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok("{}"));
    server.route(ABOUT, Reply::ok(r#"{"description":"A fine tool","homepage":"http://insecure.example"}"#));
    let dir = TempDir::new("meta");
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(r.app.website, None);
    assert_eq!(r.app.tagline, "A fine tool");
}

// ================= cached() =================

#[test]
fn cached_without_any_cache_is_the_base_entry() {
    let dir = TempDir::new("meta");
    let r = app_meta::cached(dir.path(), &base_entry());
    assert_eq!(r.app.name, "app");
    assert_eq!(r.app.tagline, "");
    assert!(r.icon.is_none() && r.warnings.is_empty());
}

#[test]
fn cached_returns_what_resolve_stored_without_the_network() {
    let server = Server::start();
    server.route(&manifest_path("v1.0.0"), Reply::ok(r#"{"name":"Stored","icon":"art/icon.png"}"#));
    server.route(ICON, Reply::ok(PNG));
    server.route(ABOUT, Reply::ok(ABOUT_JSON));
    let dir = TempDir::new("meta");
    let live = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    let before = server.requests().len();
    let offline = app_meta::cached(dir.path(), &base_entry());
    assert_eq!(server.requests().len(), before);
    assert_eq!(offline.app.name, "Stored");
    assert_eq!(offline.app.tagline, live.app.tagline);
    assert_eq!(offline.app.website, live.app.website);
    assert_eq!(offline.icon.as_deref(), Some(PNG));
}

#[test]
fn cached_ignores_a_corrupt_icon_file() {
    let server = Server::start();
    server.route(
        &manifest_path("v1.0.0"),
        Reply::ok(r#"{"name":"S","tagline":"t","website":"https://w.example","icon":"art/icon.png"}"#),
    );
    server.route(ICON, Reply::ok(PNG));
    let dir = TempDir::new("meta");
    let _ = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base_entry(), &[rel("v1.0.0")]);
    std::fs::write(tag_dir(dir.path(), "v1.0.0").join("icon.png"), b"garbage").unwrap();
    assert!(app_meta::cached(dir.path(), &base_entry()).icon.is_none());
}

#[test]
fn the_cache_folder_is_the_lowercased_owner_tilde_repo() {
    let server = Server::start();
    server.route("/repos/Own/App/contents/launcher-entry.json?ref=v1.0.0", Reply::ok(FULL));
    let dir = TempDir::new("meta");
    let base = AppEntry::from_repo(Repo { owner: "Own".into(), name: "App".into() }, Rgb([0, 0, 0])).unwrap();
    let _ = app_meta::resolve(&Client::with_base(&server.base(), None), dir.path(), &base, &[rel("v1.0.0")]);
    assert!(dir.path().join("meta/own~app/v1.0.0/manifest.json").is_file());
}

// ================= tag keys and `current` =================

#[test]
fn a_tag_with_odd_characters_stays_inside_the_cache_folder() {
    // Build metadata is where a SemVer tag can carry characters that aren't safe in a folder name.
    let server = Server::start();
    server.route("/repos/o/app/contents/launcher-entry.json?ref=v1.0.0%2Bmeta", Reply::ok(r#"{"name":"Meta"}"#));
    let outer = TempDir::new("meta-outer");
    let cache = outer.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let r = app_meta::resolve(&Client::with_base(&server.base(), None), &cache, &base_entry(), &[rel("v1.0.0+meta")]);
    assert_eq!(r.app.name, "Meta");
    let entries: Vec<_> = std::fs::read_dir(outer.path()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(entries.len(), 1, "nothing may be written next to the cache dir: {entries:?}");
    assert!(cache.join("meta/o~app/v1.0.0_meta/manifest.json").is_file());
}

#[test]
fn a_tampered_current_file_cannot_point_outside_the_repo_folder() {
    let outer = TempDir::new("meta-outer");
    let repo_dir = outer.join("meta/o~app");
    std::fs::create_dir_all(&repo_dir).unwrap();
    // A manifest planted where a "../evil" key would lead.
    std::fs::create_dir_all(outer.join("meta/evil")).unwrap();
    std::fs::write(outer.join("meta/evil/manifest.json"), r#"{"name":"Planted"}"#).unwrap();
    for key in ["../evil", "..", ".", "a/b", "..\\evil", ".hidden", "", "   "] {
        std::fs::write(repo_dir.join("current"), key).unwrap();
        assert_eq!(app_meta::cached(outer.path(), &base_entry()).app.name, "app", "key {key:?}");
    }
}

#[test]
fn a_safe_current_key_is_honoured() {
    let outer = TempDir::new("meta-outer");
    let repo_dir = outer.join("meta/o~app");
    std::fs::create_dir_all(repo_dir.join("v1.0.0")).unwrap();
    std::fs::write(repo_dir.join("current"), "v1.0.0\n").unwrap();
    std::fs::write(repo_dir.join("v1.0.0/manifest.json"), r#"{"name":"Ok"}"#).unwrap();
    assert_eq!(app_meta::cached(outer.path(), &base_entry()).app.name, "Ok");
}

// ================= icon fallbacks (R-65, R-66) =================

const ICON_V11: &str = "/repos/o/app/contents/art/icon.png?ref=v1.1.0";

fn serve_two_tags(server: &Server) {
    icon_manifest(server);
    server.route(
        &manifest_path("v1.1.0"),
        Reply::ok(r#"{"tagline":"t","website":"https://w.example","icon":"art/icon.png"}"#),
    );
}

#[test]
fn a_failed_icon_fetch_on_a_new_tag_keeps_the_previous_tags_icon() {
    for failure in [403u16, 500] {
        let server = Server::start();
        serve_two_tags(&server);
        server.route(ICON, Reply::ok(PNG));
        let dir = TempDir::new("meta");
        let client = Client::with_base(&server.base(), None);
        assert!(app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]).icon.is_some());

        server.route(ICON_V11, Reply::status(failure));
        let r = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0"), rel("v1.1.0")]);
        assert_eq!(r.icon.as_deref(), Some(PNG), "status {failure}");
        assert!(!tag_dir(dir.path(), "v1.1.0").join("icon.none").exists(), "a transient error is not remembered");
    }
}

#[test]
fn a_failed_icon_fetch_with_no_previous_icon_gives_none_and_is_retried() {
    let server = Server::start();
    icon_manifest(&server);
    server.route(ICON, Reply::status(500));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    assert!(app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]).icon.is_none());
    server.route(ICON, Reply::ok(PNG));
    assert!(app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]).icon.is_some());
}

#[test]
fn an_icon_fetch_failure_prefers_the_new_tags_own_cached_icon() {
    let server = Server::start();
    serve_two_tags(&server);
    server.route(ICON, Reply::ok(PNG));
    let newer: Vec<u8> = [PNG, b"-newer"].concat();
    server.route(ICON_V11, Reply::ok(newer.clone()));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let both = [rel("v1.0.0"), rel("v1.1.0")];
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    // Plant v1.1.0's icon without its marker so resolve still goes to the network, which fails.
    std::fs::create_dir_all(tag_dir(dir.path(), "v1.1.0")).unwrap();
    std::fs::write(tag_dir(dir.path(), "v1.1.0").join("icon.png"), &newer).unwrap();
    server.route(ICON_V11, Reply::status(500));
    let r = app_meta::resolve(&client, dir.path(), &base_entry(), &both);
    assert_eq!(r.icon.as_deref(), Some(&newer[..]));
}

#[test]
fn a_too_large_icon_is_remembered_and_not_fetched_again() {
    let server = Server::start();
    icon_manifest(&server);
    let mut huge = PNG.to_vec();
    huge.resize(8 * 1024 * 1024 + 1, 0);
    server.route(ICON, Reply::ok(huge));
    let dir = TempDir::new("meta");
    let client = Client::with_base(&server.base(), None);
    let first = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert!(first.icon.is_none());
    assert!(!first.warnings.is_empty());
    assert!(tag_dir(dir.path(), "v1.0.0").join("icon.none").is_file());
    let _ = app_meta::resolve(&client, dir.path(), &base_entry(), &[rel("v1.0.0")]);
    assert_eq!(server.requests_to(ICON).len(), 1);
}

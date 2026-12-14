//! Schema 2 pieces that need no manifest cache: `summarize` with the picked asset, `find_exe`,
//! `launch::exe_path`, and the GitHub calls added for the manifest and About.

mod common;

use std::path::Path;

use common::{Reply, Server, TempDir, app, release};
use semver::Version;
use suite_core::{AppEntry, AssetIssue, Repo, Rgb};
use suite_native::Paths;
use suite_native::backend::summarize;
use suite_native::github::{Asset, Client, FetchError, Release, encode_component};
use suite_native::install::{InstallError, find_exe};

const SUMS: &str = "SHA256SUMS.txt";

fn base_entry() -> AppEntry {
    AppEntry::from_repo(Repo { owner: "o".into(), name: "app".into() }, Rgb([1, 2, 3])).unwrap()
}

fn with_assets(tag: &str, assets: &[(&str, u64)]) -> Release {
    let mut r = release(tag, &[]);
    r.assets = assets
        .iter()
        .enumerate()
        .map(|(i, (n, s))| Asset { id: i as u64 + 1, name: (*n).to_owned(), size: *s })
        .collect();
    r
}

// ================= summarize =================

#[test]
fn summarize_picks_asset_and_reports_its_size() {
    let r = with_assets("v1.0.0", &[("app-1.0.0-win-x64.zip", 1234), (SUMS, 99), ("other.zip", 5)]);
    let got = summarize(&base_entry(), &[r]);
    assert_eq!(got.len(), 1);
    assert!(got[0].installable);
    assert_eq!(got[0].asset.as_deref(), Some("app-1.0.0-win-x64.zip"));
    assert_eq!(got[0].size, 1234);
    assert_eq!(got[0].issue, None);
}

#[test]
fn summarize_without_sums_is_not_installable_but_keeps_asset_and_size() {
    let r = with_assets("v1.0.0", &[("app-win-x64.zip", 77)]);
    let got = summarize(&base_entry(), &[r]);
    assert!(!got[0].installable);
    assert_eq!(got[0].asset.as_deref(), Some("app-win-x64.zip"));
    assert_eq!(got[0].size, 77);
    assert_eq!(got[0].issue.as_deref(), Some("no SHA256SUMS.txt in this release"));
}

#[test]
fn summarize_no_windows_package_has_issue_and_no_asset() {
    let r = with_assets("v1.0.0", &[("app-linux.tar.gz", 5), (SUMS, 1)]);
    let got = summarize(&base_entry(), &[r]);
    assert!(!got[0].installable);
    assert_eq!(got[0].asset, None);
    assert_eq!(got[0].size, 0);
    assert_eq!(got[0].issue.as_deref(), Some(AssetIssue::NoWindowsPackage.to_string().as_str()));
}

#[test]
fn summarize_ambiguous_packages_issue_lists_them() {
    let r = with_assets("v1.0.0", &[("a-win-x64.zip", 1), ("b-win-x64.zip", 2), (SUMS, 1)]);
    let got = summarize(&base_entry(), &[r]);
    assert!(!got[0].installable);
    assert_eq!(got[0].asset, None);
    let issue = got[0].issue.as_deref().unwrap();
    assert!(
        issue.contains("a-win-x64.zip") && issue.contains("b-win-x64.zip") && issue.contains("asset_pattern"),
        "{issue}"
    );
}

#[test]
fn summarize_pattern_missing_issue_names_the_file() {
    let mut a = base_entry();
    a.asset_pattern = Some("{id}-{version}.zip".into());
    let r = with_assets("v2.0.0", &[("something-win-x64.zip", 1), (SUMS, 1)]);
    let got = summarize(&a, &[r]);
    assert_eq!(got[0].issue.as_deref(), Some("no `app-2.0.0.zip` in this release"));
    assert_eq!(got[0].asset, None);
}

#[test]
fn summarize_pattern_picks_the_named_asset_and_its_size() {
    let mut a = base_entry();
    a.asset_pattern = Some("{id}-{version}.zip".into());
    let r = with_assets("v2.0.0", &[("app-2.0.0-win-x64.zip", 1), ("app-2.0.0.zip", 4096), (SUMS, 1)]);
    let got = summarize(&a, &[r]);
    assert!(got[0].installable);
    assert_eq!(got[0].asset.as_deref(), Some("app-2.0.0.zip"));
    assert_eq!(got[0].size, 4096);
}

#[test]
fn summarize_package_problem_wins_over_missing_sums() {
    let r = with_assets("v1.0.0", &[("x.txt", 1)]);
    let got = summarize(&base_entry(), &[r]);
    assert_eq!(got[0].issue.as_deref(), Some(AssetIssue::NoWindowsPackage.to_string().as_str()));
}

// ================= find_exe =================

fn touch(dir: &Path, rel: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"x").unwrap();
}

fn with_exe(exe: Option<&str>) -> AppEntry {
    let mut a = base_entry();
    a.exe = exe.map(str::to_owned);
    a
}

#[test]
fn find_exe_uses_the_named_exe_when_present() {
    let d = TempDir::new("exe");
    touch(d.path(), "bin/real.exe");
    touch(d.path(), "other.exe");
    assert_eq!(find_exe(d.path(), &with_exe(Some("bin/real.exe"))).unwrap(), d.join("bin/real.exe"));
}

#[test]
fn find_exe_named_exe_wins_over_many_root_exes() {
    let d = TempDir::new("exe");
    touch(d.path(), "a.exe");
    touch(d.path(), "b.exe");
    assert_eq!(find_exe(d.path(), &with_exe(Some("b.exe"))).unwrap(), d.join("b.exe"));
}

#[test]
fn find_exe_single_root_exe_when_none_named() {
    let d = TempDir::new("exe");
    touch(d.path(), "Tool.exe");
    touch(d.path(), "readme.txt");
    touch(d.path(), "sub/nested.exe");
    assert_eq!(find_exe(d.path(), &with_exe(None)).unwrap(), d.join("Tool.exe"));
}

#[test]
fn find_exe_root_extension_is_case_insensitive() {
    let d = TempDir::new("exe");
    touch(d.path(), "Tool.EXE");
    assert_eq!(find_exe(d.path(), &with_exe(None)).unwrap(), d.join("Tool.EXE"));
}

#[test]
fn find_exe_none_named_and_no_exe_is_noexe() {
    let d = TempDir::new("exe");
    touch(d.path(), "readme.txt");
    touch(d.path(), "sub/nested.exe");
    assert!(matches!(find_exe(d.path(), &with_exe(None)), Err(InstallError::NoExe(_))));
}

#[test]
fn find_exe_none_named_and_several_is_noexe_and_mentions_count() {
    let d = TempDir::new("exe");
    touch(d.path(), "a.exe");
    touch(d.path(), "b.exe");
    match find_exe(d.path(), &with_exe(None)) {
        Err(InstallError::NoExe(why)) => assert!(why.contains("2 .exe files"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn find_exe_named_missing_with_empty_root_is_missing_exe() {
    let d = TempDir::new("exe");
    touch(d.path(), "readme.txt");
    assert!(
        matches!(find_exe(d.path(), &with_exe(Some("gone.exe"))), Err(InstallError::MissingExe(n)) if n == "gone.exe")
    );
}

#[test]
fn find_exe_named_missing_with_several_root_exes_is_missing_exe() {
    let d = TempDir::new("exe");
    touch(d.path(), "a.exe");
    touch(d.path(), "b.exe");
    assert!(matches!(find_exe(d.path(), &with_exe(Some("gone.exe"))), Err(InstallError::MissingExe(_))));
}

#[test]
fn find_exe_named_missing_falls_back_to_the_single_root_exe() {
    let d = TempDir::new("exe");
    touch(d.path(), "only.exe");
    assert_eq!(find_exe(d.path(), &with_exe(Some("old-name.exe"))).unwrap(), d.join("only.exe"));
}

#[test]
fn find_exe_named_directory_is_not_an_exe() {
    let d = TempDir::new("exe");
    std::fs::create_dir_all(d.join("dir.exe")).unwrap();
    assert!(matches!(find_exe(d.path(), &with_exe(Some("dir.exe"))), Err(InstallError::MissingExe(_))));
}

#[test]
fn find_exe_directory_named_like_exe_at_root_is_ignored() {
    let d = TempDir::new("exe");
    std::fs::create_dir_all(d.join("fake.exe")).unwrap();
    touch(d.path(), "real.exe");
    assert_eq!(find_exe(d.path(), &with_exe(None)).unwrap(), d.join("real.exe"));
}

#[test]
fn find_exe_missing_directory_is_an_io_error() {
    let d = TempDir::new("exe");
    assert!(matches!(find_exe(&d.join("nope"), &with_exe(None)), Err(InstallError::Io(_))));
}

#[test]
fn launch_exe_path_resolves_through_find_exe() {
    let d = TempDir::new("launch");
    let paths = Paths::at(d.path());
    let a = app("demo", "demo.exe");
    let ver = Version::parse("1.0.0").unwrap();
    let err = suite_native::launch::exe_path(&paths, &a, &ver).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    let dir = paths.version_dir("demo", &ver);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("whatever.exe"), b"x").unwrap();
    assert_eq!(suite_native::launch::exe_path(&paths, &a, &ver).unwrap(), dir.join("whatever.exe"));
}

// ================= GitHub client additions =================

#[test]
fn encode_component_keeps_unreserved_and_escapes_the_rest() {
    assert_eq!(encode_component("Az09-._~"), "Az09-._~");
    assert_eq!(encode_component("a b/c?d#e&f=g%"), "a%20b%2Fc%3Fd%23e%26f%3Dg%25");
    assert_eq!(encode_component("\u{e4}"), "%C3%A4");
    assert_eq!(encode_component(""), "");
    assert_eq!(encode_component("../x"), "..%2Fx");
}

#[test]
fn repo_file_at_encodes_each_path_segment_and_the_ref() {
    let server = Server::start();
    server.route("/repos/o/app/contents/dir%20x/%C3%A4.png?ref=feature%2Fx%20y", Reply::ok("data"));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(client.repo_file_at("o/app", "dir x/\u{e4}.png", Some("feature/x y")).unwrap(), b"data");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn repo_file_at_without_ref_has_no_query() {
    let server = Server::start();
    server.route("/repos/o/app/contents/launcher-entry.json", Reply::ok("{}"));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(client.repo_file_at("o/app", "launcher-entry.json", None).unwrap(), b"{}");
}

#[test]
fn repo_file_at_cannot_inject_a_query_through_the_ref() {
    let server = Server::start();
    let client = Client::with_base(&server.base(), None);
    let _ = client.repo_file_at("o/app", "f.json", Some("v1&x=1#../.."));
    assert_eq!(server.requests()[0].path, "/repos/o/app/contents/f.json?ref=v1%26x%3D1%23..%2F..");
}

#[test]
fn repo_file_at_sends_the_raw_accept_header() {
    let server = Server::start();
    server.route("/repos/o/app/contents/f.json", Reply::ok("x"));
    let _ = Client::with_base(&server.base(), None).repo_file_at("o/app", "f.json", None);
    assert_eq!(server.requests()[0].headers.get("accept").map(String::as_str), Some("application/vnd.github.raw"));
}

#[test]
fn redirect_statuses_on_api_gets_are_moved_and_not_followed() {
    for status in [301, 302, 307, 308] {
        let server = Server::start();
        server.route("/repos/o/app/releases?per_page=50", Reply::redirect(status, "/repos/o/renamed/releases"));
        server.route("/repos/o/renamed/releases", Reply::ok("[]"));
        let err = Client::with_base(&server.base(), None).releases("o/app").unwrap_err();
        assert_eq!(err, FetchError::Moved, "{status}");
        assert_eq!(server.requests().len(), 1, "the redirect must not be followed ({status})");
    }
}

#[test]
fn moved_applies_to_files_and_about_too() {
    let server = Server::start();
    server.route("/repos/o/app", Reply::redirect(301, "/repositories/1"));
    server.route("/repos/o/app/contents/f.json", Reply::redirect(302, "/x"));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(client.repo_about("o/app").unwrap_err(), FetchError::Moved);
    assert_eq!(client.repo_file_at("o/app", "f.json", None).unwrap_err(), FetchError::Moved);
}

#[test]
fn moved_message_tells_the_user_what_to_do() {
    assert!(FetchError::Moved.to_string().contains("renamed"));
}

#[test]
fn repo_about_reads_description_and_homepage() {
    let server = Server::start();
    server.route("/repos/o/app", Reply::ok(r#"{"description":"A tool","homepage":"https://h.example","id":5}"#));
    let about = Client::with_base(&server.base(), None).repo_about("o/app").unwrap();
    assert_eq!(about.description.as_deref(), Some("A tool"));
    assert_eq!(about.homepage.as_deref(), Some("https://h.example"));
}

#[test]
fn repo_about_nulls_and_missing_fields_are_none() {
    let server = Server::start();
    server.route("/repos/o/app", Reply::ok(r#"{"description":null}"#));
    let about = Client::with_base(&server.base(), None).repo_about("o/app").unwrap();
    assert_eq!((about.description, about.homepage), (None, None));
}

#[test]
fn repo_about_bad_json_is_a_bad_response_and_404_is_not_found() {
    let server = Server::start();
    server.route("/repos/o/app", Reply::ok("nope"));
    let client = Client::with_base(&server.base(), None);
    assert!(matches!(client.repo_about("o/app"), Err(FetchError::BadResponse(_))));
    assert_eq!(client.repo_about("o/other").unwrap_err(), FetchError::NotFound);
}

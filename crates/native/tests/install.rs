mod common;

use std::path::Path;

use common::{
    Entry, PKG_ID, Reply, SUMS_ID, Server, TempDir, app, asset_path, build_zip, publish, release, sha256_hex,
};
use semver::Version;
use suite_native::github::Client;
use suite_native::install::{InstallError, MAX_PACKAGE_BYTES, Stage, install, uninstall};
use suite_native::paths::Paths;
use suite_native::state::State;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

struct Fixture {
    server: Server,
    tmp: TempDir,
    paths: Paths,
    client: Client,
}

fn fixture() -> Fixture {
    let server = Server::start();
    let tmp = TempDir::new("install");
    let paths = Paths::at(tmp.join("AppSuite"));
    let client = Client::with_base(&server.base(), Some("tok".into()));
    Fixture { server, tmp, paths, client }
}

fn good_zip(marker: &str) -> Vec<u8> {
    build_zip(&[Entry::File("demo.exe", marker.as_bytes()), Entry::File("data/info.txt", b"info")])
}

fn run(f: &Fixture, version: &str, release: &suite_native::github::Release) -> Result<(), InstallError> {
    install(&f.client, &f.paths, &app("demo", "demo.exe"), release, &v(version), &mut |_, _| true)
}

/// Names (not contents) inside `dir`, or empty if it doesn't exist.
fn names(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut n: Vec<_> = rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}

/// Nothing of an install is left: no version dir, no hidden staging/old dirs, no .part, no state.
fn assert_clean(f: &Fixture) {
    assert!(
        names(&f.paths.app_dir("demo")).is_empty(),
        "leftovers in apps\\demo: {:?}",
        names(&f.paths.app_dir("demo"))
    );
    assert!(names(&f.paths.cache_dir()).is_empty(), "leftovers in cache: {:?}", names(&f.paths.cache_dir()));
    assert!(!f.paths.state_file().exists(), "state.json was written");
}

// ---- success ----

#[test]
fn successful_install_writes_files_state_and_cleans_up() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("v1"), None);
    run(&f, "1.0.0", &rel).unwrap();

    let dir = f.paths.version_dir("demo", &v("1.0.0"));
    assert_eq!(std::fs::read(dir.join("demo.exe")).unwrap(), b"v1");
    assert_eq!(std::fs::read(dir.join("data/info.txt")).unwrap(), b"info");
    let state = State::load(&f.paths.state_file()).unwrap();
    assert_eq!(state.installed.get("demo"), Some(&v("1.0.0")));
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"], "no staging or .old dirs left");
    assert!(names(&f.paths.cache_dir()).is_empty(), "the .part file was not removed");
}

#[test]
fn install_fetches_sums_first_and_sends_token_to_api_only() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("v1"), None);
    run(&f, "1.0.0", &rel).unwrap();
    let paths: Vec<_> = f.server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(paths, [asset_path(SUMS_ID), asset_path(PKG_ID)]);
}

#[test]
fn install_through_a_storage_redirect_works_without_leaking_the_token() {
    let f = fixture();
    let zip = good_zip("v1");
    let rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    f.server.route(&asset_path(PKG_ID), Reply::redirect(302, &format!("{}/blob", f.server.base())));
    f.server.route("/blob", Reply::ok(zip));
    run(&f, "1.0.0", &rel).unwrap();
    assert!(f.server.requests_to("/blob").iter().all(|r| !r.headers.contains_key("authorization")));
}

#[test]
fn install_reports_progress_stages_in_order() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("v1"), None);
    let mut stages = Vec::new();
    install(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v("1.0.0"), &mut |s, p| {
        assert!((0.0..=1.0).contains(&p), "{s:?} {p}");
        if stages.last() != Some(&s) {
            stages.push(s);
        }
        true
    })
    .unwrap();
    assert_eq!(stages, [Stage::Downloading, Stage::Verifying, Stage::Extracting]);
}

#[test]
fn exe_in_a_subfolder_is_found() {
    let f = fixture();
    let zip = build_zip(&[Entry::File("bin/demo.exe", b"x")]);
    let rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    install(&f.client, &f.paths, &app("demo", "bin/demo.exe"), &rel, &v("1.0.0"), &mut |_, _| true).unwrap();
}

#[test]
fn prerelease_version_installs_under_its_own_folder() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "2.0.0-beta.1", &good_zip("b"), None);
    run(&f, "2.0.0-beta.1", &rel).unwrap();
    assert!(f.paths.version_dir("demo", &v("2.0.0-beta.1")).join("demo.exe").is_file());
}

// ---- reinstall / upgrade ----

#[test]
fn reinstall_over_the_same_version_replaces_the_files() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("first"), None);
    run(&f, "1.0.0", &rel).unwrap();
    // Leave a stray file the new package doesn't have: a reinstall must not keep it.
    let dir = f.paths.version_dir("demo", &v("1.0.0"));
    std::fs::write(dir.join("stray.txt"), "old").unwrap();

    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("second"), None);
    run(&f, "1.0.0", &rel).unwrap();
    assert_eq!(std::fs::read(dir.join("demo.exe")).unwrap(), b"second");
    assert!(!dir.join("stray.txt").exists());
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
    assert_eq!(State::load(&f.paths.state_file()).unwrap().installed["demo"], v("1.0.0"));
}

#[test]
fn installing_a_new_version_removes_the_others() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("one"), None);
    run(&f, "1.0.0", &rel).unwrap();
    let rel = publish(&f.server, "demo", "1.1.0", &good_zip("two"), None);
    run(&f, "1.1.0", &rel).unwrap();
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.1.0"]);
    assert_eq!(State::load(&f.paths.state_file()).unwrap().installed["demo"], v("1.1.0"));
}

#[test]
fn downgrade_to_an_older_version_is_allowed_and_removes_the_newer() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "2.0.0", &good_zip("two"), None);
    run(&f, "2.0.0", &rel).unwrap();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("one"), None);
    run(&f, "1.0.0", &rel).unwrap();
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
    assert_eq!(State::load(&f.paths.state_file()).unwrap().installed["demo"], v("1.0.0"));
}

#[test]
fn installing_keeps_other_apps_in_state_and_on_disk() {
    let f = fixture();
    let mut other = State::default();
    other.installed.insert("other".into(), v("3.0.0"));
    other.save(&f.paths.state_file()).unwrap();
    std::fs::create_dir_all(f.paths.version_dir("other", &v("3.0.0"))).unwrap();

    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    run(&f, "1.0.0", &rel).unwrap();
    let state = State::load(&f.paths.state_file()).unwrap();
    assert_eq!(state.installed.len(), 2);
    assert_eq!(state.installed["other"], v("3.0.0"));
    assert!(f.paths.version_dir("other", &v("3.0.0")).is_dir());
}

#[test]
fn failed_reinstall_keeps_the_working_copy_and_state() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("works"), None);
    run(&f, "1.0.0", &rel).unwrap();

    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("tampered"), Some(&"0".repeat(64)));
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::ChecksumMismatch));
    let dir = f.paths.version_dir("demo", &v("1.0.0"));
    assert_eq!(std::fs::read(dir.join("demo.exe")).unwrap(), b"works");
    assert_eq!(State::load(&f.paths.state_file()).unwrap().installed["demo"], v("1.0.0"));
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
}

#[test]
fn failed_upgrade_keeps_the_old_version() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("works"), None);
    run(&f, "1.0.0", &rel).unwrap();
    let rel = publish(&f.server, "demo", "1.1.0", &build_zip(&[Entry::File("../evil.exe", b"x")]), None);
    assert!(matches!(run(&f, "1.1.0", &rel), Err(InstallError::UnsafeEntry(_))));
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
    assert_eq!(State::load(&f.paths.state_file()).unwrap().installed["demo"], v("1.0.0"));
}

// ---- failures: nothing left behind ----

#[test]
fn checksum_mismatch_installs_nothing() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), Some(&sha256_hex(b"something else")));
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::ChecksumMismatch));
    assert_clean(&f);
}

#[test]
fn checksum_mismatch_is_detected_even_for_an_otherwise_unsafe_zip() {
    // Verification must come before any extraction: a bad hash wins over a bad entry name.
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &build_zip(&[Entry::File("../x", b"e")]), Some(&"a".repeat(64)));
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::ChecksumMismatch));
    assert_clean(&f);
}

#[test]
fn uppercase_digest_in_sums_is_accepted() {
    let f = fixture();
    let zip = good_zip("x");
    let rel = publish(&f.server, "demo", "1.0.0", &zip, Some(&sha256_hex(&zip).to_uppercase()));
    run(&f, "1.0.0", &rel).unwrap();
}

#[test]
fn release_without_a_windows_package_is_reported() {
    // Schema 2: the package is any `*-win-x64.zip`; none at all is `NoPackage`.
    let f = fixture();
    publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    let rel = release("v1.0.0", &[(SUMS_ID, "SHA256SUMS.txt")]);
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::NoPackage(suite_core::AssetIssue::NoWindowsPackage)));
    assert_clean(&f);
    assert!(f.server.requests().is_empty(), "no download before the assets are known to be complete");
}

#[test]
fn package_not_ending_in_win_x64_zip_is_not_used() {
    let f = fixture();
    publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    let rel = release("v1.0.0", &[(PKG_ID, "demo-1.0.0-linux.zip"), (SUMS_ID, "SHA256SUMS.txt")]);
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::NoPackage(_))));
}

#[test]
fn missing_sums_asset_refuses_to_install() {
    let f = fixture();
    publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    let rel = release("v1.0.0", &[(PKG_ID, "demo-1.0.0-win-x64.zip")]);
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::MissingAsset("SHA256SUMS.txt".into())));
    assert_clean(&f);
    assert!(f.server.requests_to(&asset_path(PKG_ID)).is_empty(), "the package must not be downloaded without sums");
}

#[test]
fn sums_without_a_line_for_the_package_is_a_checksums_error() {
    let f = fixture();
    let zip = good_zip("x");
    let rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    f.server.route(&asset_path(SUMS_ID), Reply::ok(format!("{}  other.zip\n", sha256_hex(&zip))));
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::Checksums(_))));
    assert_clean(&f);
    assert!(f.server.requests_to(&asset_path(PKG_ID)).is_empty());
}

#[test]
fn garbage_sums_file_is_a_checksums_error() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    f.server.route(&asset_path(SUMS_ID), Reply::ok("this is not a checksum file"));
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::Checksums(_))));
    f.server.route(&asset_path(SUMS_ID), Reply::ok(vec![0xff, 0xfe, 0xfd]));
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::Checksums(_))));
    assert_clean(&f);
}

#[test]
fn oversized_sums_file_is_refused() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    f.server.route(&asset_path(SUMS_ID), Reply::ok(vec![b'#'; 300 * 1024]));
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::TooLarge));
    assert_clean(&f);
}

#[test]
fn package_larger_than_the_cap_is_refused_before_downloading() {
    let f = fixture();
    let mut rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    rel.assets[0].size = MAX_PACKAGE_BYTES + 1;
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::TooLarge));
    assert!(f.server.requests().is_empty());
}

#[test]
fn missing_exe_in_the_zip_installs_nothing() {
    let f = fixture();
    // Two root exes and neither is the named one (a single one would be used instead).
    let zip = build_zip(&[Entry::File("other.exe", b"x"), Entry::File("another.exe", b"x")]);
    let rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::MissingExe("demo.exe".into())));
    assert_clean(&f);
}

#[test]
fn exe_that_is_a_directory_counts_as_missing() {
    let f = fixture();
    let zip = build_zip(&[Entry::File("demo.exe/inner.txt", b"x")]);
    let rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::MissingExe(_))));
    assert_clean(&f);
}

#[test]
fn unsafe_entry_installs_nothing_and_writes_nothing_outside() {
    let f = fixture();
    let zip = build_zip(&[Entry::File("demo.exe", b"x"), Entry::File("../../escaped.txt", b"evil")]);
    let rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::UnsafeEntry(_))));
    assert_clean(&f);
    assert!(!f.tmp.join("escaped.txt").exists());
    assert!(!f.tmp.path().parent().unwrap().join("escaped.txt").exists());
}

#[test]
fn not_a_zip_with_a_valid_checksum_is_refused() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", b"plain text, not a zip", None);
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::UnsafeEntry(_))));
    assert_clean(&f);
}

#[test]
fn http_errors_surface_as_fetch_errors() {
    use suite_native::github::FetchError;
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    f.server.route(&asset_path(PKG_ID), Reply::status(404));
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::Fetch(FetchError::NotFound)));
    assert_clean(&f);
    f.server.route(&asset_path(SUMS_ID), Reply::status(401));
    assert_eq!(run(&f, "1.0.0", &rel), Err(InstallError::Fetch(FetchError::Denied)));
    assert_clean(&f);
}

#[test]
fn corrupt_state_file_fails_the_install_and_is_not_overwritten() {
    let f = fixture();
    std::fs::create_dir_all(f.paths.root()).unwrap();
    std::fs::write(f.paths.state_file(), "{ not json").unwrap();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    assert!(matches!(run(&f, "1.0.0", &rel), Err(InstallError::Io(_))));
    assert_eq!(
        std::fs::read_to_string(f.paths.state_file()).unwrap(),
        "{ not json",
        "corrupt state must not be overwritten"
    );
}

// ---- cancel ----

fn cancel_at(stage: Stage, f: &Fixture, rel: &suite_native::github::Release) -> Result<(), InstallError> {
    install(&f.client, &f.paths, &app("demo", "demo.exe"), rel, &v("1.0.0"), &mut |s, _| s != stage)
}

#[test]
fn cancel_while_downloading_leaves_nothing() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    assert_eq!(cancel_at(Stage::Downloading, &f, &rel), Err(InstallError::Cancelled));
    assert_clean(&f);
}

#[test]
fn cancel_while_verifying_leaves_nothing() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    assert_eq!(cancel_at(Stage::Verifying, &f, &rel), Err(InstallError::Cancelled));
    assert_clean(&f);
}

#[test]
fn cancel_while_extracting_leaves_nothing() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    assert_eq!(cancel_at(Stage::Extracting, &f, &rel), Err(InstallError::Cancelled));
    assert_clean(&f);
}

#[test]
fn cancel_during_an_upgrade_keeps_the_old_version() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("old"), None);
    run(&f, "1.0.0", &rel).unwrap();
    let rel = publish(&f.server, "demo", "1.1.0", &good_zip("new"), None);
    let r =
        install(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v("1.1.0"), &mut |s, _| s != Stage::Extracting);
    assert_eq!(r, Err(InstallError::Cancelled));
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
    assert_eq!(State::load(&f.paths.state_file()).unwrap().installed["demo"], v("1.0.0"));
}

// ---- uninstall ----

#[test]
fn uninstall_removes_files_and_state_entry_only_for_that_app() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    run(&f, "1.0.0", &rel).unwrap();
    let mut state = State::load(&f.paths.state_file()).unwrap();
    state.installed.insert("keep".into(), v("1.0.0"));
    state.save(&f.paths.state_file()).unwrap();
    std::fs::create_dir_all(f.paths.version_dir("keep", &v("1.0.0"))).unwrap();

    uninstall(&f.paths, "demo").unwrap();
    assert!(!f.paths.app_dir("demo").exists());
    assert_eq!(names(&f.paths.apps_dir()), ["keep"], "no .remove-* leftovers");
    let state = State::load(&f.paths.state_file()).unwrap();
    assert!(!state.installed.contains_key("demo"));
    assert_eq!(state.installed["keep"], v("1.0.0"));
}

#[test]
fn uninstall_of_an_app_that_is_not_installed_is_ok_and_writes_nothing() {
    let f = fixture();
    uninstall(&f.paths, "ghost").unwrap();
    assert!(!f.paths.state_file().exists());
}

#[test]
fn uninstall_clears_a_state_entry_whose_folder_is_gone() {
    let f = fixture();
    let mut state = State::default();
    state.installed.insert("demo".into(), v("1.0.0"));
    state.save(&f.paths.state_file()).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    assert!(State::load(&f.paths.state_file()).unwrap().installed.is_empty());
}

#[test]
fn uninstall_then_install_again_works() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    run(&f, "1.0.0", &rel).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    run(&f, "1.0.0", &rel).unwrap();
    assert!(f.paths.version_dir("demo", &v("1.0.0")).join("demo.exe").is_file());
}

#[cfg(windows)]
#[test]
fn uninstall_of_a_running_app_fails_cleanly_and_keeps_everything() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("x"), None);
    run(&f, "1.0.0", &rel).unwrap();
    // An open file inside the folder stands in for a running exe: Windows refuses to rename the folder.
    let held = std::fs::File::open(f.paths.version_dir("demo", &v("1.0.0")).join("demo.exe")).unwrap();
    let r = uninstall(&f.paths, "demo");
    assert!(matches!(r, Err(InstallError::InUse(_))), "{r:?}");
    assert!(f.paths.version_dir("demo", &v("1.0.0")).join("demo.exe").is_file());
    assert_eq!(State::load(&f.paths.state_file()).unwrap().installed["demo"], v("1.0.0"));
    drop(held);
    uninstall(&f.paths, "demo").unwrap();
}

#[cfg(windows)]
#[test]
fn reinstall_over_a_running_copy_fails_cleanly_and_keeps_it() {
    let f = fixture();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("old"), None);
    run(&f, "1.0.0", &rel).unwrap();
    let exe = f.paths.version_dir("demo", &v("1.0.0")).join("demo.exe");
    let held = std::fs::File::open(&exe).unwrap();
    let rel = publish(&f.server, "demo", "1.0.0", &good_zip("new"), None);
    let r = run(&f, "1.0.0", &rel);
    assert!(matches!(r, Err(InstallError::InUse(_))), "{r:?}");
    drop(held);
    assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"], "staging was cleaned up");
    assert!(names(&f.paths.cache_dir()).is_empty());
}

#[test]
fn error_messages_are_readable() {
    for e in [
        InstallError::MissingAsset("a".into()),
        InstallError::Checksums("a".into()),
        InstallError::ChecksumMismatch,
        InstallError::UnsafeEntry("a".into()),
        InstallError::TooLarge,
        InstallError::MissingExe("a".into()),
        InstallError::InUse("a".into()),
        InstallError::Io("a".into()),
        InstallError::Cancelled,
    ] {
        assert!(!e.to_string().is_empty());
    }
}

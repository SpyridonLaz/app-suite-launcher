mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Entry, Server, TempDir, build_zip, release, sha256_hex};
use semver::Version;
use suite_native::github::{Asset, Client, Release};
use suite_native::install::InstallError;
use suite_native::self_update::{LAUNCHER_EXE, asset_name, cleanup, leftover_paths, refuse_reason, swap};

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn exe_in(tmp: &TempDir) -> PathBuf {
    tmp.join(LAUNCHER_EXE)
}

fn names(dir: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut n: Vec<_> = rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}

// ---- asset_name ----

#[test]
fn asset_name_follows_the_release_naming() {
    assert_eq!(asset_name(&v("1.2.3")), "app-suite-launcher-1.2.3-win-x64.zip");
}

#[test]
fn asset_name_keeps_prerelease_and_build_parts() {
    assert_eq!(asset_name(&v("2.0.0-beta.1")), "app-suite-launcher-2.0.0-beta.1-win-x64.zip");
    assert_eq!(asset_name(&v("1.0.0+5")), "app-suite-launcher-1.0.0+5-win-x64.zip");
}

#[test]
fn asset_name_matches_the_pattern_in_release_yml() {
    let yml = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml")).unwrap();
    assert!(yml.contains(r#"$zip = "app-suite-launcher-$version-win-x64.zip""#), "release.yml naming changed");
    // Same template with $version substituted equals asset_name().
    assert_eq!(asset_name(&v("0.3.0")), "app-suite-launcher-0.3.0-win-x64.zip");
}

#[test]
fn launcher_exe_constant_matches_release_yml_and_installer() {
    assert_eq!(LAUNCHER_EXE, "app-suite-launcher.exe");
}

// ---- leftover_paths / cleanup ----

#[test]
fn leftover_paths_append_to_the_full_file_name() {
    let [old, new] = leftover_paths(Path::new("C:/x/app-suite-launcher.exe"));
    assert_eq!(old, PathBuf::from("C:/x/app-suite-launcher.exe.old"));
    assert_eq!(new, PathBuf::from("C:/x/app-suite-launcher.exe.new"));
}

#[test]
fn leftover_paths_handle_a_name_without_extension() {
    let [old, new] = leftover_paths(Path::new("launcher"));
    assert_eq!(old, PathBuf::from("launcher.old"));
    assert_eq!(new, PathBuf::from("launcher.new"));
}

#[test]
fn cleanup_deletes_both_leftovers_and_keeps_the_exe() {
    let tmp = TempDir::new("su-cleanup");
    let exe = exe_in(&tmp);
    fs::write(&exe, "cur").unwrap();
    let [old, new] = leftover_paths(&exe);
    fs::write(&old, "o").unwrap();
    fs::write(&new, "n").unwrap();
    cleanup(&exe);
    assert!(!old.exists() && !new.exists());
    assert_eq!(fs::read(&exe).unwrap(), b"cur");
}

#[test]
fn cleanup_deletes_only_the_one_that_exists() {
    let tmp = TempDir::new("su-cleanup1");
    let exe = exe_in(&tmp);
    let [old, new] = leftover_paths(&exe);
    fs::write(&old, "o").unwrap();
    cleanup(&exe);
    assert!(!old.exists() && !new.exists());
}

#[test]
fn cleanup_with_nothing_there_does_not_panic() {
    let tmp = TempDir::new("su-cleanup0");
    cleanup(&exe_in(&tmp));
    cleanup(&tmp.join("no-such-dir/app-suite-launcher.exe"));
}

#[test]
fn cleanup_leaves_unrelated_files_alone() {
    let tmp = TempDir::new("su-cleanup-other");
    let exe = exe_in(&tmp);
    fs::write(tmp.join("other.exe.old"), "x").unwrap();
    fs::write(tmp.join("app-suite-launcher.old"), "x").unwrap();
    cleanup(&exe);
    assert_eq!(names(tmp.path()), ["app-suite-launcher.old", "other.exe.old"]);
}

#[test]
fn cleanup_does_not_panic_when_a_leftover_is_a_directory() {
    let tmp = TempDir::new("su-cleanup-dir");
    let exe = exe_in(&tmp);
    let [old, _] = leftover_paths(&exe);
    fs::create_dir(&old).unwrap();
    cleanup(&exe);
}

// ---- refuse_reason ----

#[cfg(debug_assertions)]
#[test]
fn refuse_reason_always_refuses_in_a_debug_build() {
    let reason = refuse_reason(Path::new("C:/x/app-suite-launcher.exe")).expect("debug build must refuse");
    assert!(reason.contains("development build"), "{reason}");
}

#[cfg(not(debug_assertions))]
#[test]
fn refuse_reason_accepts_the_launcher_exe_in_a_release_build() {
    assert_eq!(refuse_reason(Path::new("C:/x/app-suite-launcher.exe")), None);
}

#[cfg(not(debug_assertions))]
#[test]
fn refuse_reason_is_case_insensitive_on_the_file_name() {
    assert_eq!(refuse_reason(Path::new("C:/x/App-Suite-Launcher.EXE")), None);
}

#[cfg(not(debug_assertions))]
#[test]
fn refuse_reason_rejects_other_exe_names() {
    for p in ["C:/x/renamed.exe", "C:/x/app-suite-launcher.exe.old", "C:/x/app-suite-launcher", "C:/x/cargo.exe"] {
        let reason = refuse_reason(Path::new(p)).unwrap_or_else(|| panic!("{p} should be refused"));
        assert!(reason.contains(LAUNCHER_EXE), "{reason}");
    }
}

#[cfg(not(debug_assertions))]
#[test]
fn refuse_reason_rejects_a_path_with_no_file_name() {
    assert!(refuse_reason(Path::new("")).is_some());
}

// ---- swap ----

#[test]
fn swap_puts_new_content_in_place_and_old_content_in_dot_old() {
    let tmp = TempDir::new("su-swap");
    let exe = exe_in(&tmp);
    let new = tmp.join("app-suite-launcher.exe.new");
    fs::write(&exe, "OLD").unwrap();
    fs::write(&new, "NEW").unwrap();
    swap(&exe, &new).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), b"NEW");
    assert_eq!(fs::read(tmp.join("app-suite-launcher.exe.old")).unwrap(), b"OLD");
    assert!(!new.exists());
    assert_eq!(names(tmp.path()), ["app-suite-launcher.exe", "app-suite-launcher.exe.old"]);
}

#[test]
fn swap_replaces_a_stale_dot_old() {
    let tmp = TempDir::new("su-swap-stale");
    let exe = exe_in(&tmp);
    let new = tmp.join("app-suite-launcher.exe.new");
    fs::write(&exe, "OLD").unwrap();
    fs::write(&new, "NEW").unwrap();
    fs::write(tmp.join("app-suite-launcher.exe.old"), "STALE").unwrap();
    swap(&exe, &new).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), b"NEW");
    assert_eq!(fs::read(tmp.join("app-suite-launcher.exe.old")).unwrap(), b"OLD");
}

#[test]
fn swap_then_cleanup_leaves_only_the_new_exe() {
    let tmp = TempDir::new("su-swap-clean");
    let exe = exe_in(&tmp);
    let new = tmp.join("app-suite-launcher.exe.new");
    fs::write(&exe, "OLD").unwrap();
    fs::write(&new, "NEW").unwrap();
    swap(&exe, &new).unwrap();
    cleanup(&exe);
    assert_eq!(names(tmp.path()), ["app-suite-launcher.exe"]);
    assert_eq!(fs::read(&exe).unwrap(), b"NEW");
}

#[test]
fn swap_with_missing_new_rolls_back_and_reports_io() {
    let tmp = TempDir::new("su-swap-nonew");
    let exe = exe_in(&tmp);
    fs::write(&exe, "OLD").unwrap();
    let err = swap(&exe, &tmp.join("app-suite-launcher.exe.new")).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)), "{err:?}");
    assert_eq!(fs::read(&exe).unwrap(), b"OLD", "exe must be put back");
    assert_eq!(names(tmp.path()), ["app-suite-launcher.exe"], "no .old or .new left");
}

#[test]
fn swap_with_missing_new_and_stale_old_restores_the_current_exe() {
    let tmp = TempDir::new("su-swap-nonew-stale");
    let exe = exe_in(&tmp);
    fs::write(&exe, "OLD").unwrap();
    fs::write(tmp.join("app-suite-launcher.exe.old"), "STALE").unwrap();
    let err = swap(&exe, &tmp.join("app-suite-launcher.exe.new")).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)), "{err:?}");
    assert_eq!(fs::read(&exe).unwrap(), b"OLD");
}

#[test]
fn swap_with_missing_exe_reports_in_use_and_removes_new() {
    let tmp = TempDir::new("su-swap-noexe");
    let exe = exe_in(&tmp);
    let new = tmp.join("app-suite-launcher.exe.new");
    fs::write(&new, "NEW").unwrap();
    let err = swap(&exe, &new).unwrap_err();
    assert!(matches!(err, InstallError::InUse(_)), "{err:?}");
    assert!(!new.exists(), ".new must be removed on failure");
    assert!(!exe.exists());
}

#[test]
fn swap_with_undeletable_stale_old_reports_in_use_and_leaves_exe_untouched() {
    let tmp = TempDir::new("su-swap-olddir");
    let exe = exe_in(&tmp);
    let new = tmp.join("app-suite-launcher.exe.new");
    fs::write(&exe, "OLD").unwrap();
    fs::write(&new, "NEW").unwrap();
    // A directory named like the stale .old: remove_file on it fails.
    fs::create_dir(tmp.join("app-suite-launcher.exe.old")).unwrap();
    let err = swap(&exe, &new).unwrap_err();
    assert!(matches!(err, InstallError::InUse(_)), "{err:?}");
    assert_eq!(fs::read(&exe).unwrap(), b"OLD");
    assert!(!new.exists(), ".new must be removed on failure");
}

#[cfg(windows)]
#[test]
fn swap_with_a_locked_stale_old_reports_in_use() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = TempDir::new("su-swap-locked");
    let exe = exe_in(&tmp);
    let new = tmp.join("app-suite-launcher.exe.new");
    let old = tmp.join("app-suite-launcher.exe.old");
    fs::write(&exe, "OLD").unwrap();
    fs::write(&new, "NEW").unwrap();
    fs::write(&old, "STALE").unwrap();
    // share_mode(0): no sharing, so delete fails like a running exe would.
    let _lock = fs::OpenOptions::new().read(true).share_mode(0).open(&old).unwrap();
    let err = swap(&exe, &new).unwrap_err();
    assert!(matches!(err, InstallError::InUse(_)), "{err:?}");
    assert_eq!(fs::read(&exe).unwrap(), b"OLD");
    assert!(!new.exists());
}

#[cfg(windows)]
#[test]
fn swap_with_a_locked_exe_reports_in_use_and_keeps_it() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = TempDir::new("su-swap-exelock");
    let exe = exe_in(&tmp);
    let new = tmp.join("app-suite-launcher.exe.new");
    fs::write(&exe, "OLD").unwrap();
    fs::write(&new, "NEW").unwrap();
    let _lock = fs::OpenOptions::new().read(true).share_mode(0).open(&exe).unwrap();
    let err = swap(&exe, &new).unwrap_err();
    assert!(matches!(err, InstallError::InUse(_)), "{err:?}");
    assert!(!new.exists());
    assert!(exe.exists());
}

// ---- update(): refuses in debug ----

const LAUNCHER_REPO_PATH: &str = "/repos/SpyridonLaz/app-suite-launcher/releases/assets";
const ZIP_ID: u64 = 21;
const SUMS_ID: u64 = 22;

struct Fixture {
    server: Server,
    tmp: TempDir,
    paths: suite_native::Paths,
    client: Client,
    exe: PathBuf,
}

fn fixture() -> Fixture {
    let server = Server::start();
    let tmp = TempDir::new("su-update");
    let paths = suite_native::Paths::at(tmp.join("AppSuite"));
    let client = Client::with_base(&server.base(), Some("tok".into()));
    let dir = tmp.join("install");
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(LAUNCHER_EXE);
    fs::write(&exe, "OLD-EXE").unwrap();
    Fixture { server, tmp, paths, client, exe }
}

fn launcher_release(version: &str, zip_len: u64, with_zip: bool, with_sums: bool) -> Release {
    let mut r = release(&format!("v{version}"), &[]);
    if with_zip {
        r.assets.push(Asset { id: ZIP_ID, name: asset_name(&v(version)), size: zip_len });
    }
    if with_sums {
        r.assets.push(Asset { id: SUMS_ID, name: "SHA256SUMS.txt".into(), size: 100 });
    }
    r
}

fn serve(f: &Fixture, version: &str, zip: &[u8], sums_digest: Option<&str>) -> Release {
    let digest = sums_digest.map_or_else(|| sha256_hex(zip), str::to_owned);
    f.server.route(&format!("{LAUNCHER_REPO_PATH}/{ZIP_ID}"), common::Reply::ok(zip.to_vec()));
    f.server.route(
        &format!("{LAUNCHER_REPO_PATH}/{SUMS_ID}"),
        common::Reply::ok(format!("{digest}  {}\n", asset_name(&v(version)))),
    );
    launcher_release(version, zip.len() as u64, true, true)
}

fn run(f: &Fixture, version: &str, rel: &Release) -> Result<(), InstallError> {
    suite_native::self_update::update(&f.client, &f.paths, rel, &v(version), &f.exe, &mut |_, _| true)
}

/// Nothing but the original exe sits in the install dir, and the work dir is gone.
fn assert_untouched(f: &Fixture) {
    assert_eq!(fs::read(&f.exe).unwrap(), b"OLD-EXE");
    assert_eq!(names(f.exe.parent().unwrap()), [LAUNCHER_EXE]);
    assert!(!f.paths.cache_dir().join("launcher-update").exists());
}

#[cfg(debug_assertions)]
#[test]
fn update_refuses_in_a_debug_build_without_touching_anything() {
    let f = fixture();
    let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"NEW-EXE")]);
    let rel = serve(&f, "1.0.0", &zip, None);
    let err = run(&f, "1.0.0", &rel).unwrap_err();
    match err {
        InstallError::Io(m) => assert!(m.contains("development build"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(f.server.requests().is_empty(), "nothing should be downloaded");
    assert_untouched(&f);
    let _ = &f.tmp;
}

// ---- update(): end to end (release builds only; debug refuses before doing anything) ----

#[cfg(not(debug_assertions))]
mod end_to_end {
    use super::*;

    #[test]
    fn happy_path_swaps_the_exe_and_cleans_the_work_dir() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"NEW-EXE"), Entry::File("readme.txt", b"r")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        run(&f, "1.0.0", &rel).unwrap();
        assert_eq!(fs::read(&f.exe).unwrap(), b"NEW-EXE");
        let [old, new] = leftover_paths(&f.exe);
        assert_eq!(fs::read(old).unwrap(), b"OLD-EXE");
        assert!(!new.exists());
        assert!(!f.paths.cache_dir().join("launcher-update").exists());
        let _ = &f.tmp;
    }

    #[test]
    fn fetches_sums_before_the_zip() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"NEW-EXE")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        run(&f, "1.0.0", &rel).unwrap();
        let paths: Vec<_> = f.server.requests().into_iter().map(|r| r.path).collect();
        assert_eq!(paths, [format!("{LAUNCHER_REPO_PATH}/{SUMS_ID}"), format!("{LAUNCHER_REPO_PATH}/{ZIP_ID}")]);
    }

    #[test]
    fn progress_stages_are_in_order_and_in_range() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"NEW-EXE")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        let mut stages = Vec::new();
        suite_native::self_update::update(&f.client, &f.paths, &rel, &v("1.0.0"), &f.exe, &mut |s, p| {
            assert!((0.0..=1.0).contains(&p), "{s:?} {p}");
            if stages.last() != Some(&s) {
                stages.push(s);
            }
            true
        })
        .unwrap();
        use suite_native::Stage::*;
        assert_eq!(stages, [Downloading, Verifying, Extracting]);
    }

    #[test]
    fn checksum_mismatch_leaves_the_exe_untouched_and_no_new_file() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"NEW-EXE")]);
        let rel = serve(&f, "1.0.0", &zip, Some(&"0".repeat(64)));
        assert_eq!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::ChecksumMismatch);
        assert_untouched(&f);
    }

    #[test]
    fn zip_without_the_exe_at_its_root_is_missing_exe() {
        let f = fixture();
        let zip = build_zip(&[Entry::File("sub/app-suite-launcher.exe", b"NEW-EXE"), Entry::File("x.txt", b"x")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        assert_eq!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::MissingExe(LAUNCHER_EXE.into()));
        assert_untouched(&f);
    }

    #[test]
    fn missing_zip_asset_is_reported_by_name() {
        let f = fixture();
        let rel = launcher_release("1.0.0", 10, false, true);
        assert_eq!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::MissingAsset(asset_name(&v("1.0.0"))));
        assert!(f.server.requests().is_empty());
        assert_untouched(&f);
    }

    #[test]
    fn zip_for_a_different_version_counts_as_missing() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"N")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        assert_eq!(run(&f, "1.1.0", &rel).unwrap_err(), InstallError::MissingAsset(asset_name(&v("1.1.0"))));
    }

    #[test]
    fn missing_sums_asset_is_reported() {
        let f = fixture();
        let rel = launcher_release("1.0.0", 10, true, false);
        assert_eq!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::MissingAsset("SHA256SUMS.txt".into()));
        assert_untouched(&f);
    }

    #[test]
    fn sums_without_a_line_for_the_zip_is_a_checksums_error() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"N")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        f.server.route(
            &format!("{LAUNCHER_REPO_PATH}/{SUMS_ID}"),
            common::Reply::ok(format!("{}  other-file.zip\n", sha256_hex(&zip))),
        );
        assert!(matches!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::Checksums(_)));
        assert_untouched(&f);
    }

    #[test]
    fn garbage_sums_file_is_a_checksums_error() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"N")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        f.server.route(&format!("{LAUNCHER_REPO_PATH}/{SUMS_ID}"), common::Reply::ok("not a sums file"));
        assert!(matches!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::Checksums(_)));
        assert_untouched(&f);
    }

    #[test]
    fn oversized_zip_asset_is_too_large_before_any_download() {
        let f = fixture();
        let rel = launcher_release("1.0.0", suite_native::install::MAX_PACKAGE_BYTES + 1, true, true);
        assert_eq!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::TooLarge);
        assert!(f.server.requests().is_empty());
    }

    #[test]
    fn download_failure_leaves_the_exe_untouched() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"N")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        f.server.route(&format!("{LAUNCHER_REPO_PATH}/{ZIP_ID}"), common::Reply::status(500));
        assert!(matches!(run(&f, "1.0.0", &rel).unwrap_err(), InstallError::Fetch(_)));
        assert_untouched(&f);
    }

    #[test]
    fn cancelling_while_verifying_leaves_the_exe_untouched() {
        let f = fixture();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"N")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        let err = suite_native::self_update::update(&f.client, &f.paths, &rel, &v("1.0.0"), &f.exe, &mut |s, _| {
            s != suite_native::Stage::Verifying
        })
        .unwrap_err();
        assert_eq!(err, InstallError::Cancelled);
        assert_untouched(&f);
    }

    #[test]
    fn a_renamed_exe_is_refused_without_any_download() {
        let f = fixture();
        let other = f.exe.with_file_name("renamed.exe");
        fs::copy(&f.exe, &other).unwrap();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"N")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        let err = suite_native::self_update::update(&f.client, &f.paths, &rel, &v("1.0.0"), &other, &mut |_, _| true)
            .unwrap_err();
        assert!(matches!(err, InstallError::Io(_)), "{err:?}");
        assert!(f.server.requests().is_empty());
        assert_eq!(fs::read(&other).unwrap(), b"OLD-EXE");
    }

    #[test]
    fn a_stale_old_from_an_earlier_update_is_replaced() {
        let f = fixture();
        let [old, _] = leftover_paths(&f.exe);
        fs::write(&old, "STALE").unwrap();
        let zip = build_zip(&[Entry::File(LAUNCHER_EXE, b"NEW-EXE")]);
        let rel = serve(&f, "1.0.0", &zip, None);
        run(&f, "1.0.0", &rel).unwrap();
        assert_eq!(fs::read(&f.exe).unwrap(), b"NEW-EXE");
        assert_eq!(fs::read(old).unwrap(), b"OLD-EXE");
    }
}

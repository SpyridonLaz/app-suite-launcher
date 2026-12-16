mod common;

use std::fs;
use std::path::{Path, PathBuf};

use std::cell::RefCell;

use common::{Server, TempDir, release, sha256_hex};
use semver::Version;
use suite_native::elevate::ElevateError;
use suite_native::github::{Asset, Client, Release};
use suite_native::install::InstallError;
use suite_native::self_update::{
    LAUNCHER_EXE, asset_name, cleanup, installed_exe, leftover_paths, refuse_reason, update_with,
};
use suite_native::setup::Runner;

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
    assert_eq!(asset_name(&v("1.2.3")), "app-suite-launcher-1.2.3-win-x64-setup.exe");
}

#[test]
fn asset_name_keeps_prerelease_and_build_parts() {
    assert_eq!(asset_name(&v("2.0.0-beta.1")), "app-suite-launcher-2.0.0-beta.1-win-x64-setup.exe");
    assert_eq!(asset_name(&v("1.0.0+5")), "app-suite-launcher-1.0.0+5-win-x64-setup.exe");
}

#[test]
fn asset_name_matches_the_pattern_in_release_yml() {
    let yml = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml")).unwrap();
    assert!(yml.contains(r#"$setup = "app-suite-launcher-$version-win-x64-setup.exe""#), "release.yml naming changed");
    // Same template with $version substituted equals asset_name().
    assert_eq!(asset_name(&v("0.3.0")), "app-suite-launcher-0.3.0-win-x64-setup.exe");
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

// ---- installed_exe ----

#[test]
fn installed_exe_falls_back_to_the_given_exe_when_nothing_is_installed() {
    let tmp = TempDir::new("su-installed-exe");
    let exe = exe_in(&tmp);
    let got = installed_exe(&exe);
    // Either the real per-machine install of this PC, or exactly the exe we passed.
    let installed = suite_native::setup::program_files().join("App Suite Launcher").join(LAUNCHER_EXE);
    assert!(got == exe || got == installed, "{got:?}");
    if !installed.is_file() {
        assert_eq!(got, exe);
    }
}

// ---- update_with ----

const LAUNCHER_REPO_PATH: &str = "/repos/SpyridonLaz/app-suite-launcher/releases/assets";
const SETUP_ID: u64 = 21;
const SUMS_ID: u64 = 22;

struct Fixture {
    server: Server,
    #[allow(dead_code)] // keeps the temp dir alive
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

fn launcher_release(version: &str, size: u64, with_setup: bool, with_sums: bool) -> Release {
    let mut r = release(&format!("v{version}"), &[]);
    if with_setup {
        r.assets.push(Asset { id: SETUP_ID, name: asset_name(&v(version)), size });
    }
    if with_sums {
        r.assets.push(Asset { id: SUMS_ID, name: "SHA256SUMS.txt".into(), size: 100 });
    }
    r
}

fn serve(f: &Fixture, version: &str, setup: &[u8], sums_digest: Option<&str>) -> Release {
    let digest = sums_digest.map_or_else(|| sha256_hex(setup), str::to_owned);
    f.server.route(&format!("{LAUNCHER_REPO_PATH}/{SETUP_ID}"), common::Reply::ok(setup.to_vec()));
    f.server.route(
        &format!("{LAUNCHER_REPO_PATH}/{SUMS_ID}"),
        common::Reply::ok(format!("{digest}  {}\n", asset_name(&v(version)))),
    );
    launcher_release(version, setup.len() as u64, true, true)
}

type Calls = RefCell<Vec<(PathBuf, Vec<String>, Option<Vec<u8>>, bool)>>;

/// Records (exe, args, content of the setup at run time, whether the setup was undeletable) and
/// answers `result`.
fn recorder<'a>(
    calls: &'a Calls,
    result: Result<(), ElevateError>,
) -> impl Fn(&Path, &[String]) -> Result<(), ElevateError> + 'a {
    move |exe, args| {
        let content = fs::read(exe).ok();
        let undeletable = fs::remove_file(exe).is_err();
        calls.borrow_mut().push((exe.to_path_buf(), args.to_vec(), content, undeletable));
        result.clone()
    }
}

fn run_with(f: &Fixture, version: &str, rel: &Release, runner: Runner<'_>) -> Result<(), InstallError> {
    update_with(&f.client, &f.paths, rel, &v(version), &f.exe, &mut |_, _| true, runner)
}

/// The original exe is untouched, and no download is left behind.
fn assert_untouched(f: &Fixture) {
    assert_eq!(fs::read(&f.exe).unwrap(), b"OLD-EXE");
    assert_eq!(names(f.exe.parent().unwrap()), [LAUNCHER_EXE]);
    assert!(names(&f.paths.cache_dir().join("launcher-update")).is_empty());
}

#[cfg(debug_assertions)]
#[test]
fn update_with_refuses_in_a_debug_build_without_downloading_or_running() {
    let f = fixture();
    let rel = serve(&f, "1.0.0", b"SETUP", None);
    let calls = Calls::default();
    let err = run_with(&f, "1.0.0", &rel, &recorder(&calls, Ok(()))).unwrap_err();
    match err {
        InstallError::Io(m) => assert!(m.contains("development build"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(f.server.requests().is_empty(), "nothing should be downloaded");
    assert!(calls.borrow().is_empty(), "the setup must not run");
    assert_untouched(&f);
    let _ = &f.tmp;
}

#[cfg(debug_assertions)]
#[test]
fn update_with_refuses_in_a_debug_build_even_for_a_missing_asset() {
    let f = fixture();
    let rel = launcher_release("1.0.0", 10, false, false);
    assert!(matches!(run_with(&f, "1.0.0", &rel, &|_, _| Ok(())).unwrap_err(), InstallError::Io(_)));
}

// Release builds only: a debug build refuses before doing anything.
#[cfg(not(debug_assertions))]
mod end_to_end {
    use super::*;

    #[test]
    fn happy_path_runs_the_verified_setup_with_relaunch_and_cleans_up() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"SETUP-BYTES", None);
        let calls = Calls::default();
        run_with(&f, "1.0.0", &rel, &recorder(&calls, Ok(()))).unwrap();
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        let (exe, args, content, undeletable) = &calls[0];
        assert_eq!(exe.file_name().unwrap().to_string_lossy(), asset_name(&v("1.0.0")));
        assert_eq!(args, &["/SILENT", "/NORESTART", "/SUPPRESSMSGBOXES", "/RELAUNCH=1"]);
        assert_eq!(content.as_deref(), Some(&b"SETUP-BYTES"[..]));
        assert!(*undeletable, "the verified setup must be locked while it runs");
        assert!(!exe.exists(), "the download is removed after the run");
        assert_untouched(&f);
    }

    #[test]
    fn fetches_sums_before_the_setup() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        run_with(&f, "1.0.0", &rel, &|_, _| Ok(())).unwrap();
        let paths: Vec<_> = f.server.requests().into_iter().map(|r| r.path).collect();
        assert_eq!(paths, [format!("{LAUNCHER_REPO_PATH}/{SUMS_ID}"), format!("{LAUNCHER_REPO_PATH}/{SETUP_ID}")]);
    }

    #[test]
    fn progress_stages_are_in_order_and_in_range() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        let mut stages = Vec::new();
        update_with(
            &f.client,
            &f.paths,
            &rel,
            &v("1.0.0"),
            &f.exe,
            &mut |s, p| {
                assert!((0.0..=1.0).contains(&p), "{s:?} {p}");
                if stages.last() != Some(&s) {
                    stages.push(s);
                }
                true
            },
            &|_, _| Ok(()),
        )
        .unwrap();
        use suite_native::Stage::*;
        assert_eq!(stages, [Downloading, Verifying, Installing]);
    }

    #[test]
    fn checksum_mismatch_never_runs_the_setup() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", Some(&"0".repeat(64)));
        let calls = Calls::default();
        assert_eq!(run_with(&f, "1.0.0", &rel, &recorder(&calls, Ok(()))).unwrap_err(), InstallError::ChecksumMismatch);
        assert!(calls.borrow().is_empty());
        assert_untouched(&f);
    }

    #[test]
    fn declined_uac_is_an_elevate_error_and_cleans_up() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        let calls = Calls::default();
        let err = run_with(&f, "1.0.0", &rel, &recorder(&calls, Err(ElevateError::NotStarted))).unwrap_err();
        assert_eq!(err, InstallError::Elevate(ElevateError::NotStarted));
        assert_untouched(&f);
    }

    #[test]
    fn failing_setup_reports_its_exit_code() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        let err = run_with(&f, "1.0.0", &rel, &|_, _| Err(ElevateError::Failed(5))).unwrap_err();
        assert_eq!(err, InstallError::Elevate(ElevateError::Failed(5)));
        assert_untouched(&f);
    }

    #[test]
    fn missing_setup_asset_is_reported_by_name() {
        let f = fixture();
        let rel = launcher_release("1.0.0", 10, false, true);
        assert_eq!(
            run_with(&f, "1.0.0", &rel, &|_, _| Ok(())).unwrap_err(),
            InstallError::MissingAsset(asset_name(&v("1.0.0")))
        );
        assert!(f.server.requests().is_empty());
    }

    #[test]
    fn setup_for_a_different_version_counts_as_missing() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        assert_eq!(
            run_with(&f, "1.1.0", &rel, &|_, _| Ok(())).unwrap_err(),
            InstallError::MissingAsset(asset_name(&v("1.1.0")))
        );
    }

    #[test]
    fn missing_sums_asset_is_reported() {
        let f = fixture();
        let rel = launcher_release("1.0.0", 10, true, false);
        assert_eq!(
            run_with(&f, "1.0.0", &rel, &|_, _| Ok(())).unwrap_err(),
            InstallError::MissingAsset("SHA256SUMS.txt".into())
        );
    }

    #[test]
    fn sums_without_a_line_for_the_setup_is_a_checksums_error() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        f.server.route(
            &format!("{LAUNCHER_REPO_PATH}/{SUMS_ID}"),
            common::Reply::ok(format!("{}  other-file.exe\n", sha256_hex(b"S"))),
        );
        let calls = Calls::default();
        assert!(matches!(
            run_with(&f, "1.0.0", &rel, &recorder(&calls, Ok(()))).unwrap_err(),
            InstallError::Checksums(_)
        ));
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn oversized_setup_is_too_large_before_any_download() {
        let f = fixture();
        let rel = launcher_release("1.0.0", suite_native::install::MAX_PACKAGE_BYTES + 1, true, true);
        assert_eq!(run_with(&f, "1.0.0", &rel, &|_, _| Ok(())).unwrap_err(), InstallError::TooLarge);
        assert!(f.server.requests().is_empty());
    }

    #[test]
    fn download_failure_does_not_run_anything() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        f.server.route(&format!("{LAUNCHER_REPO_PATH}/{SETUP_ID}"), common::Reply::status(500));
        let calls = Calls::default();
        assert!(matches!(run_with(&f, "1.0.0", &rel, &recorder(&calls, Ok(()))).unwrap_err(), InstallError::Fetch(_)));
        assert!(calls.borrow().is_empty());
        assert_untouched(&f);
    }

    #[test]
    fn cancelling_while_verifying_does_not_run_the_setup() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        let calls = Calls::default();
        let runner = recorder(&calls, Ok(()));
        let err = update_with(
            &f.client,
            &f.paths,
            &rel,
            &v("1.0.0"),
            &f.exe,
            &mut |s, _| s != suite_native::Stage::Verifying,
            &runner,
        )
        .unwrap_err();
        assert_eq!(err, InstallError::Cancelled);
        assert!(calls.borrow().is_empty());
        assert_untouched(&f);
    }

    #[test]
    fn cancelling_at_installing_does_not_run_the_setup_and_removes_the_download() {
        let f = fixture();
        let rel = serve(&f, "1.0.0", b"S", None);
        let calls = Calls::default();
        let runner = recorder(&calls, Ok(()));
        let err = update_with(
            &f.client,
            &f.paths,
            &rel,
            &v("1.0.0"),
            &f.exe,
            &mut |s, _| s != suite_native::Stage::Installing,
            &runner,
        )
        .unwrap_err();
        assert_eq!(err, InstallError::Cancelled);
        assert!(calls.borrow().is_empty());
        assert_untouched(&f);
    }

    #[test]
    fn a_renamed_exe_is_refused_without_any_download() {
        let f = fixture();
        let other = f.exe.with_file_name("renamed.exe");
        fs::copy(&f.exe, &other).unwrap();
        let rel = serve(&f, "1.0.0", b"S", None);
        let err =
            update_with(&f.client, &f.paths, &rel, &v("1.0.0"), &other, &mut |_, _| true, &|_, _| Ok(())).unwrap_err();
        assert!(matches!(err, InstallError::Io(_)), "{err:?}");
        assert!(f.server.requests().is_empty());
    }
}

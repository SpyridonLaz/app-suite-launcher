//! Apps installed by their own setup.exe (`setup.rs`), the Inno `/DIR=` switch, the extra state
//! fields and `find_exe`'s handling of uninstallers. The UAC runner is always faked.

mod common;

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};

use common::{PKG_ID, Reply, SUMS_ID, Server, TempDir, app, asset_path, publish, release, sha256_hex};
use semver::Version;
use suite_native::elevate::{ElevateError, inno_dir};
use suite_native::github::{Client, Release};
use suite_native::install::{InstallError, Stage, find_exe, install, install_into};
use suite_native::paths::Paths;
use suite_native::setup::{UNINSTALLER, install_setup_with, program_files, uninstall_setup_with};
use suite_native::state::State;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

const SETUP_NAME: &str = "demo-1.0.0-win-x64-setup.exe";

struct Fixture {
    server: Server,
    tmp: TempDir,
    paths: Paths,
    client: Client,
}

fn fixture() -> Fixture {
    let server = Server::start();
    let tmp = TempDir::new("setup");
    let paths = Paths::at(tmp.join("AppSuite"));
    let client = Client::with_base(&server.base(), Some("tok".into()));
    Fixture { server, tmp, paths, client }
}

impl Fixture {
    fn folder(&self) -> PathBuf {
        self.tmp.join("Picked")
    }

    fn state(&self) -> State {
        State::load(&self.paths.state_file()).unwrap()
    }

    /// Serves `bytes` as the setup, with a sums file whose line is `digest` (default: correct).
    fn publish_setup(&self, version: &str, bytes: &[u8], digest: Option<&str>) -> Release {
        let name = format!("demo-{version}-win-x64-setup.exe");
        let digest = digest.map_or_else(|| sha256_hex(bytes), str::to_owned);
        self.server.route(&asset_path(PKG_ID), Reply::ok(bytes.to_vec()));
        self.server.route(&asset_path(SUMS_ID), Reply::ok(format!("{digest}  {name}\n")));
        release(&format!("v{version}"), &[(PKG_ID, &name), (SUMS_ID, "SHA256SUMS.txt")])
    }
}

/// A fake installer: records every call and, like Inno, puts `files` into the `/DIR=` folder.
struct FakeInstaller {
    calls: RefCell<Vec<(PathBuf, Vec<String>)>>,
    setup_content: RefCell<Option<Vec<u8>>>,
    setup_locked: Cell<bool>,
    files: Vec<&'static str>,
    result: Result<(), ElevateError>,
}

impl FakeInstaller {
    fn new(files: &[&'static str]) -> Self {
        Self {
            calls: RefCell::default(),
            setup_content: RefCell::default(),
            setup_locked: Cell::new(false),
            files: files.to_vec(),
            result: Ok(()),
        }
    }

    fn failing(err: ElevateError) -> Self {
        Self { result: Err(err), ..Self::new(&[]) }
    }

    fn run(&self, exe: &Path, args: &[String]) -> Result<(), ElevateError> {
        *self.setup_content.borrow_mut() = fs::read(exe).ok();
        self.setup_locked.set(fs::remove_file(exe).is_err());
        self.calls.borrow_mut().push((exe.to_path_buf(), args.to_vec()));
        self.result.clone()?;
        if let Some(dir) = args.iter().find_map(|a| a.strip_prefix("/DIR=")) {
            if !self.files.is_empty() {
                fs::create_dir_all(dir).unwrap();
            }
            for f in &self.files {
                fs::write(Path::new(dir).join(f), "installed").unwrap();
            }
        }
        Ok(())
    }

    fn count(&self) -> usize {
        self.calls.borrow().len()
    }

    fn dir_arg(&self) -> String {
        self.calls.borrow()[0].1.iter().find_map(|a| a.strip_prefix("/DIR=")).unwrap().to_owned()
    }
}

fn install_with(
    f: &Fixture,
    rel: &Release,
    version: &str,
    folder: Option<&Path>,
    inst: &FakeInstaller,
) -> Result<(), InstallError> {
    install_setup_with(
        &f.client,
        &f.paths,
        &app("demo", "demo.exe"),
        rel,
        &v(version),
        &format!("demo-{version}-win-x64-setup.exe"),
        folder,
        &mut |_, _| true,
        &|exe, args| inst.run(exe, args),
    )
}

fn cache_is_empty(f: &Fixture) -> bool {
    fn files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            if e.path().is_dir() {
                files(&e.path(), out);
            } else {
                out.push(e.path());
            }
        }
    }
    let mut out = Vec::new();
    files(&f.paths.cache_dir(), &mut out);
    out.is_empty()
}

// ---- inno_dir ----

#[test]
fn inno_dir_turns_backslashes_into_forward_slashes() {
    assert_eq!(inno_dir(Path::new(r"C:\Program Files\demo")), "/DIR=C:/Program Files/demo");
}

#[test]
fn inno_dir_keeps_forward_slashes_and_has_no_backslash() {
    let arg = inno_dir(Path::new(r"D:\Apps/Sub\demo"));
    assert_eq!(arg, "/DIR=D:/Apps/Sub/demo");
    assert!(!arg.contains('\\'));
}

#[test]
fn inno_dir_of_an_empty_path_is_just_the_switch() {
    assert_eq!(inno_dir(Path::new("")), "/DIR=");
}

#[test]
fn elevate_errors_have_readable_messages() {
    assert!(ElevateError::NotStarted.to_string().contains("administrator"));
    assert!(ElevateError::Failed(5).to_string().contains('5'));
    assert!(ElevateError::Io("boom".into()).to_string().contains("boom"));
}

// ---- install_setup_with: success ----

#[test]
fn setup_install_runs_the_verified_setup_and_records_state() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"SETUP-BYTES", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    let folder = f.folder();
    install_with(&f, &rel, "1.0.0", Some(&folder), &inst).unwrap();

    assert_eq!(inst.count(), 1);
    let (exe, args) = inst.calls.borrow()[0].clone();
    assert_eq!(exe.file_name().unwrap().to_string_lossy(), SETUP_NAME);
    let want_dir = inno_dir(&folder.join("demo"));
    assert_eq!(args, ["/SILENT", "/NORESTART", "/SP-", "/SUPPRESSMSGBOXES", want_dir.as_str()]);
    assert_eq!(inst.setup_content.borrow().as_deref(), Some(&b"SETUP-BYTES"[..]));
    assert!(inst.setup_locked.get(), "the verified setup must be locked while it runs");

    let state = f.state();
    assert_eq!(state.installed.get("demo"), Some(&v("1.0.0")));
    assert_eq!(state.setups.get("demo"), Some(&folder.join("demo")));
    assert!(!state.locations.contains_key("demo"));
    assert!(folder.join("demo").join("demo.exe").is_file());
    assert!(!exe.exists(), "the cached setup is deleted");
    assert!(cache_is_empty(&f));
}

#[test]
fn setup_install_dir_arg_never_contains_a_backslash() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap();
    assert!(!inst.dir_arg().contains('\\'), "{}", inst.dir_arg());
}

#[test]
fn setup_install_fetches_sums_before_the_setup() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    install_with(&f, &rel, "1.0.0", Some(&f.folder()), &FakeInstaller::new(&["demo.exe"])).unwrap();
    let paths: Vec<_> = f.server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(paths, [asset_path(SUMS_ID), asset_path(PKG_ID)]);
}

#[test]
fn setup_install_progress_stages_are_in_order_and_in_range() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    let mut stages = Vec::new();
    install_setup_with(
        &f.client,
        &f.paths,
        &app("demo", "demo.exe"),
        &rel,
        &v("1.0.0"),
        SETUP_NAME,
        Some(&f.folder()),
        &mut |s, p| {
            assert!((0.0..=1.0).contains(&p), "{s:?} {p}");
            if stages.last() != Some(&s) {
                stages.push(s);
            }
            true
        },
        &|e, a| inst.run(e, a),
    )
    .unwrap();
    assert_eq!(stages, [Stage::Downloading, Stage::Verifying, Stage::Installing]);
}

#[test]
fn setup_install_with_a_uninstaller_next_to_the_exe_still_succeeds() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&["demo.exe", UNINSTALLER]);
    install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap();
    assert!(f.state().setups.contains_key("demo"));
}

#[test]
fn update_of_a_setup_app_reuses_its_dir_and_ignores_a_new_folder() {
    let f = fixture();
    let first = FakeInstaller::new(&["demo.exe"]);
    let rel1 = f.publish_setup("1.0.0", b"S1", None);
    install_with(&f, &rel1, "1.0.0", Some(&f.folder()), &first).unwrap();

    let rel2 = f.publish_setup("2.0.0", b"S2", None);
    let second = FakeInstaller::new(&["demo.exe"]);
    let elsewhere = f.tmp.join("Elsewhere");
    install_with(&f, &rel2, "2.0.0", Some(&elsewhere), &second).unwrap();

    assert_eq!(second.dir_arg(), first.dir_arg());
    let state = f.state();
    assert_eq!(state.installed.get("demo"), Some(&v("2.0.0")));
    assert_eq!(state.setups.get("demo"), Some(&f.folder().join("demo")));
    assert!(!elsewhere.exists());
}

#[test]
fn update_of_a_setup_app_without_a_folder_reuses_its_dir() {
    let f = fixture();
    let rel1 = f.publish_setup("1.0.0", b"S1", None);
    install_with(&f, &rel1, "1.0.0", Some(&f.folder()), &FakeInstaller::new(&["demo.exe"])).unwrap();
    let rel2 = f.publish_setup("1.1.0", b"S2", None);
    let second = FakeInstaller::new(&["demo.exe"]);
    install_with(&f, &rel2, "1.1.0", None, &second).unwrap();
    assert_eq!(second.dir_arg(), inno_dir(&f.folder().join("demo")).strip_prefix("/DIR=").unwrap());
}

#[test]
fn a_setup_install_drops_a_stale_locations_entry() {
    let f = fixture();
    let mut state = State::default();
    state.locations.insert("demo".into(), f.tmp.join("Old"));
    state.save(&f.paths.state_file()).unwrap();
    let rel = f.publish_setup("1.0.0", b"S", None);
    install_with(&f, &rel, "1.0.0", Some(&f.folder()), &FakeInstaller::new(&["demo.exe"])).unwrap();
    assert!(!f.state().locations.contains_key("demo"));
}

#[test]
fn setup_install_keeps_other_apps_in_state() {
    let f = fixture();
    let mut state = State::default();
    state.installed.insert("other".into(), v("3.0.0"));
    state.save(&f.paths.state_file()).unwrap();
    let rel = f.publish_setup("1.0.0", b"S", None);
    install_with(&f, &rel, "1.0.0", Some(&f.folder()), &FakeInstaller::new(&["demo.exe"])).unwrap();
    assert_eq!(f.state().installed.get("other"), Some(&v("3.0.0")));
}

// ---- install_setup_with: failures ----

#[test]
fn checksum_mismatch_never_runs_the_setup_and_records_nothing() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", Some(&"0".repeat(64)));
    let inst = FakeInstaller::new(&["demo.exe"]);
    assert_eq!(install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap_err(), InstallError::ChecksumMismatch);
    assert_eq!(inst.count(), 0);
    assert!(!f.paths.state_file().exists());
    assert!(cache_is_empty(&f));
    assert!(!f.folder().exists());
}

#[test]
fn sums_without_a_line_for_the_setup_is_a_checksums_error() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    f.server.route(&asset_path(SUMS_ID), Reply::ok(format!("{}  other.exe\n", sha256_hex(b"S"))));
    let inst = FakeInstaller::new(&["demo.exe"]);
    assert!(matches!(install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst), Err(InstallError::Checksums(_))));
    assert_eq!(inst.count(), 0);
    assert!(!f.paths.state_file().exists());
}

#[test]
fn missing_sums_asset_is_reported_and_nothing_runs() {
    let f = fixture();
    let rel = release("v1.0.0", &[(PKG_ID, SETUP_NAME)]);
    let inst = FakeInstaller::new(&["demo.exe"]);
    assert_eq!(
        install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap_err(),
        InstallError::MissingAsset("SHA256SUMS.txt".into())
    );
    assert_eq!(inst.count(), 0);
}

#[test]
fn unknown_setup_name_is_a_missing_asset() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let err = install_setup_with(
        &f.client,
        &f.paths,
        &app("demo", "demo.exe"),
        &rel,
        &v("1.0.0"),
        "nope-win-x64-setup.exe",
        None,
        &mut |_, _| true,
        &|_, _| Ok(()),
    )
    .unwrap_err();
    assert_eq!(err, InstallError::MissingAsset("nope-win-x64-setup.exe".into()));
    assert!(f.server.requests().is_empty());
}

#[test]
fn declined_uac_is_an_elevate_error_and_records_nothing() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::failing(ElevateError::NotStarted);
    let err = install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap_err();
    assert_eq!(err, InstallError::Elevate(ElevateError::NotStarted));
    assert_eq!(inst.count(), 1);
    assert!(!f.paths.state_file().exists());
    assert!(cache_is_empty(&f), "the cached setup is deleted after a failed run");
}

#[test]
fn failing_setup_is_an_elevate_error_with_its_exit_code() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::failing(ElevateError::Failed(2));
    let err = install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap_err();
    assert_eq!(err, InstallError::Elevate(ElevateError::Failed(2)));
    assert!(f.state().installed.is_empty() && f.state().setups.is_empty());
}

#[test]
fn a_failed_update_keeps_the_previous_setup_record() {
    let f = fixture();
    let rel1 = f.publish_setup("1.0.0", b"S1", None);
    install_with(&f, &rel1, "1.0.0", Some(&f.folder()), &FakeInstaller::new(&["demo.exe"])).unwrap();
    let rel2 = f.publish_setup("2.0.0", b"S2", None);
    let bad = FakeInstaller::failing(ElevateError::Failed(1));
    assert!(install_with(&f, &rel2, "2.0.0", None, &bad).is_err());
    let state = f.state();
    assert_eq!(state.installed.get("demo"), Some(&v("1.0.0")));
    assert!(state.setups.contains_key("demo"));
}

#[test]
fn installer_that_creates_no_exe_is_an_io_error_and_records_nothing() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&[]);
    let err = install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)), "{err:?}");
    assert!(!f.paths.state_file().exists());
    assert!(cache_is_empty(&f));
}

#[test]
fn installer_that_only_creates_an_uninstaller_is_an_io_error() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&[UNINSTALLER]);
    let err = install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)), "{err:?}");
    assert!(!f.paths.state_file().exists());
}

#[test]
fn cancel_while_verifying_does_not_run_the_setup() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    let err = install_setup_with(
        &f.client,
        &f.paths,
        &app("demo", "demo.exe"),
        &rel,
        &v("1.0.0"),
        SETUP_NAME,
        Some(&f.folder()),
        &mut |s, _| s != Stage::Verifying,
        &|e, a| inst.run(e, a),
    )
    .unwrap_err();
    assert_eq!(err, InstallError::Cancelled);
    assert_eq!(inst.count(), 0);
    assert!(!f.paths.state_file().exists());
    assert!(cache_is_empty(&f));
}

#[test]
fn cancel_at_installing_does_not_run_the_setup_and_removes_the_download() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    let err = install_setup_with(
        &f.client,
        &f.paths,
        &app("demo", "demo.exe"),
        &rel,
        &v("1.0.0"),
        SETUP_NAME,
        Some(&f.folder()),
        &mut |s, _| s != Stage::Installing,
        &|e, a| inst.run(e, a),
    )
    .unwrap_err();
    assert_eq!(err, InstallError::Cancelled);
    assert_eq!(inst.count(), 0);
    assert!(!f.paths.state_file().exists());
    assert!(cache_is_empty(&f));
}

#[test]
fn download_failure_runs_nothing() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    f.server.route(&asset_path(PKG_ID), Reply::status(500));
    let inst = FakeInstaller::new(&["demo.exe"]);
    assert!(matches!(install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst), Err(InstallError::Fetch(_))));
    assert_eq!(inst.count(), 0);
    assert!(cache_is_empty(&f));
}

#[test]
fn corrupt_state_file_stops_the_install_before_anything_is_downloaded() {
    let f = fixture();
    fs::create_dir_all(f.paths.state_file().parent().unwrap()).unwrap();
    fs::write(f.paths.state_file(), "{not json").unwrap();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    assert!(matches!(install_with(&f, &rel, "1.0.0", Some(&f.folder()), &inst), Err(InstallError::Io(_))));
    assert_eq!(inst.count(), 0);
    assert!(f.server.requests().is_empty());
}

#[test]
fn a_relative_folder_is_refused_before_anything_runs() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    let err = install_with(&f, &rel, "1.0.0", Some(Path::new("relative")), &inst).unwrap_err();
    assert!(matches!(err, InstallError::BadFolder(_)), "{err:?}");
    assert_eq!(inst.count(), 0);
}

#[test]
fn a_zip_installed_app_gets_a_setup_in_program_files_and_a_failed_setup_keeps_the_zip_install() {
    let f = fixture();
    // Zip install first (no setup asset in this release).
    let zip = common::build_zip(&[common::Entry::File("demo.exe", b"zip-v1")]);
    let zip_rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    install(&f.client, &f.paths, &app("demo", "demo.exe"), &zip_rel, &v("1.0.0"), &mut |_, _| true).unwrap();

    let rel = f.publish_setup("2.0.0", b"S", None);
    // Does not create the exe, so nothing is recorded and nothing is written to Program Files.
    let inst = FakeInstaller::new(&[]);
    let err = install_with(&f, &rel, "2.0.0", Some(&f.folder()), &inst).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)), "{err:?}");
    let want = program_files().join("demo");
    assert_eq!(inst.dir_arg(), inno_dir(&want).strip_prefix("/DIR=").unwrap());
    // The zip install is untouched.
    let state = f.state();
    assert_eq!(state.installed.get("demo"), Some(&v("1.0.0")));
    assert!(state.setups.is_empty());
    assert!(f.paths.version_dir("demo", &v("1.0.0")).join("demo.exe").is_file());
}

// ---- install_into routing ----

#[test]
fn ambiguous_setups_are_no_package_and_nothing_is_downloaded() {
    let f = fixture();
    let rel =
        release("v1.0.0", &[(PKG_ID, "a-win-x64-setup.exe"), (13, "b-win-x64-setup.exe"), (SUMS_ID, "SHA256SUMS.txt")]);
    let err = install_into(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v("1.0.0"), None, &mut |_, _| true)
        .unwrap_err();
    assert!(matches!(err, InstallError::NoPackage(_)), "{err:?}");
    assert!(f.server.requests().is_empty());
}

#[test]
fn a_zip_only_release_still_installs_the_zip_way() {
    let f = fixture();
    let zip = common::build_zip(&[common::Entry::File("demo.exe", b"zip")]);
    let rel = publish(&f.server, "demo", "1.0.0", &zip, None);
    install(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v("1.0.0"), &mut |_, _| true).unwrap();
    let state = f.state();
    assert!(state.setups.is_empty());
    assert!(f.paths.version_dir("demo", &v("1.0.0")).join("demo.exe").is_file());
}

// ---- uninstall_setup_with ----

fn setup_installed(f: &Fixture, files: &[&'static str]) -> PathBuf {
    let dir = f.folder().join("demo");
    fs::create_dir_all(&dir).unwrap();
    for name in files {
        fs::write(dir.join(name), "x").unwrap();
    }
    let mut state = State::default();
    state.installed.insert("demo".into(), v("1.0.0"));
    state.installed.insert("other".into(), v("2.0.0"));
    state.setups.insert("demo".into(), dir.clone());
    state.locations.insert("demo".into(), f.tmp.join("stale"));
    state.save(&f.paths.state_file()).unwrap();
    dir
}

#[test]
fn uninstall_runs_the_uninstaller_silently_and_forgets_the_app() {
    let f = fixture();
    let dir = setup_installed(&f, &["demo.exe", UNINSTALLER]);
    let calls = RefCell::new(Vec::new());
    uninstall_setup_with(&f.paths, "demo", &|exe, args| {
        calls.borrow_mut().push((exe.to_path_buf(), args.to_vec()));
        Ok(())
    })
    .unwrap();
    assert_eq!(*calls.borrow(), [(dir.join(UNINSTALLER), vec!["/SILENT".to_owned(), "/NORESTART".to_owned()])]);
    let state = f.state();
    assert!(!state.installed.contains_key("demo"));
    assert!(!state.setups.contains_key("demo"));
    assert!(!state.locations.contains_key("demo"));
    assert_eq!(state.installed.get("other"), Some(&v("2.0.0")), "other apps are untouched");
}

#[test]
fn uninstall_with_a_missing_uninstaller_just_forgets_the_app() {
    let f = fixture();
    setup_installed(&f, &["demo.exe"]);
    let ran = Cell::new(false);
    uninstall_setup_with(&f.paths, "demo", &|_, _| {
        ran.set(true);
        Ok(())
    })
    .unwrap();
    assert!(!ran.get());
    assert!(f.state().setups.is_empty());
    assert!(!f.state().installed.contains_key("demo"));
}

#[test]
fn uninstall_with_a_missing_app_folder_just_forgets_the_app() {
    let f = fixture();
    let dir = setup_installed(&f, &[]);
    fs::remove_dir_all(&dir).unwrap();
    uninstall_setup_with(&f.paths, "demo", &|_, _| panic!("nothing to run")).unwrap();
    assert!(f.state().setups.is_empty());
}

#[test]
fn declined_uac_on_uninstall_keeps_the_app_recorded() {
    let f = fixture();
    setup_installed(&f, &[UNINSTALLER]);
    let err = uninstall_setup_with(&f.paths, "demo", &|_, _| Err(ElevateError::NotStarted)).unwrap_err();
    assert_eq!(err, InstallError::Elevate(ElevateError::NotStarted));
    let state = f.state();
    assert!(state.installed.contains_key("demo"));
    assert!(state.setups.contains_key("demo"));
}

#[test]
fn failing_uninstaller_keeps_the_app_recorded() {
    let f = fixture();
    setup_installed(&f, &[UNINSTALLER]);
    let err = uninstall_setup_with(&f.paths, "demo", &|_, _| Err(ElevateError::Failed(3))).unwrap_err();
    assert_eq!(err, InstallError::Elevate(ElevateError::Failed(3)));
    assert!(f.state().setups.contains_key("demo"));
}

#[test]
fn uninstalling_an_app_that_has_no_setup_record_is_an_io_error() {
    let f = fixture();
    let mut state = State::default();
    state.installed.insert("demo".into(), v("1.0.0"));
    state.save(&f.paths.state_file()).unwrap();
    let err = uninstall_setup_with(&f.paths, "demo", &|_, _| panic!("must not run")).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)), "{err:?}");
    assert!(f.state().installed.contains_key("demo"));
}

#[test]
fn uninstall_with_a_corrupt_state_file_runs_nothing() {
    let f = fixture();
    fs::create_dir_all(f.paths.state_file().parent().unwrap()).unwrap();
    fs::write(f.paths.state_file(), "garbage").unwrap();
    let err = uninstall_setup_with(&f.paths, "demo", &|_, _| panic!("must not run")).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)));
}

// ---- state ----

#[test]
fn old_state_json_without_setups_still_loads() {
    let f = fixture();
    fs::create_dir_all(f.paths.state_file().parent().unwrap()).unwrap();
    fs::write(f.paths.state_file(), r#"{"installed":{"demo":"1.0.0"},"locations":{"demo":"C:\\x"}}"#).unwrap();
    let state = f.state();
    assert_eq!(state.installed.get("demo"), Some(&v("1.0.0")));
    assert!(state.setups.is_empty());
}

#[test]
fn state_with_setups_round_trips() {
    let f = fixture();
    let mut state = State::default();
    state.setups.insert("demo".into(), PathBuf::from(r"C:\Program Files\demo"));
    state.save(&f.paths.state_file()).unwrap();
    assert_eq!(f.state(), state);
}

#[test]
fn app_dir_and_version_dir_of_a_setup_app_are_the_setup_dir() {
    let f = fixture();
    let mut state = State::default();
    let dir = f.tmp.join("Setup").join("demo");
    state.setups.insert("demo".into(), dir.clone());
    state.locations.insert("demo".into(), f.tmp.join("ignored"));
    assert_eq!(state.app_dir(&f.paths, "demo"), dir);
    assert_eq!(state.version_dir(&f.paths, "demo", &v("1.2.3")), dir);
}

#[test]
fn app_dir_and_version_dir_of_other_apps_are_unchanged() {
    let f = fixture();
    let mut state = State::default();
    state.setups.insert("demo".into(), f.tmp.join("Setup"));
    state.locations.insert("zip".into(), f.tmp.join("Picked"));
    assert_eq!(state.app_dir(&f.paths, "zip"), f.tmp.join("Picked").join("zip"));
    assert_eq!(state.version_dir(&f.paths, "zip", &v("1.2.3")), f.tmp.join("Picked").join("zip").join("1.2.3"));
    assert_eq!(state.app_dir(&f.paths, "plain"), f.paths.app_dir("plain"));
    assert_eq!(state.version_dir(&f.paths, "plain", &v("1.2.3")), f.paths.version_dir("plain", &v("1.2.3")));
}

// ---- find_exe and uninstallers ----

fn dir_with(f: &Fixture, files: &[&str]) -> PathBuf {
    let dir = f.tmp.join("pkg");
    fs::create_dir_all(&dir).unwrap();
    for n in files {
        fs::write(dir.join(n), "x").unwrap();
    }
    dir
}

fn app_no_exe() -> suite_core::AppEntry {
    let mut a = app("demo", "demo.exe");
    a.exe = None;
    a
}

#[test]
fn find_exe_ignores_the_uninstaller_when_no_exe_is_named() {
    let f = fixture();
    let dir = dir_with(&f, &["Demo.exe", UNINSTALLER, "unins000.dat"]);
    assert_eq!(find_exe(&dir, &app_no_exe()).unwrap(), dir.join("Demo.exe"));
}

#[test]
fn find_exe_ignores_unins_case_insensitively() {
    let f = fixture();
    let dir = dir_with(&f, &["UNINS001.EXE", "Demo.exe"]);
    assert_eq!(find_exe(&dir, &app_no_exe()).unwrap(), dir.join("Demo.exe"));
}

#[test]
fn find_exe_with_only_an_uninstaller_finds_no_exe() {
    let f = fixture();
    let dir = dir_with(&f, &[UNINSTALLER]);
    assert!(matches!(find_exe(&dir, &app_no_exe()), Err(InstallError::NoExe(_))));
    assert!(matches!(find_exe(&dir, &app("demo", "demo.exe")), Err(InstallError::MissingExe(_))));
}

#[test]
fn find_exe_two_real_exes_plus_an_uninstaller_is_still_ambiguous() {
    let f = fixture();
    let dir = dir_with(&f, &["a.exe", "b.exe", UNINSTALLER]);
    assert!(matches!(find_exe(&dir, &app_no_exe()), Err(InstallError::NoExe(_))));
}

#[test]
fn find_exe_prefers_the_named_exe() {
    let f = fixture();
    let dir = dir_with(&f, &["demo.exe", "other.exe", UNINSTALLER]);
    assert_eq!(find_exe(&dir, &app("demo", "demo.exe")).unwrap(), dir.join("demo.exe"));
}

// ---- R-91: a zip never overlays a setup install ----

#[test]
fn zip_install_of_a_setup_app_is_refused_and_touches_nothing() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    install_with(&f, &rel, "1.0.0", Some(&f.folder()), &FakeInstaller::new(&["demo.exe"])).unwrap();
    let dir = f.folder().join("demo");
    // Numeric-named subfolders must survive too (they look like zip version dirs).
    fs::create_dir_all(dir.join("1.0.0")).unwrap();
    fs::write(dir.join("1.0.0").join("data.txt"), "keep").unwrap();
    fs::create_dir_all(dir.join("0.9.0")).unwrap();
    fs::write(dir.join("0.9.0").join("old.txt"), "keep-old").unwrap();
    let state_before = fs::read(f.paths.state_file()).unwrap();

    let zip = common::build_zip(&[common::Entry::File("demo.exe", b"zip-v2")]);
    let zip_rel = publish(&f.server, "demo", "2.0.0", &zip, None);
    let err =
        install_into(&f.client, &f.paths, &app("demo", "demo.exe"), &zip_rel, &v("2.0.0"), None, &mut |_, _| true)
            .unwrap_err();
    match err {
        InstallError::Io(msg) => assert!(msg.contains("its own setup"), "{msg}"),
        other => panic!("expected Io, got {other:?}"),
    }

    assert_eq!(fs::read(f.paths.state_file()).unwrap(), state_before);
    assert!(!f.paths.app_dir("demo").exists(), "no zip dir may be created");
    assert_eq!(fs::read_to_string(dir.join("demo.exe")).unwrap(), "installed");
    assert_eq!(fs::read_to_string(dir.join("1.0.0").join("data.txt")).unwrap(), "keep");
    assert_eq!(fs::read_to_string(dir.join("0.9.0").join("old.txt")).unwrap(), "keep-old");
    assert!(!dir.join("2.0.0").exists());
    assert!(cache_is_empty(&f));
}

#[test]
fn zip_install_of_a_setup_app_with_a_picked_folder_is_also_refused() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"S", None);
    install_with(&f, &rel, "1.0.0", Some(&f.folder()), &FakeInstaller::new(&["demo.exe"])).unwrap();
    let zip = common::build_zip(&[common::Entry::File("demo.exe", b"zip")]);
    let zip_rel = publish(&f.server, "demo", "2.0.0", &zip, None);
    let other = f.tmp.join("Other");
    let err = install_into(
        &f.client,
        &f.paths,
        &app("demo", "demo.exe"),
        &zip_rel,
        &v("2.0.0"),
        Some(&other),
        &mut |_, _| true,
    )
    .unwrap_err();
    assert!(matches!(err, InstallError::Io(_)), "{err:?}");
    assert!(!other.exists());
    assert_eq!(f.state().installed.get("demo"), Some(&v("1.0.0")));
}

// ---- R-92: the second hash covers the file on disk ----

#[test]
fn a_setup_swapped_on_disk_after_the_stream_hash_is_rejected_and_never_run() {
    let f = fixture();
    let rel = f.publish_setup("1.0.0", b"GOOD-SETUP", None);
    let inst = FakeInstaller::new(&["demo.exe"]);
    let cached = f.paths.cache_dir().join("setup").join(SETUP_NAME);
    let mut swapped = false;
    let err = install_setup_with(
        &f.client,
        &f.paths,
        &app("demo", "demo.exe"),
        &rel,
        &v("1.0.0"),
        SETUP_NAME,
        Some(&f.folder()),
        // Stage::Verifying is reported after the download is closed, before the locked re-hash.
        &mut |s, _| {
            if s == Stage::Verifying && !swapped {
                swapped = true;
                fs::write(&cached, b"EVIL-SETUP").unwrap();
            }
            true
        },
        &|e, a| inst.run(e, a),
    )
    .unwrap_err();
    assert!(swapped);
    assert_eq!(err, InstallError::ChecksumMismatch);
    assert_eq!(inst.count(), 0);
    assert!(!f.paths.state_file().exists());
    assert!(cache_is_empty(&f));
}

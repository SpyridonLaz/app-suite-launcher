mod common;

use std::path::{Path, PathBuf};

use common::{Entry, Server, TempDir, app, build_zip, publish};
use semver::Version;
use suite_native::github::Client;
use suite_native::install::{InstallError, MARKER, install, install_into, uninstall, uninstall_keeping};
use suite_native::launch::exe_path;
use suite_native::paths::Paths;
use suite_native::state::State;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

struct Fx {
    server: Server,
    tmp: TempDir,
    paths: Paths,
    client: Client,
}

fn fx() -> Fx {
    let server = Server::start();
    let tmp = TempDir::new("loc");
    let paths = Paths::at(tmp.join("AppSuite"));
    let client = Client::with_base(&server.base(), Some("tok".into()));
    Fx { server, tmp, paths, client }
}

fn zip(marker: &str) -> Vec<u8> {
    build_zip(&[Entry::File("demo.exe", marker.as_bytes())])
}

fn go(f: &Fx, version: &str, folder: Option<&Path>) -> Result<(), InstallError> {
    let rel = publish(&f.server, "demo", version, &zip(version), None);
    install_into(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v(version), folder, &mut |_, _| true)
}

fn names(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut n: Vec<_> = rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}

fn state(f: &Fx) -> State {
    State::load(&f.paths.state_file()).unwrap()
}

fn picked(f: &Fx) -> PathBuf {
    f.tmp.join("Picked")
}

// ---- State ----

#[test]
fn state_without_locations_field_still_loads() {
    let s: State = serde_json::from_str(r#"{"installed":{"demo":"1.0.0"}}"#).unwrap();
    assert!(s.locations.is_empty());
    assert_eq!(s.installed.get("demo"), Some(&v("1.0.0")));
}

#[test]
fn state_app_dir_defaults_to_apps_folder() {
    let paths = Paths::at("C:\\X");
    assert_eq!(State::default().app_dir(&paths, "demo"), paths.app_dir("demo"));
    assert_eq!(State::default().version_dir(&paths, "demo", &v("1.0.0")), paths.version_dir("demo", &v("1.0.0")));
}

#[test]
fn state_app_dir_uses_recorded_location() {
    let paths = Paths::at("C:\\X");
    let mut s = State::default();
    s.locations.insert("demo".into(), PathBuf::from("D:\\Games"));
    assert_eq!(s.app_dir(&paths, "demo"), PathBuf::from("D:\\Games").join("demo"));
    assert_eq!(s.version_dir(&paths, "demo", &v("1.2.3")), PathBuf::from("D:\\Games").join("demo").join("1.2.3"));
    assert_eq!(s.app_dir(&paths, "other"), paths.app_dir("other"));
}

#[test]
fn state_locations_round_trip_through_save() {
    let f = fx();
    let mut s = State::default();
    s.locations.insert("demo".into(), PathBuf::from("D:\\Games"));
    s.save(&f.paths.state_file()).unwrap();
    assert_eq!(state(&f), s);
}

// ---- install_into ----

#[test]
fn first_install_into_folder_goes_there_with_marker_and_state() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    assert_eq!(std::fs::read(p.join("demo/1.0.0/demo.exe")).unwrap(), b"1.0.0");
    assert!(p.join("demo").join(MARKER).is_file());
    let s = state(&f);
    assert_eq!(s.locations.get("demo"), Some(&p));
    assert_eq!(s.installed.get("demo"), Some(&v("1.0.0")));
    assert!(!f.paths.app_dir("demo").exists(), "nothing in the default location");
}

#[test]
fn install_none_equals_install_default() {
    let f = fx();
    let rel = publish(&f.server, "demo", "1.0.0", &zip("a"), None);
    install(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v("1.0.0"), &mut |_, _| true).unwrap();
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"], "no marker in default location");
    assert!(state(&f).locations.is_empty());
}

#[test]
fn folder_equal_to_apps_dir_is_default_without_location() {
    let f = fx();
    let same = PathBuf::from(f.paths.apps_dir().to_string_lossy().to_uppercase());
    // Case-insensitive on Windows; the directory is created under the real path.
    go(&f, "1.0.0", Some(&same)).unwrap();
    assert!(state(&f).locations.is_empty());
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
}

#[test]
fn folder_apps_dir_with_trailing_slash_is_default() {
    let f = fx();
    let with_slash = PathBuf::from(format!("{}\\", f.paths.apps_dir().display()));
    go(&f, "1.0.0", Some(&with_slash)).unwrap();
    assert!(state(&f).locations.is_empty());
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
}

#[test]
fn relative_folder_is_bad_folder_and_writes_nothing() {
    let f = fx();
    let err = go(&f, "1.0.0", Some(Path::new("relative\\dir"))).unwrap_err();
    assert!(matches!(err, InstallError::BadFolder(_)), "{err:?}");
    assert!(!f.paths.state_file().exists());
}

#[test]
fn foreign_non_empty_app_folder_is_rejected_untouched() {
    let f = fx();
    let p = picked(&f);
    std::fs::create_dir_all(p.join("demo")).unwrap();
    std::fs::write(p.join("demo/precious.txt"), b"mine").unwrap();
    let err = go(&f, "1.0.0", Some(&p)).unwrap_err();
    assert!(matches!(err, InstallError::BadFolder(_)), "{err:?}");
    assert_eq!(names(&p.join("demo")), ["precious.txt"]);
    assert!(!f.paths.state_file().exists());
}

#[test]
fn existing_empty_app_folder_is_accepted() {
    let f = fx();
    let p = picked(&f);
    std::fs::create_dir_all(p.join("demo")).unwrap();
    go(&f, "1.0.0", Some(&p)).unwrap();
    assert!(p.join("demo/1.0.0/demo.exe").is_file());
}

#[test]
fn existing_app_folder_with_marker_is_accepted() {
    let f = fx();
    let p = picked(&f);
    std::fs::create_dir_all(p.join("demo")).unwrap();
    std::fs::write(p.join("demo").join(MARKER), b"").unwrap();
    std::fs::write(p.join("demo/old.txt"), b"x").unwrap();
    go(&f, "1.0.0", Some(&p)).unwrap();
    assert!(p.join("demo/1.0.0/demo.exe").is_file());
}

#[test]
fn already_installed_app_ignores_a_new_folder() {
    let f = fx();
    go(&f, "1.0.0", None).unwrap();
    let p = picked(&f);
    go(&f, "1.1.0", Some(&p)).unwrap();
    assert!(!p.exists(), "folder ignored for an installed app");
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.1.0"]);
    assert!(state(&f).locations.is_empty());
}

#[test]
fn update_stays_in_picked_location_and_removes_old_version_but_keeps_marker() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    go(&f, "1.1.0", None).unwrap();
    assert_eq!(names(&p.join("demo")), [MARKER, "1.1.0"]);
    assert_eq!(state(&f).installed.get("demo"), Some(&v("1.1.0")));
    assert_eq!(state(&f).locations.get("demo"), Some(&p));
}

#[test]
fn update_ignores_a_different_folder_when_app_is_in_picked_location() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    let other = f.tmp.join("Other");
    go(&f, "1.1.0", Some(&other)).unwrap();
    assert!(!other.exists());
    assert!(p.join("demo/1.1.0/demo.exe").is_file());
}

// ---- exe_path ----

#[test]
fn exe_path_resolves_in_picked_location() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    let exe = exe_path(&f.paths, &app("demo", "demo.exe"), &v("1.0.0")).unwrap();
    assert_eq!(exe, p.join("demo/1.0.0/demo.exe"));
}

#[test]
fn exe_path_resolves_in_default_location() {
    let f = fx();
    go(&f, "1.0.0", None).unwrap();
    let exe = exe_path(&f.paths, &app("demo", "demo.exe"), &v("1.0.0")).unwrap();
    assert_eq!(exe, f.paths.version_dir("demo", &v("1.0.0")).join("demo.exe"));
}

#[test]
fn exe_path_with_corrupt_state_falls_back_to_default() {
    let f = fx();
    go(&f, "1.0.0", None).unwrap();
    std::fs::write(f.paths.state_file(), b"{not json").unwrap();
    assert!(exe_path(&f.paths, &app("demo", "demo.exe"), &v("1.0.0")).is_ok());
}

#[test]
fn exe_path_for_missing_version_is_not_found() {
    let f = fx();
    let e = exe_path(&f.paths, &app("demo", "demo.exe"), &v("9.9.9")).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
}

// ---- uninstall ----

#[test]
fn uninstall_picked_location_deletes_app_dir_and_state_entries() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    assert!(!p.join("demo").exists());
    assert!(names(&p).is_empty(), "no .remove-demo left: {:?}", names(&p));
    let s = state(&f);
    assert!(s.installed.is_empty() && s.locations.is_empty());
}

#[test]
fn uninstall_default_location_deletes_without_marker() {
    let f = fx();
    go(&f, "1.0.0", None).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    assert!(!f.paths.app_dir("demo").exists());
    assert!(state(&f).installed.is_empty());
}

#[test]
fn uninstall_picked_folder_without_marker_keeps_files_but_drops_state() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    std::fs::remove_file(p.join("demo").join(MARKER)).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    assert!(p.join("demo/1.0.0/demo.exe").is_file(), "files must survive");
    let s = state(&f);
    assert!(s.installed.is_empty() && s.locations.is_empty());
}

#[test]
fn uninstall_when_not_installed_is_ok() {
    let f = fx();
    uninstall(&f.paths, "demo").unwrap();
}

#[test]
fn uninstall_keeps_other_apps_state() {
    let f = fx();
    go(&f, "1.0.0", Some(&picked(&f))).unwrap();
    let mut s = state(&f);
    s.installed.insert("other".into(), v("2.0.0"));
    s.locations.insert("other".into(), PathBuf::from("D:\\Else"));
    s.save(&f.paths.state_file()).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    let s = state(&f);
    assert_eq!(s.installed.keys().collect::<Vec<_>>(), ["other"]);
    assert_eq!(s.locations.keys().collect::<Vec<_>>(), ["other"]);
}

// ---- R-71: folders that would nest inside managed folders ----

fn go_app(f: &Fx, id: &str, version: &str, folder: Option<&Path>) -> Result<(), InstallError> {
    let exe = format!("{id}.exe");
    let z = build_zip(&[Entry::File(&exe, version.as_bytes())]);
    let rel = publish(&f.server, id, version, &z, None);
    install_into(&f.client, &f.paths, &app(id, &exe), &rel, &v(version), folder, &mut |_, _| true)
}

fn assert_bad_folder(r: Result<(), InstallError>) {
    assert!(matches!(r, Err(InstallError::BadFolder(_))), "{r:?}");
}

fn assert_nothing_written_for_demo(f: &Fx, before: &State) {
    assert_eq!(&state(f), before, "state must not change");
    assert!(!state(f).installed.contains_key("demo"));
}

#[test]
fn folder_inside_apps_dir_is_refused_and_writes_nothing() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    let before = state(&f);
    let target = f.paths.apps_dir().join("other");
    let r = go(&f, "1.0.0", Some(&target));
    assert_bad_folder(r);
    assert_nothing_written_for_demo(&f, &before);
    assert_eq!(names(&f.paths.app_dir("other")), ["1.0.0"], "other app untouched");
    assert!(!target.join("demo").exists());
    assert!(!f.paths.app_dir("demo").exists());
}

#[test]
fn folder_inside_apps_dir_that_is_not_an_app_is_refused() {
    let f = fx();
    let target = f.paths.apps_dir().join("x");
    assert_bad_folder(go(&f, "1.0.0", Some(&target)));
    assert!(!target.exists(), "nothing created");
    assert!(!f.paths.state_file().exists());
}

#[test]
fn folder_inside_apps_dir_is_refused_case_insensitively_and_with_forward_slash() {
    let f = fx();
    let upper = PathBuf::from(format!("{}\\X", f.paths.apps_dir().to_string_lossy().to_uppercase()));
    assert_bad_folder(go(&f, "1.0.0", Some(&upper)));
    let fwd = PathBuf::from(format!("{}/x", f.paths.apps_dir().to_string_lossy().replace('\\', "/")));
    assert_bad_folder(go(&f, "1.0.0", Some(&fwd)));
    assert!(!f.paths.state_file().exists());
}

#[test]
fn folder_equal_to_other_app_dir_in_picked_location_is_refused() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    let before = state(&f);
    assert_bad_folder(go(&f, "1.0.0", Some(&p.join("other"))));
    assert_nothing_written_for_demo(&f, &before);
    assert_eq!(names(&p.join("other")), [MARKER, "1.0.0"]);
    assert!(!p.join("other").join("demo").exists());
}

#[test]
fn folder_inside_other_app_version_dir_in_picked_location_is_refused() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    let before = state(&f);
    assert_bad_folder(go(&f, "1.0.0", Some(&p.join("other").join("1.0.0"))));
    assert_nothing_written_for_demo(&f, &before);
    assert_eq!(names(&p.join("other").join("1.0.0")), ["other.exe"]);
}

#[test]
fn skeptic_scenario_demo_into_picked_other_is_refused_end_to_end() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    assert_bad_folder(go(&f, "1.0.0", Some(&p.join("other"))));
    // The other app can still be updated and uninstalled without touching anything of demo's.
    go_app(&f, "other", "1.1.0", None).unwrap();
    assert!(p.join("other/1.1.0/other.exe").is_file());
    uninstall(&f.paths, "other").unwrap();
    assert!(!p.join("other").exists());
}

#[test]
fn skeptic_scenario_demo_into_apps_other_is_refused_end_to_end() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    assert_bad_folder(go(&f, "1.0.0", Some(&f.paths.apps_dir().join("other"))));
    go_app(&f, "other", "1.1.0", None).unwrap();
    assert_eq!(names(&f.paths.app_dir("other")), ["1.1.0"]);
    assert!(!state(&f).installed.contains_key("demo"));
}

#[test]
fn folder_equal_to_other_app_dir_in_apps_is_refused() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    assert_bad_folder(go(&f, "1.0.0", Some(&f.paths.app_dir("other"))));
}

#[test]
fn other_app_dir_comparison_is_case_insensitive_and_slash_agnostic() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    let upper = PathBuf::from(p.join("other").to_string_lossy().to_uppercase());
    assert_bad_folder(go(&f, "1.0.0", Some(&upper)));
    let fwd = PathBuf::from(p.join("other").to_string_lossy().replace('\\', "/"));
    assert_bad_folder(go(&f, "1.0.0", Some(&fwd)));
    assert!(!state(&f).installed.contains_key("demo"));
}

#[test]
fn folder_inside_a_marked_folder_is_refused() {
    let f = fx();
    let marked = f.tmp.join("Marked");
    std::fs::create_dir_all(&marked).unwrap();
    std::fs::write(marked.join(MARKER), b"").unwrap();
    assert_bad_folder(go(&f, "1.0.0", Some(&marked)));
    assert_bad_folder(go(&f, "1.0.0", Some(&marked.join("sub"))));
    assert_bad_folder(go(&f, "1.0.0", Some(&marked.join("sub").join("deeper"))));
    assert_eq!(names(&marked), [MARKER], "nothing written");
    assert!(!f.paths.state_file().exists());
}

#[test]
fn same_base_folder_for_two_apps_is_allowed() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    go(&f, "1.0.0", Some(&p)).unwrap();
    assert!(p.join("other/1.0.0/other.exe").is_file());
    assert!(p.join("demo/1.0.0/demo.exe").is_file());
    let s = state(&f);
    assert_eq!(s.locations.get("demo"), Some(&p));
    assert_eq!(s.locations.get("other"), Some(&p));
}

#[test]
fn folder_equal_to_apps_dir_is_still_allowed_for_a_second_app() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    go(&f, "1.0.0", Some(&f.paths.apps_dir())).unwrap();
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
    assert!(state(&f).locations.is_empty());
}

// ---- R-72: uninstall must not delete a user's `.remove-<id>` ----

#[test]
fn uninstall_leaves_a_preexisting_user_remove_folder_alone() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    std::fs::create_dir_all(p.join(".remove-demo")).unwrap();
    std::fs::write(p.join(".remove-demo/mine.txt"), b"keep").unwrap();
    uninstall(&f.paths, "demo").unwrap();
    assert!(!p.join("demo").exists());
    assert_eq!(std::fs::read(p.join(".remove-demo/mine.txt")).unwrap(), b"keep");
    assert_eq!(names(&p), [".remove-demo"], "no .remove-demo-N leftover: {:?}", names(&p));
}

#[test]
fn uninstall_leaves_no_remove_leftovers_even_with_several_user_remove_folders() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    std::fs::create_dir_all(p.join(".remove-demo")).unwrap();
    std::fs::create_dir_all(p.join(".remove-demo-1")).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    assert_eq!(names(&p), [".remove-demo", ".remove-demo-1"]);
    assert!(state(&f).installed.is_empty());
}

#[test]
fn uninstall_in_apps_dir_leaves_no_remove_leftovers() {
    let f = fx();
    go(&f, "1.0.0", None).unwrap();
    uninstall(&f.paths, "demo").unwrap();
    assert!(names(&f.paths.apps_dir()).iter().all(|n| !n.starts_with(".remove-")));
}

// ---- R-73: cleanup after a failed or cancelled first install ----

fn cancelled(f: &Fx, folder: &Path) -> Result<(), InstallError> {
    let rel = publish(&f.server, "demo", "1.0.0", &zip("1.0.0"), None);
    install_into(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v("1.0.0"), Some(folder), &mut |_, _| false)
}

#[test]
fn cancelled_first_install_into_picked_folder_removes_marker_and_app_dir() {
    let f = fx();
    let p = picked(&f);
    assert!(cancelled(&f, &p).is_err());
    assert!(!p.join("demo").exists(), "left: {:?}", names(&p));
    assert!(!f.paths.state_file().exists() || !state(&f).installed.contains_key("demo"));
    assert!(state_locations_lack_demo(&f));
}

fn state_locations_lack_demo(f: &Fx) -> bool {
    !f.paths.state_file().exists() || !state(f).locations.contains_key("demo")
}

#[test]
fn cancelled_install_into_dir_already_marked_keeps_the_marker() {
    let f = fx();
    let p = picked(&f);
    std::fs::create_dir_all(p.join("demo")).unwrap();
    std::fs::write(p.join("demo").join(MARKER), b"").unwrap();
    assert!(cancelled(&f, &p).is_err());
    assert!(p.join("demo").join(MARKER).is_file());
}

#[test]
fn cancelled_install_into_preexisting_empty_dir_deletes_no_user_content() {
    let f = fx();
    let p = picked(&f);
    std::fs::create_dir_all(p.join("demo")).unwrap();
    assert!(cancelled(&f, &p).is_err());
    // The empty dir may be removed or kept; the marker must be gone either way.
    assert!(!p.join("demo").join(MARKER).exists());
    assert!(names(&p.join("demo")).is_empty());
}

#[test]
fn failed_first_install_with_bad_checksum_removes_marker_and_dir() {
    let f = fx();
    let p = picked(&f);
    let rel = publish(&f.server, "demo", "1.0.0", &zip("1.0.0"), Some("0".repeat(64).as_str()));
    let r = install_into(&f.client, &f.paths, &app("demo", "demo.exe"), &rel, &v("1.0.0"), Some(&p), &mut |_, _| true);
    assert!(r.is_err());
    assert!(!p.join("demo").exists(), "left: {:?}", names(&p.join("demo")));
}

// ---- R-74a: uninstall_keeping ----

#[test]
fn uninstall_keeping_returns_none_when_folder_deleted() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    assert_eq!(uninstall_keeping(&f.paths, "demo").unwrap(), None);
    assert!(!p.join("demo").exists());
}

#[test]
fn uninstall_keeping_returns_none_in_default_location() {
    let f = fx();
    go(&f, "1.0.0", None).unwrap();
    assert_eq!(uninstall_keeping(&f.paths, "demo").unwrap(), None);
    assert!(!f.paths.app_dir("demo").exists());
}

#[test]
fn uninstall_keeping_returns_none_when_nothing_installed() {
    let f = fx();
    assert_eq!(uninstall_keeping(&f.paths, "demo").unwrap(), None);
}

#[test]
fn uninstall_keeping_returns_the_dir_when_marker_is_missing() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    std::fs::remove_file(p.join("demo").join(MARKER)).unwrap();
    assert_eq!(uninstall_keeping(&f.paths, "demo").unwrap(), Some(p.join("demo")));
    assert!(p.join("demo/1.0.0/demo.exe").is_file());
    let s = state(&f);
    assert!(s.installed.is_empty() && s.locations.is_empty());
}

#[test]
fn uninstall_keeping_returns_none_when_picked_folder_already_gone() {
    let f = fx();
    let p = picked(&f);
    go(&f, "1.0.0", Some(&p)).unwrap();
    std::fs::remove_dir_all(p.join("demo")).unwrap();
    assert_eq!(uninstall_keeping(&f.paths, "demo").unwrap(), None);
    assert!(state(&f).installed.is_empty());
}

// ---- S-21: only our own folders are cleaned after an update ----

fn user_stuff_survives_update(base: Option<&Path>) {
    let f = fx();
    go(&f, "1.0.0", base).unwrap();
    let dir = match base {
        Some(b) => b.join("demo"),
        None => f.paths.app_dir("demo"),
    };
    std::fs::create_dir_all(dir.join("mods")).unwrap();
    std::fs::write(dir.join("mods/a.txt"), b"mod").unwrap();
    std::fs::write(dir.join("notes.txt"), b"note").unwrap();
    std::fs::create_dir_all(dir.join("0.9.0")).unwrap();
    std::fs::create_dir_all(dir.join(".staging-abc")).unwrap();
    std::fs::create_dir_all(dir.join(".old-abc")).unwrap();
    go(&f, "1.1.0", None).unwrap();
    assert_eq!(std::fs::read(dir.join("mods/a.txt")).unwrap(), b"mod");
    assert_eq!(std::fs::read(dir.join("notes.txt")).unwrap(), b"note");
    assert!(dir.join("1.1.0/demo.exe").is_file());
    assert!(!dir.join("1.0.0").exists(), "old version removed");
    assert!(!dir.join("0.9.0").exists(), "other semver dir removed");
    assert!(!dir.join(".staging-abc").exists());
    assert!(!dir.join(".old-abc").exists());
}

#[test]
fn update_keeps_user_folder_and_file_in_default_location() {
    user_stuff_survives_update(None);
}

#[test]
fn update_keeps_user_folder_and_file_in_picked_location() {
    let tmp = TempDir::new("s21");
    user_stuff_survives_update(Some(&tmp.join("Picked")));
}

// ---- R-79: folders are compared as the real folders ----

/// `other` must still be intact and fully manageable after a refused install of `demo`.
fn other_still_works(f: &Fx, other_dir: &Path) {
    assert_eq!(names(other_dir).iter().filter(|n| *n == "demo").count(), 0, "demo written into other");
    assert!(other_dir.join("1.0.0/other.exe").is_file(), "other intact: {:?}", names(other_dir));
    assert!(!state(f).installed.contains_key("demo"));
    go_app(f, "other", "1.1.0", None).unwrap();
    assert!(other_dir.join("1.1.0/other.exe").is_file());
    assert!(!other_dir.join("1.0.0").exists());
    uninstall(&f.paths, "other").unwrap();
    assert!(!other_dir.exists());
}

fn mklink_junction(link: &Path, target: &Path) -> bool {
    std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn dotdot(root: &Path, to: &Path) -> PathBuf {
    // <root>\x\..\<to relative to root>
    let rel = to.strip_prefix(root).unwrap();
    root.join("x").join("..").join(rel)
}

fn verbatim(p: &Path) -> PathBuf {
    PathBuf::from(format!(r"\\?\{}", p.display()))
}

#[test]
fn dotdot_path_to_other_app_in_apps_is_refused() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    let target = dotdot(f.paths.root(), &f.paths.app_dir("other"));
    let before = state(&f);
    assert_bad_folder(go(&f, "1.0.0", Some(&target)));
    assert_eq!(state(&f), before);
    assert!(!f.paths.app_dir("demo").exists());
    other_still_works(&f, &f.paths.app_dir("other"));
}

#[test]
fn dotdot_path_that_leaves_apps_dir_inside_is_refused_even_if_target_missing() {
    let f = fx();
    let target = f.paths.apps_dir().join("a").join("..").join("b");
    assert_bad_folder(go(&f, "1.0.0", Some(&target)));
    assert!(!f.paths.state_file().exists());
}

#[test]
fn verbatim_path_to_other_app_in_apps_is_refused() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    let before = state(&f);
    assert_bad_folder(go(&f, "1.0.0", Some(&verbatim(&f.paths.app_dir("other")))));
    assert_eq!(state(&f), before);
    other_still_works(&f, &f.paths.app_dir("other"));
}

#[test]
fn verbatim_path_to_apps_dir_is_the_default_location() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    go(&f, "1.0.0", Some(&verbatim(&f.paths.apps_dir()))).unwrap();
    assert!(state(&f).locations.is_empty());
    assert_eq!(names(&f.paths.app_dir("demo")), ["1.0.0"]);
}

#[test]
fn junction_to_other_app_in_apps_is_refused() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    std::fs::create_dir_all(f.tmp.join("")).unwrap();
    let j = f.tmp.join("J");
    if !mklink_junction(&j, &f.paths.app_dir("other")) {
        eprintln!("mklink /J unavailable; skipping");
        return;
    }
    let before = state(&f);
    assert_bad_folder(go(&f, "1.0.0", Some(&j)));
    assert_bad_folder(go(&f, "1.0.0", Some(&j.join("sub"))));
    assert_eq!(state(&f), before);
    other_still_works(&f, &f.paths.app_dir("other"));
    // remove the junction itself, not its (already gone) target
    let _ = std::fs::remove_dir(&j);
}

#[test]
fn dotdot_path_to_other_app_in_picked_location_is_refused() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    let before = state(&f);
    let target = dotdot(&f.tmp.join(""), &p.join("other"));
    assert_bad_folder(go(&f, "1.0.0", Some(&target)));
    assert_eq!(state(&f), before);
    assert_eq!(names(&p), ["other"]);
    other_still_works(&f, &p.join("other"));
}

#[test]
fn verbatim_path_to_other_app_in_picked_location_is_refused() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    let before = state(&f);
    assert_bad_folder(go(&f, "1.0.0", Some(&verbatim(&p.join("other")))));
    assert_eq!(state(&f), before);
    other_still_works(&f, &p.join("other"));
}

#[test]
fn junction_to_other_app_in_picked_location_is_refused() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", Some(&p)).unwrap();
    let j = f.tmp.join("J2");
    if !mklink_junction(&j, &p.join("other")) {
        eprintln!("mklink /J unavailable; skipping");
        return;
    }
    let before = state(&f);
    assert_bad_folder(go(&f, "1.0.0", Some(&j)));
    assert_eq!(state(&f), before);
    other_still_works(&f, &p.join("other"));
    let _ = std::fs::remove_dir(&j);
}

#[test]
fn dot_containing_path_to_a_fine_folder_is_accepted_and_recorded_as_given() {
    let f = fx();
    let p = picked(&f);
    let given = p.join(".").join("sub").join("..");
    go(&f, "1.0.0", Some(&given)).unwrap();
    assert!(p.join("demo/1.0.0/demo.exe").is_file());
    // ASSUMPTION: the folder is recorded as given (unresolved).
    assert_eq!(state(&f).locations.get("demo"), Some(&given));
    let exe = exe_path(&f.paths, &app("demo", "demo.exe"), &v("1.0.0")).unwrap();
    assert!(exe.is_file());
    uninstall(&f.paths, "demo").unwrap();
    assert!(!p.join("demo").exists());
}

// ---- Extra: `<folder>\<id>` must not be or contain apps_dir ----

#[test]
fn app_whose_dir_would_be_apps_dir_is_refused() {
    let f = fx();
    let before_exists = f.paths.apps_dir().exists();
    let r = go_app(&f, "apps", "1.0.0", Some(f.paths.root()));
    assert_bad_folder(r);
    assert!(!state(&f).installed.contains_key("apps"));
    assert_eq!(f.paths.apps_dir().exists(), before_exists);
    assert!(!f.paths.apps_dir().join(MARKER).exists());
    assert!(!f.paths.root().join("apps").join(MARKER).exists());
}

#[test]
fn app_whose_dir_would_be_apps_dir_is_refused_even_with_other_apps_installed() {
    let f = fx();
    go_app(&f, "other", "1.0.0", None).unwrap();
    assert_bad_folder(go_app(&f, "apps", "1.0.0", Some(f.paths.root())));
    assert!(f.paths.app_dir("other").join("1.0.0/other.exe").is_file());
    assert!(!f.paths.apps_dir().join(MARKER).exists());
}

// ---- R-80: failed first install removes the whole claimed folder ----

fn set_readonly(p: &Path, ro: bool) {
    let mut perm = std::fs::metadata(p).unwrap().permissions();
    perm.set_readonly(ro);
    std::fs::set_permissions(p, perm).unwrap();
}

struct Unlock(PathBuf);
#[allow(clippy::permissions_set_readonly_false)] // Windows-only project: this just clears the read-only attribute.
impl Drop for Unlock {
    fn drop(&mut self) {
        if let Ok(m) = std::fs::metadata(&self.0) {
            let mut perm = m.permissions();
            perm.set_readonly(false);
            let _ = std::fs::set_permissions(&self.0, perm);
        }
    }
}

#[test]
fn failed_state_save_after_swap_removes_claimed_dir_and_retry_succeeds() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", None).unwrap(); // creates state.json
    let sf = f.paths.state_file();
    let _guard = Unlock(sf.clone());
    set_readonly(&sf, true);
    let r = go(&f, "1.0.0", Some(&p));
    assert!(r.is_err(), "state save should fail while read-only");
    assert!(!p.join("demo").exists(), "claimed dir left behind: {:?}", names(&p.join("demo")));
    set_readonly(&sf, false);
    assert!(!state(&f).installed.contains_key("demo"));
    go(&f, "1.0.0", Some(&p)).unwrap();
    assert!(p.join("demo/1.0.0/demo.exe").is_file());
    assert_eq!(state(&f).locations.get("demo"), Some(&p));
}

#[test]
fn failed_install_into_preexisting_marked_dir_does_not_remove_it() {
    let f = fx();
    let p = picked(&f);
    go_app(&f, "other", "1.0.0", None).unwrap();
    std::fs::create_dir_all(p.join("demo")).unwrap();
    std::fs::write(p.join("demo").join(MARKER), b"").unwrap();
    std::fs::write(p.join("demo/keep.txt"), b"keep").unwrap();
    let sf = f.paths.state_file();
    let _guard = Unlock(sf.clone());
    set_readonly(&sf, true);
    assert!(go(&f, "1.0.0", Some(&p)).is_err());
    set_readonly(&sf, false);
    assert!(p.join("demo").join(MARKER).is_file());
    assert_eq!(std::fs::read(p.join("demo/keep.txt")).unwrap(), b"keep");
}

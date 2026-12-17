mod common;

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

use common::{TempDir, app};
use semver::Version;
use suite_core::AppEntry;
use suite_native::paths::Paths;
use suite_native::shortcuts::{
    APPS_FOLDER, LAUNCHER_LINK, Link, OLD_LAUNCHER_LINK, ensure_launcher_with, file_name, file_name_with_id, sync_with,
    write_links,
};
use suite_native::state::State;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

/// A fake writer: creates the .lnk files (content = target) and records every batch.
/// Links whose file name contains one of `fail_on` fail (`"*"` fails all).
#[derive(Default)]
struct Fake {
    calls: RefCell<Vec<Vec<Link>>>,
    fail_on: Vec<String>,
}

impl Fake {
    fn failing() -> Self {
        Self { fail_on: vec!["*".into()], ..Self::default() }
    }

    fn failing_on(name: &str) -> Self {
        Self { fail_on: vec![name.into()], ..Self::default() }
    }

    fn write(&self, links: &[Link]) -> Vec<io::Result<()>> {
        self.calls.borrow_mut().push(links.to_vec());
        links
            .iter()
            .map(|l| {
                let file = l.lnk.file_name().unwrap().to_string_lossy().into_owned();
                if self.fail_on.iter().any(|f| f == "*" || file.contains(f.as_str())) {
                    return Err(io::Error::other("boom"));
                }
                std::fs::create_dir_all(l.lnk.parent().unwrap())?;
                std::fs::write(&l.lnk, l.target.to_string_lossy().as_bytes())
            })
            .collect()
    }

    fn count(&self) -> usize {
        self.calls.borrow().len()
    }

    fn written(&self) -> Vec<Link> {
        self.calls.borrow().iter().flatten().cloned().collect()
    }
}

struct Env {
    _tmp: TempDir,
    paths: Paths,
}

fn env(label: &str) -> Env {
    let tmp = TempDir::new(label);
    let paths = Paths::at(tmp.join("AppSuite"));
    Env { _tmp: tmp, paths }
}

fn named(id: &str, name: &str) -> AppEntry {
    let mut a = app(id, &format!("{id}.exe"));
    a.name = name.to_owned();
    a
}

fn folder(paths: &Paths) -> PathBuf {
    paths.start_menu_dir().join(APPS_FOLDER)
}

/// Marks `id` installed at `version` and creates its exe.
fn install_fake(paths: &Paths, state: &mut State, id: &str, version: &str) -> PathBuf {
    state.installed.insert(id.to_owned(), v(version));
    let dir = state.version_dir(paths, id, &v(version));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(format!("{id}.exe"));
    std::fs::write(&exe, b"x").unwrap();
    state.save(&paths.state_file()).unwrap();
    exe
}

fn sync(e: &Env, apps: &[AppEntry], fake: &Fake) -> io::Result<()> {
    sync_with(&e.paths, apps, &|l| fake.write(l))
}

fn lnk_names(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut n: Vec<_> = rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}

// ---------- file_name ----------

#[test]
fn file_name_appends_lnk() {
    assert_eq!(file_name("BitBurrow", "bb"), "BitBurrow.lnk");
}

#[test]
fn file_name_drops_forbidden_characters() {
    assert_eq!(file_name("a<b>c:d\"e/f\\g|h?i*j", "id"), "abcdefghij.lnk");
}

#[test]
fn file_name_drops_control_characters() {
    assert_eq!(file_name("a\tb\nc", "id"), "abc.lnk");
}

#[test]
fn file_name_trims_trailing_dots_and_spaces() {
    assert_eq!(file_name("  My App. . ", "id"), "My App.lnk");
}

#[test]
fn file_name_falls_back_to_id_when_empty() {
    assert_eq!(file_name("", "demo"), "demo.lnk");
    assert_eq!(file_name("  ...  ", "demo"), "demo.lnk");
    assert_eq!(file_name("<>:", "demo"), "demo.lnk");
}

#[test]
fn file_name_falls_back_to_id_for_reserved_device_names() {
    for n in ["CON", "con", "PRN", "Aux", "NUL", "COM1", "lpt9", "nul.txt"] {
        assert_eq!(file_name(n, "demo"), "demo.lnk", "{n}");
    }
}

#[test]
fn file_name_keeps_names_that_only_resemble_reserved_ones() {
    assert_eq!(file_name("Console", "id"), "Console.lnk");
    assert_eq!(file_name("COM10", "id"), "COM10.lnk");
    assert_eq!(file_name("COM", "id"), "COM.lnk");
}

#[test]
fn file_name_caps_length_at_80_chars() {
    let long = "a".repeat(200);
    assert_eq!(file_name(&long, "id"), format!("{}.lnk", "a".repeat(80)));
}

#[test]
fn file_name_counts_chars_not_bytes() {
    let long = "é".repeat(100);
    assert_eq!(file_name(&long, "id"), format!("{}.lnk", "é".repeat(80)));
}

// ---------- sync_with ----------

#[test]
fn sync_creates_shortcut_for_installed_app() {
    let e = env("sc-create");
    let mut st = State::default();
    let exe = install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo App")], &fake).unwrap();
    let lnk = folder(&e.paths).join("Demo App.lnk");
    assert!(lnk.is_file());
    let w = fake.written();
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].lnk, lnk);
    assert_eq!(w[0].target, exe);
    assert_eq!(w[0].dir, exe.parent().unwrap());
    assert!(e.paths.shortcuts_file().is_file());
}

#[test]
fn sync_with_nothing_installed_writes_nothing_and_makes_no_folder() {
    let e = env("sc-empty");
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo")], &fake).unwrap();
    assert_eq!(fake.count(), 0);
    assert!(!folder(&e.paths).exists());
}

#[test]
fn sync_second_run_does_not_call_writer() {
    let e = env("sc-idem");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let apps = [named("demo", "Demo")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    sync(&e, &apps, &fake).unwrap();
    assert_eq!(fake.count(), 1);
}

#[test]
fn sync_repoints_shortcut_after_update() {
    let e = env("sc-update");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let apps = [named("demo", "Demo")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    let new_exe = install_fake(&e.paths, &mut st, "demo", "1.1.0");
    sync(&e, &apps, &fake).unwrap();
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.written()[1].target, new_exe);
    assert_eq!(std::fs::read_to_string(folder(&e.paths).join("Demo.lnk")).unwrap(), new_exe.to_string_lossy());
}

#[test]
fn sync_rewrites_shortcut_whose_file_went_missing() {
    let e = env("sc-missing");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let apps = [named("demo", "Demo")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    std::fs::remove_file(folder(&e.paths).join("Demo.lnk")).unwrap();
    sync(&e, &apps, &fake).unwrap();
    assert_eq!(fake.count(), 2);
    assert!(folder(&e.paths).join("Demo.lnk").is_file());
}

#[test]
fn sync_writes_only_the_new_app_when_another_is_current() {
    let e = env("sc-only-new");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    let apps = [named("a", "Alpha"), named("b", "Beta")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    install_fake(&e.paths, &mut st, "b", "1.0.0");
    sync(&e, &apps, &fake).unwrap();
    let calls = fake.calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].len(), 1);
    assert!(calls[1][0].lnk.ends_with("Beta.lnk"));
}

#[test]
fn sync_skips_setup_installed_apps() {
    let e = env("sc-setup");
    let mut st = State::default();
    let setup_dir = e.paths.root().join("pf").join("demo");
    std::fs::create_dir_all(&setup_dir).unwrap();
    std::fs::write(setup_dir.join("demo.exe"), b"x").unwrap();
    st.installed.insert("demo".into(), v("1.0.0"));
    st.setups.insert("demo".into(), setup_dir);
    st.save(&e.paths.state_file()).unwrap();
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo")], &fake).unwrap();
    assert_eq!(fake.count(), 0);
    assert!(!folder(&e.paths).exists());
}

#[test]
fn sync_names_second_same_named_app_with_its_id() {
    let e = env("sc-dup");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    install_fake(&e.paths, &mut st, "b", "1.0.0");
    let fake = Fake::default();
    sync(&e, &[named("a", "Same"), named("b", "same")], &fake).unwrap();
    assert_eq!(lnk_names(&folder(&e.paths)), vec!["Same.lnk".to_owned(), "same (b).lnk".to_owned()]);
}

#[test]
fn sync_uses_the_app_location_for_apps_in_a_chosen_folder() {
    let e = env("sc-loc");
    let mut st = State::default();
    let base = e.paths.root().join("custom");
    st.locations.insert("demo".into(), base.clone());
    let exe = install_fake(&e.paths, &mut st, "demo", "2.0.0");
    assert!(exe.starts_with(&base));
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo")], &fake).unwrap();
    assert_eq!(fake.written()[0].target, exe);
}

#[test]
fn sync_skips_app_whose_exe_cannot_be_found() {
    let e = env("sc-noexe");
    let mut st = State::default();
    let exe = install_fake(&e.paths, &mut st, "demo", "1.0.0");
    std::fs::remove_file(exe).unwrap();
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo")], &fake).unwrap();
    assert_eq!(fake.count(), 0);
}

#[test]
fn sync_deletes_shortcut_of_uninstalled_app_and_removes_empty_folder() {
    let e = env("sc-uninst");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let apps = [named("demo", "Demo")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    st.installed.clear();
    st.save(&e.paths.state_file()).unwrap();
    sync(&e, &apps, &fake).unwrap();
    assert!(!folder(&e.paths).exists());
}

#[test]
fn sync_keeps_folder_when_other_shortcuts_remain() {
    let e = env("sc-uninst2");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    install_fake(&e.paths, &mut st, "b", "1.0.0");
    let apps = [named("a", "Alpha"), named("b", "Beta")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    st.installed.remove("a");
    st.save(&e.paths.state_file()).unwrap();
    sync(&e, &apps, &fake).unwrap();
    assert_eq!(lnk_names(&folder(&e.paths)), vec!["Beta.lnk".to_owned()]);
}

#[test]
fn sync_never_deletes_files_it_did_not_record() {
    let e = env("sc-foreign");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let apps = [named("demo", "Demo")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    let mine = folder(&e.paths).join("Mine.lnk");
    std::fs::write(&mine, b"user").unwrap();
    st.installed.clear();
    st.save(&e.paths.state_file()).unwrap();
    sync(&e, &apps, &fake).unwrap();
    assert!(mine.is_file());
    assert!(folder(&e.paths).is_dir(), "non-empty folder stays");
    assert!(!folder(&e.paths).join("Demo.lnk").exists());
}

#[test]
fn sync_does_not_delete_a_recorded_path_outside_the_apps_folder() {
    let e = env("sc-outside");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let victim = e.paths.root().join("victim.lnk");
    std::fs::write(&victim, b"keep").unwrap();
    let json = serde_json::json!({"apps": {"gone": {"lnk": victim, "target": "x.exe"}}});
    std::fs::write(e.paths.shortcuts_file(), json.to_string()).unwrap();
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo")], &fake).unwrap();
    assert!(victim.is_file());
}

#[test]
fn sync_does_not_delete_a_recorded_non_lnk_file() {
    let e = env("sc-nonlnk");
    let st = State::default();
    st.save(&e.paths.state_file()).unwrap();
    let f = folder(&e.paths);
    std::fs::create_dir_all(&f).unwrap();
    let victim = f.join("notes.txt");
    std::fs::write(&victim, b"keep").unwrap();
    let json = serde_json::json!({"apps": {"gone": {"lnk": victim, "target": "x.exe"}}});
    std::fs::write(e.paths.shortcuts_file(), json.to_string()).unwrap();
    sync(&e, &[], &Fake::default()).unwrap();
    assert!(victim.is_file());
}

#[test]
fn sync_renamed_app_replaces_old_shortcut() {
    let e = env("sc-rename");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let fake = Fake::default();
    sync(&e, &[named("demo", "Old")], &fake).unwrap();
    sync(&e, &[named("demo", "New")], &fake).unwrap();
    assert_eq!(lnk_names(&folder(&e.paths)), vec!["New.lnk".to_owned()]);
}

#[test]
fn sync_keeps_shortcut_of_installed_app_dropped_from_catalog() {
    let e = env("sc-dropped");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo")], &fake).unwrap();
    sync(&e, &[], &fake).unwrap();
    assert!(folder(&e.paths).join("Demo.lnk").is_file());
    // still kept (and not rewritten) on the sync after that
    sync(&e, &[], &fake).unwrap();
    assert!(folder(&e.paths).join("Demo.lnk").is_file());
    assert_eq!(fake.count(), 1);
    // and removed once the app is uninstalled
    st.installed.clear();
    st.save(&e.paths.state_file()).unwrap();
    sync(&e, &[], &fake).unwrap();
    assert!(!folder(&e.paths).exists());
}

#[test]
fn sync_failing_writer_returns_err_and_retries_next_time() {
    let e = env("sc-fail");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let apps = [named("demo", "Demo")];
    let bad = Fake::failing();
    assert!(sync(&e, &apps, &bad).is_err());
    let rec = std::fs::read_to_string(e.paths.shortcuts_file()).unwrap();
    assert!(!rec.contains("Demo.lnk"), "failed link must not be recorded: {rec}");
    let good = Fake::default();
    sync(&e, &apps, &good).unwrap();
    assert_eq!(good.count(), 1);
}

#[test]
fn sync_failing_writer_still_keeps_records_of_current_shortcuts() {
    let e = env("sc-fail-partial");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    let apps = [named("a", "Alpha"), named("b", "Beta")];
    let ok = Fake::default();
    sync(&e, &apps, &ok).unwrap();
    install_fake(&e.paths, &mut st, "b", "1.0.0");
    assert!(sync(&e, &apps, &Fake::failing()).is_err());
    let again = Fake::default();
    sync(&e, &apps, &again).unwrap();
    let w = again.written();
    assert_eq!(w.len(), 1, "only Beta is retried: {w:?}");
    assert!(w[0].lnk.ends_with("Beta.lnk"));
}

#[test]
fn sync_corrupt_shortcuts_json_is_treated_as_empty() {
    let e = env("sc-corrupt-rec");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    std::fs::write(e.paths.shortcuts_file(), b"{ not json").unwrap();
    let fake = Fake::default();
    sync(&e, &[named("demo", "Demo")], &fake).unwrap();
    assert_eq!(fake.count(), 1);
    let rec: serde_json::Value = serde_json::from_slice(&std::fs::read(e.paths.shortcuts_file()).unwrap()).unwrap();
    assert!(rec["apps"]["demo"].is_object());
}

#[test]
fn sync_corrupt_state_json_errors_and_deletes_nothing() {
    let e = env("sc-corrupt-state");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "demo", "1.0.0");
    let apps = [named("demo", "Demo")];
    let fake = Fake::default();
    sync(&e, &apps, &fake).unwrap();
    std::fs::write(e.paths.state_file(), b"garbage").unwrap();
    assert!(sync(&e, &apps, &fake).is_err());
    assert!(folder(&e.paths).join("Demo.lnk").is_file());
    assert_eq!(fake.count(), 1);
}

// ---------- ensure_launcher_with ----------

struct Launcher {
    e: Env,
    exe: PathBuf,
    common: PathBuf,
}

fn launcher(label: &str, with_uninstaller: bool) -> Launcher {
    let e = env(label);
    let dir = e.paths.root().join("install");
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("forge-launcher.exe");
    std::fs::write(&exe, b"x").unwrap();
    if with_uninstaller {
        std::fs::write(dir.join("unins000.exe"), b"x").unwrap();
    }
    let common = e.paths.root().join("common");
    std::fs::create_dir_all(&common).unwrap();
    Launcher { e, exe, common }
}

fn ensure(l: &Launcher, fake: &Fake) -> io::Result<()> {
    ensure_launcher_with(&l.e.paths, Some(&l.common), &l.exe, &|x| fake.write(x))
}

fn own_lnk(l: &Launcher) -> PathBuf {
    l.e.paths.start_menu_dir().join(LAUNCHER_LINK)
}

#[test]
fn launcher_does_nothing_without_uninstaller() {
    let l = launcher("ln-nounins", false);
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    assert_eq!(fake.count(), 0);
    assert!(!own_lnk(&l).exists());
}

#[test]
fn launcher_writes_shortcut_and_removes_old_name() {
    let l = launcher("ln-write", true);
    let old = l.e.paths.start_menu_dir().join(OLD_LAUNCHER_LINK);
    std::fs::create_dir_all(l.e.paths.start_menu_dir()).unwrap();
    std::fs::write(&old, b"old").unwrap();
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    assert!(own_lnk(&l).is_file());
    assert!(!old.exists());
    let w = fake.written();
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].target, l.exe);
    assert_eq!(w[0].dir, l.exe.parent().unwrap());
}

#[test]
fn launcher_second_run_does_not_write_again() {
    let l = launcher("ln-idem", true);
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    ensure(&l, &fake).unwrap();
    assert_eq!(fake.count(), 1);
}

#[test]
fn launcher_rewrites_when_exe_path_changed() {
    let l = launcher("ln-moved", true);
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    let dir2 = l.e.paths.root().join("install2");
    std::fs::create_dir_all(&dir2).unwrap();
    std::fs::write(dir2.join("unins000.exe"), b"x").unwrap();
    let exe2 = dir2.join("forge-launcher.exe");
    std::fs::write(&exe2, b"x").unwrap();
    ensure_launcher_with(&l.e.paths, Some(&l.common), &exe2, &|x| fake.write(x)).unwrap();
    assert_eq!(fake.count(), 2);
    assert_eq!(fake.written()[1].target, exe2);
}

#[test]
fn launcher_rewrites_when_shortcut_file_went_missing() {
    let l = launcher("ln-gone", true);
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    std::fs::remove_file(own_lnk(&l)).unwrap();
    ensure(&l, &fake).unwrap();
    assert_eq!(fake.count(), 2);
}

#[test]
fn launcher_installer_shortcut_present_means_nothing_written() {
    let l = launcher("ln-common", true);
    std::fs::write(l.common.join(LAUNCHER_LINK), b"inno").unwrap();
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    assert_eq!(fake.count(), 0);
    assert!(!own_lnk(&l).exists());
}

#[test]
fn launcher_removes_own_earlier_shortcut_once_installer_one_exists() {
    let l = launcher("ln-dedupe", true);
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    assert!(own_lnk(&l).is_file());
    std::fs::write(l.common.join(LAUNCHER_LINK), b"inno").unwrap();
    ensure(&l, &fake).unwrap();
    assert!(!own_lnk(&l).exists());
    assert!(l.common.join(LAUNCHER_LINK).is_file());
    // record is dropped: a later run with the installer's link gone writes ours again
    std::fs::remove_file(l.common.join(LAUNCHER_LINK)).unwrap();
    ensure(&l, &fake).unwrap();
    assert!(own_lnk(&l).is_file());
}

#[test]
fn launcher_leaves_unrecorded_shortcut_of_same_name_alone() {
    let l = launcher("ln-foreign", true);
    std::fs::create_dir_all(l.e.paths.start_menu_dir()).unwrap();
    std::fs::write(own_lnk(&l), b"user's").unwrap();
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    assert_eq!(fake.count(), 0);
    assert_eq!(std::fs::read(own_lnk(&l)).unwrap(), b"user's");
}

#[test]
fn launcher_unrecorded_shortcut_not_deleted_when_installer_one_exists() {
    let l = launcher("ln-foreign2", true);
    std::fs::create_dir_all(l.e.paths.start_menu_dir()).unwrap();
    std::fs::write(own_lnk(&l), b"user's").unwrap();
    std::fs::write(l.common.join(LAUNCHER_LINK), b"inno").unwrap();
    ensure(&l, &Fake::default()).unwrap();
    assert!(own_lnk(&l).is_file());
}

#[test]
fn launcher_without_common_dir_still_writes() {
    let l = launcher("ln-nocommon", true);
    let fake = Fake::default();
    ensure_launcher_with(&l.e.paths, None, &l.exe, &|x| fake.write(x)).unwrap();
    assert_eq!(fake.count(), 1);
}

#[test]
fn launcher_failing_writer_errs_and_is_not_recorded() {
    let l = launcher("ln-fail", true);
    let old = l.e.paths.start_menu_dir().join(OLD_LAUNCHER_LINK);
    std::fs::create_dir_all(l.e.paths.start_menu_dir()).unwrap();
    std::fs::write(&old, b"old").unwrap();
    assert!(ensure(&l, &Fake::failing()).is_err());
    assert!(old.is_file(), "old shortcut stays until the new one exists");
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    assert_eq!(fake.count(), 1);
}

#[test]
fn launcher_and_apps_records_do_not_clobber_each_other() {
    let l = launcher("ln-shared", true);
    let mut st = State::default();
    install_fake(&l.e.paths, &mut st, "demo", "1.0.0");
    let fake = Fake::default();
    ensure(&l, &fake).unwrap();
    sync(&l.e, &[named("demo", "Demo")], &fake).unwrap();
    ensure(&l, &fake).unwrap();
    sync(&l.e, &[named("demo", "Demo")], &fake).unwrap();
    assert_eq!(fake.count(), 2, "both records survive the other's save");
}

// ---------- file_name_with_id ----------

#[test]
fn file_name_with_id_appends_the_id() {
    assert_eq!(file_name_with_id("Demo", "d1"), "Demo (d1).lnk");
}

#[test]
fn file_name_with_id_cuts_the_name_so_the_id_survives() {
    let f = file_name_with_id(&"a".repeat(85), "b");
    assert_eq!(f, format!("{} (b).lnk", "a".repeat(76)));
    let base = f.strip_suffix(".lnk").unwrap();
    assert_eq!(base.chars().count(), 80);
    let f = file_name_with_id(&"a".repeat(200), "abcdefghij");
    assert!(f.ends_with(" (abcdefghij).lnk"));
    assert_eq!(f.strip_suffix(".lnk").unwrap().chars().count(), 80);
}

#[test]
fn file_name_with_id_trims_trailing_space_and_dots_of_the_cut_name() {
    let name = format!("{} {}", "x".repeat(75), "y".repeat(20));
    assert_eq!(file_name_with_id(&name, "b"), format!("{} (b).lnk", "x".repeat(75)));
    let name = format!("{}..{}", "x".repeat(74), "y".repeat(20));
    assert_eq!(file_name_with_id(&name, "b"), format!("{} (b).lnk", "x".repeat(74)));
}

#[test]
fn file_name_with_id_sanitizes_the_name() {
    assert_eq!(file_name_with_id("a:b", "id"), "ab (id).lnk");
    assert_eq!(file_name_with_id("CON", "id"), "id (id).lnk");
}

#[test]
fn sync_two_same_named_85_char_apps_get_different_files() {
    let e = env("sc-long-dup");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    install_fake(&e.paths, &mut st, "b", "1.0.0");
    let name = "n".repeat(85);
    let fake = Fake::default();
    sync(&e, &[named("a", &name), named("b", &name)], &fake).unwrap();
    let names = lnk_names(&folder(&e.paths));
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&format!("{}.lnk", "n".repeat(80))));
    assert!(names.contains(&format!("{} (b).lnk", "n".repeat(76))));
}

// ---------- sync_with: failures keep records, dropped-app names ----------

fn recorded(e: &Env) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(e.paths.shortcuts_file()).unwrap()).unwrap()
}

#[test]
fn sync_failed_update_keeps_the_old_record_then_repoints_then_deletes() {
    let e = env("sc-r100");
    let mut st = State::default();
    let old_exe = install_fake(&e.paths, &mut st, "a", "1.0.0");
    let apps = [named("a", "Alpha")];
    sync(&e, &apps, &Fake::default()).unwrap();
    let new_exe = install_fake(&e.paths, &mut st, "a", "2.0.0");
    assert!(sync(&e, &apps, &Fake::failing()).is_err());
    let rec = recorded(&e);
    assert_eq!(rec["apps"]["a"]["target"], serde_json::json!(old_exe));
    assert!(folder(&e.paths).join("Alpha.lnk").is_file());

    let good = Fake::default();
    sync(&e, &apps, &good).unwrap();
    assert_eq!(good.written()[0].target, new_exe);
    assert_eq!(recorded(&e)["apps"]["a"]["target"], serde_json::json!(new_exe));

    st.installed.clear();
    st.save(&e.paths.state_file()).unwrap();
    sync(&e, &apps, &Fake::default()).unwrap();
    assert!(!folder(&e.paths).exists());
}

#[test]
fn sync_failed_rename_keeps_the_old_shortcut_and_record() {
    let e = env("sc-r100-rename");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    sync(&e, &[named("a", "Old")], &Fake::default()).unwrap();
    assert!(sync(&e, &[named("a", "New")], &Fake::failing()).is_err());
    assert!(recorded(&e)["apps"]["a"]["lnk"].as_str().unwrap().ends_with("Old.lnk"));
    assert!(folder(&e.paths).join("Old.lnk").is_file(), "old file stays after a failed rename");
    // the retry then moves it over
    sync(&e, &[named("a", "New")], &Fake::default()).unwrap();
    assert!(!folder(&e.paths).join("Old.lnk").exists());
    assert_eq!(lnk_names(&folder(&e.paths)), vec!["New.lnk".to_owned()]);
}

#[test]
fn sync_partial_failure_returns_err_but_records_the_successes() {
    let e = env("sc-partial");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    install_fake(&e.paths, &mut st, "b", "1.0.0");
    let apps = [named("a", "Alpha"), named("b", "Beta")];
    let fake = Fake::failing_on("Beta");
    assert!(sync(&e, &apps, &fake).is_err());
    let rec = recorded(&e);
    assert!(rec["apps"]["a"].is_object());
    assert!(rec["apps"]["b"].is_null());
    let again = Fake::default();
    sync(&e, &apps, &again).unwrap();
    assert_eq!(again.written().len(), 1);
    assert!(again.written()[0].lnk.ends_with("Beta.lnk"));
}

#[test]
fn sync_writer_returning_too_few_results_is_an_error() {
    let e = env("sc-short");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    let r = sync_with(&e.paths, &[named("a", "Alpha")], &|_| Vec::new());
    assert!(r.is_err());
    assert!(recorded(&e)["apps"]["a"].is_null());
}

#[test]
fn sync_dropped_app_keeps_its_name_so_a_new_app_gets_the_id_suffix() {
    let e = env("sc-r101");
    let mut st = State::default();
    let z_exe = install_fake(&e.paths, &mut st, "z", "1.0.0");
    sync(&e, &[named("z", "X")], &Fake::default()).unwrap();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    let fake = Fake::default();
    // z is dropped from the catalog; a is new and wants the same name
    sync(&e, &[named("a", "X")], &fake).unwrap();
    let w = fake.written();
    assert_eq!(w.len(), 1);
    assert!(w[0].lnk.ends_with("X (a).lnk"), "{:?}", w[0].lnk);
    assert_eq!(std::fs::read_to_string(folder(&e.paths).join("X.lnk")).unwrap(), z_exe.to_string_lossy());

    // uninstalling a must not delete z's X.lnk
    st.installed.remove("a");
    st.save(&e.paths.state_file()).unwrap();
    sync(&e, &[named("a", "X")], &Fake::default()).unwrap();
    assert!(folder(&e.paths).join("X.lnk").is_file());
    assert!(!folder(&e.paths).join("X (a).lnk").exists());
}

#[test]
fn sync_dropped_app_name_is_matched_case_insensitively() {
    let e = env("sc-r101-case");
    let mut st = State::default();
    install_fake(&e.paths, &mut st, "z", "1.0.0");
    sync(&e, &[named("z", "Xy")], &Fake::default()).unwrap();
    install_fake(&e.paths, &mut st, "a", "1.0.0");
    let fake = Fake::default();
    sync(&e, &[named("a", "xY")], &fake).unwrap();
    assert!(fake.written()[0].lnk.ends_with("xY (a).lnk"));
}

// ---------- write_links (real) ----------

fn link(t: &TempDir, lnk: &str, target: &Path, dir: &Path) -> Link {
    Link { lnk: t.join(lnk), target: target.to_path_buf(), dir: dir.to_path_buf() }
}

fn left_over(dir: &Path) -> Vec<String> {
    lnk_names(dir).into_iter().filter(|n| n.starts_with("~forge-")).collect()
}

#[test]
fn write_links_empty_is_empty() {
    assert!(write_links(&[]).is_empty());
}

#[test]
fn write_links_rejects_pipe_in_any_path() {
    let t = TempDir::new("wl-pipe");
    let ok = t.join("a.lnk");
    let target = t.join("t.exe");
    let dir = t.path().to_path_buf();
    let bar = |p: &Path| PathBuf::from(format!("{}|x", p.display()));
    for l in [
        Link { lnk: bar(&ok), target: target.clone(), dir: dir.clone() },
        Link { lnk: ok.clone(), target: bar(&target), dir: dir.clone() },
        Link { lnk: ok.clone(), target: target.clone(), dir: bar(&dir) },
    ] {
        let r = write_links(&[l]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].as_ref().unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }
    assert!(!ok.exists());
    assert!(left_over(t.path()).is_empty());
}

#[test]
fn write_links_rejects_line_breaks() {
    let t = TempDir::new("wl-nl");
    let l = Link {
        lnk: PathBuf::from(format!("{}\nx.lnk", t.path().display())),
        target: t.join("t.exe"),
        dir: t.path().to_path_buf(),
    };
    let r = write_links(&[l]);
    assert_eq!(r[0].as_ref().unwrap_err().kind(), io::ErrorKind::InvalidInput);
}

/// True when the shortcut at `lnk` points at `target` and starts in `dir`; compared inside
/// PowerShell (strings reach it through env vars as UTF-16), because console output is mangled.
#[cfg(windows)]
fn points_at(lnk: &Path, target: &Path, dir: &Path) -> bool {
    let ps = Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script = "$f = Split-Path -Parent $env:CHK_LNK; $n = Split-Path -Leaf $env:CHK_LNK; \
        $l = (New-Object -ComObject Shell.Application).NameSpace($f).ParseName($n).GetLink; \
        [Console]::Out.WriteLine((($l.Path -eq $env:CHK_TARGET) -and ($l.WorkingDirectory -eq $env:CHK_DIR)).ToString())";
    let out = std::process::Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("CHK_LNK", lnk)
        .env("CHK_TARGET", target)
        .env("CHK_DIR", dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim() == "True"
}

#[cfg(windows)]
#[test]
fn write_links_creates_a_real_shortcut_with_target_and_working_dir() {
    let t = TempDir::new("wl-real");
    let target = t.join("My App.exe");
    std::fs::write(&target, b"x").unwrap();
    let r = write_links(&[link(&t, "My App.lnk", &target, t.path())]);
    assert!(r[0].is_ok(), "{r:?}");
    assert!(t.join("My App.lnk").is_file());
    assert!(points_at(&t.join("My App.lnk"), &target, t.path()));
    assert!(left_over(t.path()).is_empty());
}

#[cfg(windows)]
#[test]
fn write_links_handles_unicode_link_names() {
    let t = TempDir::new("wl-uni-name");
    let target = t.join("app.exe");
    std::fs::write(&target, b"x").unwrap();
    for name in ["日本語.lnk", "Ελληνικά.lnk", "Smile \u{1F600}.lnk"] {
        let r = write_links(&[link(&t, name, &target, t.path())]);
        assert!(r[0].is_ok(), "{name}: {r:?}");
        assert!(t.join(name).is_file(), "{name}");
        assert!(points_at(&t.join(name), &target, t.path()), "{name}");
    }
    assert!(left_over(t.path()).is_empty());
}

#[cfg(windows)]
#[test]
fn write_links_handles_unicode_target_and_working_dir() {
    let t = TempDir::new("wl-uni-target");
    let dir = t.join("Ελληνικά 日本 \u{1F600}");
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("εφαρμογή.exe");
    std::fs::write(&target, b"x").unwrap();
    let r = write_links(&[link(&t, "plain.lnk", &target, &dir)]);
    assert!(r[0].is_ok(), "{r:?}");
    assert!(points_at(&t.join("plain.lnk"), &target, &dir));
}

#[cfg(windows)]
#[test]
fn write_links_handles_a_unicode_lnk_folder() {
    let t = TempDir::new("wl-uni-folder");
    let folder_path = t.join("Μενού 日本");
    std::fs::create_dir_all(&folder_path).unwrap();
    let target = t.join("t.exe");
    std::fs::write(&target, b"x").unwrap();
    let lnk = folder_path.join("a.lnk");
    let r = write_links(&[Link { lnk: lnk.clone(), target: target.clone(), dir: t.path().to_path_buf() }]);
    assert!(r[0].is_ok(), "{r:?}");
    assert!(points_at(&lnk, &target, t.path()));
}

#[cfg(windows)]
#[test]
fn write_links_writes_several_and_replaces_existing() {
    let t = TempDir::new("wl-multi");
    let target = t.join("t.exe");
    let target2 = t.join("t2.exe");
    std::fs::write(&target, b"x").unwrap();
    std::fs::write(&target2, b"x").unwrap();
    let r = write_links(&[link(&t, "a.lnk", &target, t.path()), link(&t, "b.lnk", &target, t.path())]);
    assert!(r.iter().all(|x| x.is_ok()), "{r:?}");
    let r = write_links(&[link(&t, "a.lnk", &target2, t.path())]);
    assert!(r[0].is_ok(), "{r:?}");
    assert!(points_at(&t.join("a.lnk"), &target2, t.path()));
    assert!(points_at(&t.join("b.lnk"), &target, t.path()));
    assert!(left_over(t.path()).is_empty());
}

#[cfg(windows)]
#[test]
fn write_links_mixed_batch_gives_err_then_ok() {
    let t = TempDir::new("wl-mixed");
    let target = t.join("t.exe");
    std::fs::write(&target, b"x").unwrap();
    let bad = Link {
        lnk: t.join("bad.lnk"),
        target: PathBuf::from(format!("{}|x", target.display())),
        dir: t.path().to_path_buf(),
    };
    let r = write_links(&[bad, link(&t, "good.lnk", &target, t.path())]);
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].as_ref().unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert!(r[1].is_ok(), "{r:?}");
    assert!(!t.join("bad.lnk").exists());
    assert!(points_at(&t.join("good.lnk"), &target, t.path()));
}

#[cfg(windows)]
#[test]
fn write_links_fails_when_the_lnk_folder_does_not_exist() {
    let t = TempDir::new("wl-nodir");
    let target = t.join("t.exe");
    std::fs::write(&target, b"x").unwrap();
    let l = Link { lnk: t.join("nope").join("a.lnk"), target, dir: t.path().to_path_buf() };
    assert!(write_links(&[l])[0].is_err());
}

#[cfg(windows)]
#[test]
fn write_links_removes_leftover_temporary_blanks() {
    let t = TempDir::new("wl-leftover");
    let target = t.join("t.exe");
    std::fs::write(&target, b"x").unwrap();
    std::fs::write(t.join("~forge-1-0.lnk"), b"junk").unwrap();
    std::fs::write(t.join("keep.lnk"), b"mine").unwrap();
    let r = write_links(&[link(&t, "a.lnk", &target, t.path())]);
    assert!(r[0].is_ok(), "{r:?}");
    assert!(left_over(t.path()).is_empty());
    assert!(t.join("keep.lnk").is_file(), "only ~forge-* files are cleaned");
}

#[cfg(windows)]
#[test]
fn write_links_failed_link_leaves_the_existing_shortcut_untouched() {
    let t = TempDir::new("wl-keep");
    let target = t.join("t.exe");
    std::fs::write(&target, b"x").unwrap();
    let existing = t.join("a.lnk");
    std::fs::write(&existing, b"previous content").unwrap();
    // A directory sitting on the temporary name makes writing the blank fail.
    let tmp_dir = t.join(&format!("~forge-{}-0.lnk", std::process::id()));
    std::fs::create_dir(&tmp_dir).unwrap();
    let r = write_links(&[link(&t, "a.lnk", &target, t.path())]);
    assert!(r[0].is_err());
    assert_eq!(std::fs::read(&existing).unwrap(), b"previous content");
}

#[test]
fn sync_swapped_names_in_one_sync_keep_the_reused_name() {
    let e = env("sc-r105-swap");
    let mut st = State::default();
    let a_exe = install_fake(&e.paths, &mut st, "a", "1.0.0");
    let b_exe = install_fake(&e.paths, &mut st, "b", "1.0.0");
    sync(&e, &[named("a", "X"), named("b", "Z")], &Fake::default()).unwrap();
    sync(&e, &[named("a", "Y"), named("b", "X")], &Fake::default()).unwrap();
    let f = folder(&e.paths);
    assert_eq!(lnk_names(&f), vec!["X.lnk".to_owned(), "Y.lnk".to_owned()]);
    assert_eq!(std::fs::read_to_string(f.join("X.lnk")).unwrap(), b_exe.to_string_lossy());
    assert_eq!(std::fs::read_to_string(f.join("Y.lnk")).unwrap(), a_exe.to_string_lossy());
    let rec = recorded(&e);
    assert!(rec["apps"]["a"]["lnk"].as_str().unwrap().ends_with("Y.lnk"));
    assert!(rec["apps"]["b"]["lnk"].as_str().unwrap().ends_with("X.lnk"));
}

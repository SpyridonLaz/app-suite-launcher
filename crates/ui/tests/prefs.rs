use semver::Version;
use suite_native::ReleaseInfo;
use suite_ui::model::{Job, LibraryPrefs, Row, display_order, updatable_count};
use suite_ui::queue::InstallQueue;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn rel(version: &str, installable: bool, prerelease: bool) -> ReleaseInfo {
    ReleaseInfo {
        version: v(version),
        published: "Dec 12, 2026".into(),
        notes: String::new(),
        prerelease,
        installable,
        asset: installable.then(|| format!("a-{version}-win-x64.zip")),
        size: 0,
        issue: (!installable).then(|| "no Windows package".to_owned()),
    }
}

/// A row whose releases are known: `latest` (if any) is the only, installable, stable release.
fn row(id: &str, name: &str, installed: Option<&str>, latest: Option<&str>) -> Row {
    let repo = suite_core::Repo { owner: "o".into(), name: "n".into() };
    let mut app = suite_core::AppEntry::from_repo(repo, suite_core::Rgb([0x11, 0x22, 0x33])).unwrap();
    app.id = id.to_owned();
    app.name = name.to_owned();
    app.publisher = "P".to_owned();
    app.exe = Some("a.exe".to_owned());
    let mut r = Row::new(app, installed.map(v));
    r.set_releases(Ok(latest.map(|l| vec![rel(l, true, false)]).unwrap_or_default()));
    r
}

fn rows() -> Vec<Row> {
    ["a", "b", "c", "d"].iter().map(|id| row(id, &format!("App {id}"), None, None)).collect()
}

// ---- LibraryPrefs ----

#[test]
fn defaults_are_empty() {
    let p = LibraryPrefs::default();
    assert!(!p.is_pinned("a") && !p.is_hidden("a"));
    assert!(p.pinned.is_empty() && p.hidden.is_empty() && p.launch_args.is_empty());
}

#[test]
fn deserialises_empty_and_partial_state() {
    let p: LibraryPrefs = serde_json::from_str("{}").unwrap();
    assert_eq!(p, LibraryPrefs::default());
    let p: LibraryPrefs = serde_json::from_str(r#"{"pinned":["a"]}"#).unwrap();
    assert!(p.is_pinned("a"));
    assert!(p.hidden.is_empty() && p.launch_args.is_empty());
    let p: LibraryPrefs = serde_json::from_str(r#"{"launch_args":{"a":"--x"}}"#).unwrap();
    assert_eq!(p.launch_args.get("a").map(String::as_str), Some("--x"));
}

#[test]
fn serde_roundtrip() {
    let mut p = LibraryPrefs::default();
    p.toggle_pin("a");
    p.toggle_hidden("b");
    p.set_launch_args("a", "--x 1");
    let back: LibraryPrefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back, p);
}

#[test]
fn toggle_pin_returns_new_state() {
    let mut p = LibraryPrefs::default();
    assert!(p.toggle_pin("a"));
    assert!(p.is_pinned("a"));
    assert!(!p.toggle_pin("a"));
    assert!(!p.is_pinned("a"));
    assert!(p.pinned.is_empty());
}

#[test]
fn toggle_hidden_returns_true_when_now_hidden() {
    let mut p = LibraryPrefs::default();
    assert!(p.toggle_hidden("a"));
    assert!(p.is_hidden("a"));
    assert!(!p.toggle_hidden("a"));
    assert!(!p.is_hidden("a"));
}

#[test]
fn pin_and_hidden_are_independent() {
    let mut p = LibraryPrefs::default();
    p.toggle_pin("a");
    assert!(!p.is_hidden("a"));
    p.toggle_hidden("b");
    assert!(!p.is_pinned("b"));
}

#[test]
fn set_launch_args_trims_and_blank_removes() {
    let mut p = LibraryPrefs::default();
    p.set_launch_args("a", "  --fast  ");
    assert_eq!(p.launch_args["a"], "--fast");
    p.set_launch_args("a", "--slow");
    assert_eq!(p.launch_args["a"], "--slow");
    p.set_launch_args("a", "   \t");
    assert!(!p.launch_args.contains_key("a"));
    p.set_launch_args("never-set", "");
    assert!(p.launch_args.is_empty());
}

#[test]
fn hidden_count_only_counts_existing_rows() {
    let rows = rows();
    let mut p = LibraryPrefs::default();
    assert_eq!(p.hidden_count(&rows), 0);
    p.toggle_hidden("a");
    p.toggle_hidden("c");
    p.toggle_hidden("gone");
    assert_eq!(p.hidden_count(&rows), 2);
    assert_eq!(p.hidden_count(&[]), 0);
}

// ---- display_order ----

#[test]
fn default_order_is_catalog_order() {
    assert_eq!(display_order(&rows(), &LibraryPrefs::default(), false, ""), [0, 1, 2, 3]);
}

#[test]
fn pinned_first_in_catalog_order_not_pin_order() {
    let mut p = LibraryPrefs::default();
    p.toggle_pin("d");
    p.toggle_pin("b");
    assert_eq!(display_order(&rows(), &p, false, ""), [1, 3, 0, 2]);
}

#[test]
fn hidden_dropped_unless_show_hidden() {
    let mut p = LibraryPrefs::default();
    p.toggle_hidden("b");
    assert_eq!(display_order(&rows(), &p, false, ""), [0, 2, 3]);
    assert_eq!(display_order(&rows(), &p, true, ""), [0, 1, 2, 3]);
}

#[test]
fn pinned_and_hidden_not_shown_unless_show_hidden() {
    let mut p = LibraryPrefs::default();
    p.toggle_pin("c");
    p.toggle_hidden("c");
    assert_eq!(display_order(&rows(), &p, false, ""), [0, 1, 3]);
    assert_eq!(display_order(&rows(), &p, true, ""), [2, 0, 1, 3]);
}

#[test]
fn query_filters_and_keeps_grouping() {
    let mut p = LibraryPrefs::default();
    p.toggle_pin("d");
    assert_eq!(display_order(&rows(), &p, false, "app c"), [2]);
    assert_eq!(display_order(&rows(), &p, false, "APP"), [3, 0, 1, 2]);
    assert!(display_order(&rows(), &p, false, "zzz").is_empty());
    assert_eq!(display_order(&rows(), &p, false, "   "), [3, 0, 1, 2]);
}

#[test]
fn query_does_not_reveal_hidden() {
    let mut p = LibraryPrefs::default();
    p.toggle_hidden("a");
    assert!(display_order(&rows(), &p, false, "app a").is_empty());
    assert_eq!(display_order(&rows(), &p, true, "app a"), [0]);
}

#[test]
fn display_order_empty_rows() {
    assert!(display_order(&[], &LibraryPrefs::default(), true, "").is_empty());
}

// ---- reinstall (the same version pushed again) ----

fn installed_rows() -> Vec<Row> {
    let mut rows = vec![
        row("a", "A", Some("1.0.0"), Some("2.0.0")),
        row("b", "B", Some("1.0.0"), Some("1.0.0")),
        row("c", "C", None, Some("1.0.0")),
        row("d", "D", Some("3.0.0"), None),
    ];
    // "a" also still offers its installed 1.0.0.
    rows[0].set_releases(Ok(vec![rel("2.0.0", true, false), rel("1.0.0", true, false)]));
    // "d" offers its installed version although it is not the newest stable one.
    rows[3].set_releases(Ok(vec![rel("3.0.0", true, true)]));
    rows
}

fn job(rows: &[Row], id: &str) -> Option<Job> {
    rows.iter().find(|r| r.app.id == id).unwrap().job
}

#[test]
fn reinstall_of_current_version_is_queued() {
    let mut rows = installed_rows();
    let mut q = InstallQueue::default();
    assert!(q.push(&mut rows, "b", v("1.0.0")));
    assert_eq!(job(&rows, "b"), Some(Job::Waiting));
    assert_eq!(q.pump(&mut rows), Some(("b".to_owned(), v("1.0.0"))));
    assert_eq!(job(&rows, "b"), Some(Job::Running { progress: 0.0 }));
}

#[test]
fn reinstall_of_a_prerelease_only_app_is_offered() {
    let mut rows = installed_rows();
    let mut q = InstallQueue::default();
    // Schema 2: a pre-release-only app offers it as the preview `latest`.
    assert_eq!(rows[3].latest, Some(v("3.0.0")));
    assert!(rows[3].preview);
    assert!(q.push(&mut rows, "d", v("3.0.0")));
}

#[test]
fn reinstall_of_a_version_that_is_not_offered_is_refused() {
    let mut rows = installed_rows();
    let mut q = InstallQueue::default();
    assert!(!q.push(&mut rows, "b", v("0.9.0")));
    assert!(!q.push(&mut rows, "c", v("2.0.0")));
    assert!(q.is_empty());
}

#[test]
fn reinstall_rejects_already_queued_and_job_rows() {
    let mut rows = installed_rows();
    let mut q = InstallQueue::default();
    assert!(q.push(&mut rows, "b", v("1.0.0")));
    assert!(!q.push(&mut rows, "b", v("1.0.0")));
    assert!(q.push(&mut rows, "a", v("2.0.0")));
    assert!(!q.push(&mut rows, "a", v("1.0.0")));
}

#[test]
fn finished_reinstall_leaves_the_row_for_the_backend_to_update() {
    // The queue itself never touches `installed`; the UI does that on the Installed event.
    let mut rows = installed_rows();
    let mut q = InstallQueue::default();
    assert!(q.push(&mut rows, "a", v("1.0.0")));
    q.pump(&mut rows);
    assert!(q.finish(&mut rows, "a"));
    assert_eq!(rows[0].installed, Some(v("1.0.0")));
    assert_eq!(rows[0].job, None);
    assert_eq!(updatable_count(&rows), 1, "still updatable afterwards");
    assert!(q.is_empty());
}

#[test]
fn mixed_queue_runs_in_order_and_cancel_of_waiting_keeps_the_rest() {
    let mut rows = installed_rows();
    let mut q = InstallQueue::default();
    q.push(&mut rows, "b", v("1.0.0"));
    q.push(&mut rows, "d", v("3.0.0"));
    q.push(&mut rows, "c", v("1.0.0"));
    assert_eq!(q.pump(&mut rows).map(|j| j.0), Some("b".to_owned()));
    q.cancel(&mut rows, "d");
    assert_eq!(job(&rows, "d"), None);
    assert!(q.finish(&mut rows, "b"));
    assert_eq!(q.pump(&mut rows).map(|j| j.0), Some("c".to_owned()));
    assert!(q.push(&mut rows, "b", v("1.0.0")), "can requeue after finishing");
}

// ---- a queued row that vanished from the catalog ----

#[test]
fn retain_known_drops_an_unstarted_front_job_whose_app_left() {
    let mut rows = vec![row("a", "A", None, Some("1.0.0")), row("b", "B", None, Some("2.0.0"))];
    let mut q = InstallQueue::default();
    assert!(q.push(&mut rows, "a", v("1.0.0")));
    assert!(q.push(&mut rows, "b", v("2.0.0")));
    // The caller now hands over rows without "a"; nothing has started yet.
    q.retain_known(&rows[1..]);
    assert_eq!(q.len(), 1);
    assert_eq!(q.pump(&mut rows[1..]).map(|j| j.0), Some("b".to_owned()));
}

#[test]
fn retain_known_keeps_the_running_job_even_if_its_app_left() {
    let mut rows = vec![row("a", "A", None, Some("1.0.0")), row("b", "B", None, Some("2.0.0"))];
    let mut q = InstallQueue::default();
    q.push(&mut rows, "a", v("1.0.0"));
    q.push(&mut rows, "b", v("2.0.0"));
    assert_eq!(q.pump(&mut rows).map(|j| j.0), Some("a".to_owned()));
    let rest = &mut rows[1..];
    q.retain_known(rest);
    assert_eq!(q.len(), 2, "the running job is kept even though its app left");
    assert_eq!(q.running(), Some("a"));
    assert!(q.finish(&mut [], "a"));
    assert_eq!(q.pump(rest).map(|j| j.0), Some("b".to_owned()));
}

#[test]
fn retain_known_drops_a_waiting_job_for_a_vanished_app() {
    let mut rows = vec![row("a", "A", None, Some("1.0.0")), row("b", "B", None, Some("2.0.0"))];
    let mut q = InstallQueue::default();
    q.push(&mut rows, "a", v("1.0.0"));
    q.push(&mut rows, "b", v("2.0.0"));
    q.pump(&mut rows);
    q.retain_known(&rows[..1]);
    assert_eq!(q.len(), 1);
    assert_eq!(q.running(), Some("a"));
}

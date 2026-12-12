use semver::Version;
use suite_core::Catalog;
use suite_ui::mock::SimulatedQueue;
use suite_ui::model::{Job, LibraryPrefs, Row, display_order, updatable_count};

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn row(id: &str, name: &str, installed: Option<&str>, latest: Option<&str>) -> Row {
    let json = format!(
        r##"{{"schema":1,"apps":[{{"id":"{id}","name":"{name}","repo":"o/n","publisher":"P","color":"#112233","exe":"a.exe"}}]}}"##
    );
    let app = Catalog::parse_unverified(json.as_bytes()).unwrap().apps.remove(0);
    Row { app, installed: installed.map(v), latest: latest.map(v), released: String::new(), job: None }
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

// ---- reinstall ----

fn installed_rows() -> Vec<Row> {
    vec![
        row("a", "A", Some("1.0.0"), Some("2.0.0")),
        row("b", "B", Some("1.0.0"), Some("1.0.0")),
        row("c", "C", None, Some("1.0.0")),
        row("d", "D", Some("3.0.0"), None),
    ]
}

fn job(rows: &[Row], id: &str) -> Option<Job> {
    rows.iter().find(|r| r.app.id == id).unwrap().job
}

#[test]
fn reinstall_allowed_only_when_installed() {
    let mut rows = installed_rows();
    let mut q = SimulatedQueue::default();
    assert!(!q.enqueue_reinstall(&mut rows, "c"), "not installed");
    assert!(!q.enqueue_reinstall(&mut rows, "zzz"), "unknown");
    assert!(q.is_empty());
    assert!(q.enqueue_reinstall(&mut rows, "b"), "installed and current");
    assert!(q.enqueue_reinstall(&mut rows, "d"), "installed, no release");
    assert_eq!(job(&rows, "b"), Some(Job::Running { progress: 0.0 }));
    assert_eq!(job(&rows, "d"), Some(Job::Waiting));
}

#[test]
fn reinstall_rejects_already_queued_and_job_rows() {
    let mut rows = installed_rows();
    let mut q = SimulatedQueue::default();
    assert!(q.enqueue_reinstall(&mut rows, "b"));
    assert!(!q.enqueue_reinstall(&mut rows, "b"));
    assert!(q.enqueue(&mut rows, "a"));
    assert!(!q.enqueue_reinstall(&mut rows, "a"));
    assert!(!q.enqueue(&mut rows, "b"));
}

#[test]
fn reinstall_keeps_installed_version_on_finish() {
    let mut rows = installed_rows();
    rows[0].latest = Some(v("2.0.0"));
    let mut q = SimulatedQueue::default();
    assert!(q.enqueue_reinstall(&mut rows, "a"));
    assert!(!q.tick(&mut rows, 10.0, 1.0));
    assert_eq!(rows[0].installed, Some(v("1.0.0")), "not bumped to latest");
    assert_eq!(rows[0].job, None);
    assert_eq!(updatable_count(&rows), 1, "still updatable afterwards");
    assert!(q.is_empty());
}

#[test]
fn reinstall_progress_and_next_job_starts() {
    let mut rows = installed_rows();
    let mut q = SimulatedQueue::default();
    q.enqueue_reinstall(&mut rows, "b");
    q.enqueue(&mut rows, "c");
    assert!(q.tick(&mut rows, 0.5, 1.0));
    assert_eq!(job(&rows, "b"), Some(Job::Running { progress: 0.5 }));
    assert_eq!(job(&rows, "c"), Some(Job::Waiting));
    assert!(q.tick(&mut rows, 0.5, 1.0));
    assert_eq!(job(&rows, "b"), None);
    assert_eq!(job(&rows, "c"), Some(Job::Running { progress: 0.0 }));
    assert!(!q.tick(&mut rows, 1.0, 1.0));
    assert_eq!(rows[2].installed, Some(v("1.0.0")));
}

#[test]
fn normal_job_then_reinstall_mixed_queue() {
    let mut rows = installed_rows();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    q.enqueue_reinstall(&mut rows, "d");
    q.tick(&mut rows, 1.0, 1.0);
    assert_eq!(rows[0].installed, Some(v("2.0.0")), "normal enqueue still bumps");
    assert_eq!(job(&rows, "d"), Some(Job::Running { progress: 0.0 }));
    q.tick(&mut rows, 1.0, 1.0);
    assert_eq!(rows[3].installed, Some(v("3.0.0")));
    assert!(q.is_empty());
}

#[test]
fn cancel_reinstall_running_and_waiting() {
    let mut rows = installed_rows();
    let mut q = SimulatedQueue::default();
    q.enqueue_reinstall(&mut rows, "b");
    q.enqueue_reinstall(&mut rows, "d");
    q.enqueue(&mut rows, "c");
    q.cancel(&mut rows, "d");
    assert_eq!(job(&rows, "d"), None);
    assert_eq!(job(&rows, "b"), Some(Job::Running { progress: 0.0 }));
    q.cancel(&mut rows, "b");
    assert_eq!(job(&rows, "c"), Some(Job::Running { progress: 0.0 }));
    assert!(q.enqueue_reinstall(&mut rows, "b"), "can requeue after cancel");
    assert_eq!(rows[1].installed, Some(v("1.0.0")));
}

// ---- tick when the queued row vanished (R-9) ----

#[test]
fn tick_skips_a_vanished_front_row_and_starts_the_next() {
    let mut rows = vec![row("a", "A", None, Some("1.0.0")), row("b", "B", None, Some("2.0.0"))];
    let mut q = SimulatedQueue::default();
    assert!(q.enqueue(&mut rows, "a"));
    assert!(q.enqueue(&mut rows, "b"));
    // The caller now hands over rows without "a".
    let rest = &mut rows[1..];
    assert!(q.tick(rest, 0.1, 1.0), "b is still queued");
    assert_eq!(rest[0].job, Some(Job::Running { progress: 0.0 }), "b started");
    assert!(!q.tick(rest, 5.0, 1.0));
    assert_eq!(rest[0].installed, Some(v("2.0.0")));
    assert!(q.is_empty());
}

#[test]
fn tick_with_only_a_vanished_row_empties_the_queue() {
    let mut rows = vec![row("a", "A", None, Some("1.0.0"))];
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    assert!(!q.tick(&mut [], 1.0, 1.0));
    assert!(q.is_empty());
}

use semver::Version;
use suite_core::Catalog;
use suite_ui::mock::{self, SimulatedQueue};
use suite_ui::model::{Job, Row, Status, updatable_count};

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn row(id: &str, installed: Option<&str>, latest: Option<&str>) -> Row {
    let json = format!(
        r##"{{"schema":1,"apps":[{{"id":"{id}","name":"Notepad AI","tagline":"Smart Notes","repo":"o/n","publisher":"Acme Labs","color":"#112233","exe":"a.exe"}}]}}"##
    );
    let app = Catalog::parse_unverified(json.as_bytes()).unwrap().apps.remove(0);
    Row { app, installed: installed.map(v), latest: latest.map(v), released: String::new(), job: None }
}

// ---- Row ----

#[test]
fn status_from_versions() {
    assert_eq!(row("a", None, None).status(), Status::Unavailable);
    assert_eq!(row("a", None, Some("1.0.0")).status(), Status::NotInstalled);
    assert_eq!(row("a", Some("1.0.0"), Some("1.0.0")).status(), Status::Installed);
    assert_eq!(row("a", Some("1.0.0"), Some("1.1.0")).status(), Status::UpdateAvailable);
    assert_eq!(row("a", Some("2.0.0"), Some("1.1.0")).status(), Status::Installed);
    assert_eq!(row("a", Some("1.0.0"), None).status(), Status::Installed);
}

#[test]
fn status_job_wins() {
    let mut r = row("a", Some("1.0.0"), Some("1.1.0"));
    r.job = Some(Job::Waiting);
    assert_eq!(r.status(), Status::Waiting);
    r.job = Some(Job::Running { progress: 0.25 });
    assert_eq!(r.status(), Status::Installing(0.25));
    let mut u = row("a", None, None);
    u.job = Some(Job::Waiting);
    assert_eq!(u.status(), Status::Waiting);
}

#[test]
fn can_queue_rules() {
    assert!(row("a", None, Some("1.0.0")).can_queue());
    assert!(row("a", Some("1.0.0"), Some("1.1.0")).can_queue());
    assert!(!row("a", None, None).can_queue());
    assert!(!row("a", Some("1.0.0"), Some("1.0.0")).can_queue());
    assert!(!row("a", Some("1.0.0"), None).can_queue());
    for job in [Job::Waiting, Job::Running { progress: 0.0 }] {
        let mut r = row("a", None, Some("1.0.0"));
        r.job = Some(job);
        assert!(!r.can_queue());
    }
}

#[test]
fn matches_name_tagline_publisher_case_insensitive() {
    let r = row("a", None, None);
    for q in ["notepad", "NOTEPAD AI", "smart", "sMaRt NoTes", "acme", "LABS", "pad a"] {
        assert!(r.matches(q), "{q}");
    }
    for q in ["zzz", "a.exe", "o/n", "112233", "notepadai"] {
        assert!(!r.matches(q), "{q}");
    }
}

#[test]
fn matches_empty_or_whitespace_matches_all() {
    let r = row("a", None, None);
    assert!(r.matches(""));
    assert!(r.matches("   \t"));
}

#[test]
fn matches_trims_query() {
    assert!(row("a", None, None).matches("  acme  "));
}

#[test]
fn updatable_count_counts_only_idle_updates() {
    let mut running = row("c", Some("1.0.0"), Some("2.0.0"));
    running.job = Some(Job::Running { progress: 0.5 });
    let rows = vec![
        row("a", Some("1.0.0"), Some("1.1.0")),
        row("b", Some("1.0.0"), Some("1.0.0")),
        running,
        row("d", None, Some("1.0.0")),
        row("e", Some("1.0.0"), Some("3.0.0")),
    ];
    assert_eq!(updatable_count(&rows), 2);
    assert_eq!(updatable_count(&[]), 0);
}

// ---- mock ----

#[test]
fn mock_catalog_has_no_skipped_rows() {
    let c = Catalog::parse_unverified(include_bytes!("../src/mock_catalog.json")).unwrap();
    assert!(c.skipped.is_empty(), "{:?}", c.skipped);
    assert_eq!(mock::rows().len(), c.apps.len());
}

#[test]
fn mock_rows_cover_all_states() {
    let rows = mock::rows();
    assert!(rows.iter().all(|r| r.job.is_none()));
    let has = |s: Status| rows.iter().any(|r| r.status() == s);
    assert!(has(Status::Unavailable));
    assert!(has(Status::NotInstalled));
    assert!(has(Status::Installed));
    assert!(has(Status::UpdateAvailable));
    assert!(updatable_count(&rows) >= 2);
}

// ---- queue ----

fn four() -> Vec<Row> {
    vec![
        row("a", None, Some("1.0.0")),
        row("b", Some("1.0.0"), Some("2.0.0")),
        row("c", None, Some("3.0.0")),
        row("d", Some("1.0.0"), Some("1.0.0")),
    ]
}

fn job(rows: &[Row], id: &str) -> Option<Job> {
    rows.iter().find(|r| r.app.id == id).unwrap().job
}

#[test]
fn first_runs_later_wait() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    assert!(q.is_empty());
    assert!(q.enqueue(&mut rows, "a"));
    assert!(q.enqueue(&mut rows, "b"));
    assert!(!q.is_empty());
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.0 }));
    assert_eq!(job(&rows, "b"), Some(Job::Waiting));
}

#[test]
fn enqueue_rejects_duplicate_unknown_and_unqueueable() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    assert!(q.enqueue(&mut rows, "a"));
    assert!(!q.enqueue(&mut rows, "a"));
    assert!(!q.enqueue(&mut rows, "zzz"));
    assert!(!q.enqueue(&mut rows, "d"));
    assert_eq!(job(&rows, "d"), None);
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.0 }));
}

#[test]
fn tick_on_empty_queue_returns_false() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    assert!(!q.tick(&mut rows, 1.0, 1.0));
}

#[test]
fn tick_advances_only_front() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    q.enqueue(&mut rows, "b");
    assert!(q.tick(&mut rows, 0.5, 0.5));
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.25 }));
    assert_eq!(job(&rows, "b"), Some(Job::Waiting));
}

#[test]
fn tick_finishes_and_starts_next() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    q.enqueue(&mut rows, "b");
    assert!(q.tick(&mut rows, 1.0, 1.0));
    assert_eq!(rows[0].installed, Some(v("1.0.0")));
    assert_eq!(rows[0].job, None);
    assert_eq!(rows[0].status(), Status::Installed);
    assert_eq!(job(&rows, "b"), Some(Job::Running { progress: 0.0 }));
    assert!(!q.tick(&mut rows, 10.0, 1.0));
    assert_eq!(rows[1].installed, Some(v("2.0.0")));
    assert!(q.is_empty());
    assert_eq!(updatable_count(&rows), 0);
}

#[test]
fn tick_accumulates_over_several_calls() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    assert!(q.tick(&mut rows, 0.5, 1.0));
    assert!(q.tick(&mut rows, 0.25, 1.0));
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.75 }));
    assert!(!q.tick(&mut rows, 0.25, 1.0));
    assert_eq!(rows[0].installed, Some(v("1.0.0")));
}

#[test]
fn negative_dt_does_not_move_backwards() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    q.tick(&mut rows, 0.5, 1.0);
    assert!(q.tick(&mut rows, -3.0, 1.0));
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.5 }));
}

#[test]
fn cancel_running_starts_next() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    q.enqueue(&mut rows, "b");
    q.tick(&mut rows, 0.5, 1.0);
    q.cancel(&mut rows, "a");
    assert_eq!(job(&rows, "a"), None);
    assert_eq!(rows[0].installed, None);
    assert_eq!(job(&rows, "b"), Some(Job::Running { progress: 0.0 }));
}

#[test]
fn cancel_waiting_leaves_running_alone() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    q.enqueue(&mut rows, "b");
    q.enqueue(&mut rows, "c");
    q.tick(&mut rows, 0.5, 1.0);
    q.cancel(&mut rows, "b");
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.5 }));
    assert_eq!(job(&rows, "b"), None);
    assert_eq!(job(&rows, "c"), Some(Job::Waiting));
    q.tick(&mut rows, 1.0, 1.0);
    assert_eq!(job(&rows, "c"), Some(Job::Running { progress: 0.0 }));
}

#[test]
fn cancel_unknown_is_noop_and_cancel_last_empties() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.cancel(&mut rows, "a");
    q.enqueue(&mut rows, "a");
    q.cancel(&mut rows, "zzz");
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.0 }));
    q.cancel(&mut rows, "a");
    assert!(q.is_empty());
    assert!(!q.tick(&mut rows, 1.0, 1.0));
}

#[test]
fn can_requeue_after_cancel() {
    let mut rows = four();
    let mut q = SimulatedQueue::default();
    q.enqueue(&mut rows, "a");
    q.cancel(&mut rows, "a");
    assert!(q.enqueue(&mut rows, "a"));
}

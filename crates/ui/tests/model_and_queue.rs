use semver::Version;
use suite_native::{ReleaseInfo, RepoProblem};
use suite_ui::model::{Job, Row, Status, updatable_count};
use suite_ui::queue::{Cancelled, InstallQueue};

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn rel(version: &str, installable: bool, prerelease: bool, published: &str) -> ReleaseInfo {
    ReleaseInfo {
        version: v(version),
        published: published.into(),
        notes: format!("notes {version}"),
        prerelease,
        installable,
        asset: installable.then(|| format!("demo-{version}-win-x64.zip")),
        size: if installable { 2048 } else { 0 },
        issue: (!installable).then(|| "no Windows package (*-win-x64.zip) in this release".to_owned()),
    }
}

fn bare(id: &str, installed: Option<&str>) -> Row {
    let repo = suite_core::Repo { owner: "o".into(), name: "n".into() };
    let mut app = suite_core::AppEntry::from_repo(repo, suite_core::Rgb([0x11, 0x22, 0x33])).unwrap();
    app.id = id.to_owned();
    app.name = "Notepad AI".to_owned();
    app.tagline = "Smart Notes".to_owned();
    app.publisher = "Acme Labs".to_owned();
    app.exe = Some("a.exe".to_owned());
    Row::new(app, installed.map(v))
}

/// A row whose releases are known; `latest` is its one installable stable release.
fn row(id: &str, installed: Option<&str>, latest: Option<&str>) -> Row {
    let mut r = bare(id, installed);
    r.set_releases(Ok(latest.map(|l| vec![rel(l, true, false, "Dec 12, 2026")]).unwrap_or_default()));
    r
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

// ---- Row::new / set_releases / offers / notes ----

#[test]
fn new_row_is_checking_with_no_data() {
    let r = bare("a", None);
    assert!(r.checking && r.latest.is_none() && r.releases.is_empty() && r.problem.is_none());
    assert_eq!(r.status(), Status::Checking);
    assert!(!r.can_queue());
}

#[test]
fn checking_applies_only_when_nothing_is_installed() {
    assert_eq!(bare("a", Some("1.0.0")).status(), Status::Installed);
}

#[test]
fn set_releases_picks_newest_installable_stable() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        rel("3.0.0-beta.1", true, true, "Dec 3, 2026"),
        rel("2.5.0", false, false, "Dec 2, 2026"),
        rel("2.0.0", true, false, "Dec 1, 2026"),
        rel("1.0.0", true, false, "Nov 1, 2026"),
    ]));
    assert!(!r.checking);
    assert_eq!(r.latest, Some(v("2.0.0")));
    // "released" is the date of the release on offer (newest installable stable).
    assert_eq!(r.released, "Dec 1, 2026");
    assert_eq!(r.releases.len(), 4);
    assert_eq!(r.status(), Status::NotInstalled);
}

#[test]
fn set_releases_picks_newest_even_if_given_unsorted() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        rel("1.0.0", true, false, ""),
        rel("1.10.0", true, false, ""),
        rel("1.2.0", true, false, ""),
    ]));
    assert_eq!(r.latest, Some(v("1.10.0")));
    assert_eq!(r.released, "—", "no date -> dash");
}

#[test]
fn set_releases_prerelease_is_a_preview_and_an_uninstallable_stable_is_not_latest() {
    // Schema 2: with no installable stable release, the installable pre-release is offered (as a preview).
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![rel("1.0.0-rc.1", true, true, ""), rel("1.0.0", false, false, "")]));
    assert_eq!(r.latest, Some(v("1.0.0-rc.1")));
    assert!(r.preview);
    assert_eq!(r.status(), Status::NotInstalled);
    let mut u = bare("a", None);
    u.set_releases(Ok(vec![rel("1.0.0-rc.1", false, true, ""), rel("1.0.0", false, false, "")]));
    assert_eq!(u.latest, None);
    assert_eq!(u.status(), Status::Unavailable);
}

#[test]
fn set_releases_empty_is_unavailable_not_checking() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![]));
    assert_eq!(r.status(), Status::Unavailable);
}

#[test]
fn set_releases_error_sets_status_when_nothing_known() {
    let mut r = bare("a", None);
    r.set_releases(Err(RepoProblem::NoAccess));
    assert_eq!(r.status(), Status::NoAccess);
    let mut r = bare("a", None);
    r.set_releases(Err(RepoProblem::RateLimited));
    assert_eq!(r.status(), Status::Error);
    let mut r = bare("a", None);
    r.set_releases(Err(RepoProblem::Error("boom".into())));
    assert_eq!(r.status(), Status::Error);
    assert!(!r.checking);
}

#[test]
fn set_releases_error_keeps_previous_data() {
    let mut r = row("a", None, Some("1.0.0"));
    r.set_releases(Err(RepoProblem::RateLimited));
    assert_eq!(r.latest, Some(v("1.0.0")));
    assert_eq!(r.releases.len(), 1);
    assert_eq!(r.problem, Some(RepoProblem::RateLimited));
    assert_eq!(r.status(), Status::NotInstalled, "latest known, so the problem doesn't hide it");
}

#[test]
fn error_does_not_hide_an_installed_app() {
    let mut r = bare("a", Some("1.0.0"));
    r.set_releases(Err(RepoProblem::NoAccess));
    assert_eq!(r.status(), Status::Installed);
}

#[test]
fn successful_refresh_clears_the_problem() {
    let mut r = bare("a", None);
    r.set_releases(Err(RepoProblem::NoAccess));
    r.set_releases(Ok(vec![rel("1.0.0", true, false, "")]));
    assert_eq!(r.problem, None);
    assert_eq!(r.status(), Status::NotInstalled);
}

#[test]
fn offers_only_installable_listed_versions() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        rel("2.0.0-beta.1", true, true, ""),
        rel("1.5.0", false, false, ""),
        rel("1.0.0", true, false, ""),
    ]));
    assert!(r.offers(&v("1.0.0")));
    assert!(r.offers(&v("2.0.0-beta.1")), "installable prereleases can be chosen");
    assert!(!r.offers(&v("1.5.0")));
    assert!(!r.offers(&v("9.9.9")));
}

#[test]
fn notes_prefer_latest_then_first_release() {
    let mut r = bare("a", None);
    assert!(r.notes().is_none());
    r.set_releases(Ok(vec![rel("2.0.0-beta.1", true, true, ""), rel("1.0.0", true, false, "")]));
    assert_eq!(r.notes().unwrap().version, v("1.0.0"));
    r.set_releases(Ok(vec![rel("2.0.0-beta.1", true, true, ""), rel("1.0.0", false, false, "")]));
    assert_eq!(r.notes().unwrap().version, v("2.0.0-beta.1"), "no latest -> first release");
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
fn push_marks_waiting_and_pump_starts_only_the_front() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    assert!(q.is_empty());
    assert!(q.push(&mut rows, "a", v("1.0.0")));
    assert!(q.push(&mut rows, "b", v("2.0.0")));
    assert_eq!((q.len(), q.running()), (2, None));
    assert_eq!(job(&rows, "a"), Some(Job::Waiting));
    assert_eq!(q.pump(&mut rows), Some(("a".to_owned(), v("1.0.0"))));
    assert_eq!(q.running(), Some("a"));
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.0 }));
    assert_eq!(job(&rows, "b"), Some(Job::Waiting));
}

#[test]
fn pump_hands_out_a_job_once() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    assert_eq!(q.pump(&mut rows), None, "empty");
    q.push(&mut rows, "a", v("1.0.0"));
    assert!(q.pump(&mut rows).is_some());
    assert_eq!(q.pump(&mut rows), None);
    assert_eq!(q.pump(&mut rows), None);
}

#[test]
fn push_rejects_unknown_duplicate_unoffered() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    assert!(q.push(&mut rows, "a", v("1.0.0")));
    assert!(!q.push(&mut rows, "a", v("1.0.0")), "already queued");
    assert!(!q.push(&mut rows, "zzz", v("1.0.0")), "unknown id");
    assert!(!q.push(&mut rows, "c", v("1.0.0")), "version not offered");
    assert_eq!(job(&rows, "c"), None);
    assert_eq!(q.len(), 1);
}

#[test]
fn push_rejects_an_app_that_already_has_a_job() {
    let mut rows = four();
    rows[2].job = Some(Job::Waiting);
    let mut q = InstallQueue::default();
    assert!(!q.push(&mut rows, "c", v("3.0.0")));
    assert!(q.is_empty());
}

#[test]
fn progress_updates_only_the_running_job_and_clamps() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    q.push(&mut rows, "a", v("1.0.0"));
    q.push(&mut rows, "b", v("2.0.0"));
    q.progress(&mut rows, "a", 0.5);
    assert_eq!(job(&rows, "a"), Some(Job::Waiting), "not started: ignored");
    q.pump(&mut rows);
    q.progress(&mut rows, "a", 0.5);
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.5 }));
    q.progress(&mut rows, "b", 0.9);
    assert_eq!(job(&rows, "b"), Some(Job::Waiting), "waiting job ignored");
    q.progress(&mut rows, "a", 7.0);
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 1.0 }));
    q.progress(&mut rows, "a", -1.0);
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.0 }));
    q.progress(&mut rows, "zzz", 0.3);
}

#[test]
fn finish_clears_the_job_and_lets_the_next_start() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    q.push(&mut rows, "a", v("1.0.0"));
    q.push(&mut rows, "b", v("2.0.0"));
    q.pump(&mut rows);
    assert!(q.finish(&mut rows, "a"));
    assert_eq!(job(&rows, "a"), None);
    assert_eq!(q.running(), None);
    assert_eq!(q.pump(&mut rows), Some(("b".to_owned(), v("2.0.0"))));
    assert!(q.finish(&mut rows, "b"));
    assert!(q.is_empty());
}

#[test]
fn finish_ignored_for_ids_that_are_not_running() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    assert!(!q.finish(&mut rows, "a"), "empty queue");
    q.push(&mut rows, "a", v("1.0.0"));
    assert!(!q.finish(&mut rows, "a"), "queued but not started");
    q.push(&mut rows, "b", v("2.0.0"));
    q.pump(&mut rows);
    assert!(!q.finish(&mut rows, "b"), "waiting behind the running one");
    assert!(!q.finish(&mut rows, "zzz"));
    assert_eq!(q.len(), 2);
    assert_eq!(job(&rows, "b"), Some(Job::Waiting));
}

#[test]
fn cancel_results() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    assert_eq!(q.cancel(&mut rows, "a"), Cancelled::NotQueued);
    q.push(&mut rows, "a", v("1.0.0"));
    assert_eq!(q.cancel(&mut rows, "a"), Cancelled::Removed, "queued but not started");
    assert!(q.is_empty());
    q.push(&mut rows, "a", v("1.0.0"));
    q.push(&mut rows, "b", v("2.0.0"));
    q.pump(&mut rows);
    assert_eq!(q.cancel(&mut rows, "a"), Cancelled::MustStopRunning);
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.0 }), "stays until finish");
    assert_eq!(q.cancel(&mut rows, "b"), Cancelled::Removed);
    assert_eq!(job(&rows, "b"), None);
    assert_eq!(q.cancel(&mut rows, "zzz"), Cancelled::NotQueued);
}

#[test]
fn cancel_waiting_leaves_running_and_order_alone() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    q.push(&mut rows, "a", v("1.0.0"));
    q.push(&mut rows, "b", v("2.0.0"));
    q.push(&mut rows, "c", v("3.0.0"));
    q.pump(&mut rows);
    q.cancel(&mut rows, "b");
    assert_eq!(job(&rows, "a"), Some(Job::Running { progress: 0.0 }));
    assert_eq!(job(&rows, "c"), Some(Job::Waiting));
    q.finish(&mut rows, "a");
    assert_eq!(q.pump(&mut rows).map(|j| j.0), Some("c".to_owned()));
}

#[test]
fn can_requeue_after_cancel_and_after_finish() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    q.push(&mut rows, "a", v("1.0.0"));
    q.cancel(&mut rows, "a");
    assert!(q.push(&mut rows, "a", v("1.0.0")));
    q.pump(&mut rows);
    q.finish(&mut rows, "a");
    assert!(q.push(&mut rows, "a", v("1.0.0")));
}

#[test]
fn updatable_count_ignores_apps_with_jobs_after_queueing() {
    let mut rows = four();
    let mut q = InstallQueue::default();
    assert_eq!(updatable_count(&rows), 1);
    q.push(&mut rows, "b", v("2.0.0"));
    assert_eq!(updatable_count(&rows), 0);
}

// ---- Row::set_releases (schema 2: preview, released, note) ----

fn dated(version: &str, installable: bool, prerelease: bool, published: &str) -> ReleaseInfo {
    rel(version, installable, prerelease, published)
}

#[test]
fn set_releases_latest_is_the_newest_installable_stable() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        dated("2.0.0-beta.1", true, true, "Dec 3, 2026"),
        dated("1.1.0", true, false, "Dec 2, 2026"),
        dated("1.0.0", true, false, "Dec 1, 2026"),
    ]));
    assert_eq!(r.latest, Some(v("1.1.0")));
    assert!(!r.preview);
    assert_eq!(r.note, None);
    assert!(!r.checking);
}

#[test]
fn set_releases_latest_skips_a_newer_stable_that_cannot_be_installed() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![dated("1.2.0", false, false, "Dec 3, 2026"), dated("1.1.0", true, false, "Dec 2, 2026")]));
    assert_eq!(r.latest, Some(v("1.1.0")));
    assert_eq!(r.note, None);
}

#[test]
fn set_releases_only_prereleases_makes_latest_a_preview() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        dated("1.0.0-alpha.1", true, true, "Dec 1, 2026"),
        dated("1.0.0-beta.1", true, true, "Dec 2, 2026"),
    ]));
    assert_eq!(r.latest, Some(v("1.0.0-beta.1")));
    assert!(r.preview);
    assert_eq!(r.note, None);
}

#[test]
fn set_releases_a_stable_release_clears_the_preview_flag() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![dated("1.0.0-beta.1", true, true, "Dec 1, 2026")]));
    assert!(r.preview);
    r.set_releases(Ok(vec![
        dated("1.0.0-beta.1", true, true, "Dec 1, 2026"),
        dated("1.0.0", true, false, "Dec 2, 2026"),
    ]));
    assert_eq!(r.latest, Some(v("1.0.0")));
    assert!(!r.preview);
}

#[test]
fn set_releases_none_installable_gives_a_note_with_the_headline_issue() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![dated("0.2.0", false, false, "Dec 2, 2026"), dated("0.1.0", false, false, "Dec 1, 2026")]));
    assert_eq!(r.latest, None);
    assert!(!r.preview);
    assert_eq!(r.note.as_deref(), Some("v0.2.0: no Windows package (*-win-x64.zip) in this release"));
    assert_eq!(r.status(), Status::Unavailable);
}

#[test]
fn set_releases_note_without_an_issue_text_has_a_fallback() {
    let mut r = bare("a", None);
    let mut info = dated("0.2.0", false, false, "Dec 2, 2026");
    info.issue = None;
    r.set_releases(Ok(vec![info]));
    assert_eq!(r.note.as_deref(), Some("v0.2.0: can't be installed"));
}

#[test]
fn set_releases_note_names_the_headline_stable_over_a_newer_prerelease() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        dated("2.0.0-rc.1", false, true, "Dec 3, 2026"),
        dated("1.0.0", false, false, "Dec 1, 2026"),
    ]));
    assert!(r.note.as_deref().unwrap().starts_with("v1.0.0: "));
}

#[test]
fn set_releases_empty_list_says_no_releases_yet() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![]));
    assert_eq!(r.latest, None);
    assert_eq!(r.note.as_deref(), Some("No releases yet"));
    assert_eq!(r.released, "—");
    assert!(r.releases.is_empty());
}

#[test]
fn set_releases_released_is_the_date_of_the_release_on_offer_not_a_newer_uninstallable_one() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![dated("1.1.0", false, false, "Dec 9, 2026"), dated("1.0.0", true, false, "Dec 1, 2026")]));
    assert_eq!(r.latest, Some(v("1.0.0")));
    assert_eq!(r.released, "Dec 1, 2026");
}

#[test]
fn set_releases_released_mixed_uninstallable_stable_and_installable_beta_uses_the_beta_date() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        dated("1.0.0", false, false, "Dec 1, 2026"),
        dated("1.1.0-beta.1", true, true, "Dec 5, 2026"),
    ]));
    assert_eq!(r.latest, Some(v("1.1.0-beta.1")));
    assert!(r.preview);
    assert_eq!(r.released, "Dec 5, 2026");
}

#[test]
fn set_releases_released_with_nothing_installable_is_the_newest_stable_release_date() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        dated("2.0.0-beta.1", false, true, "Dec 9, 2026"),
        dated("1.1.0", false, false, "Dec 5, 2026"),
        dated("1.0.0", false, false, "Dec 1, 2026"),
    ]));
    assert_eq!(r.latest, None);
    assert_eq!(r.released, "Dec 5, 2026");
}

#[test]
fn set_releases_released_with_only_uninstallable_prereleases_is_the_newest_ones_date() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        dated("1.0.0-beta.1", false, true, "Dec 1, 2026"),
        dated("1.0.0-beta.2", false, true, "Dec 2, 2026"),
    ]));
    assert_eq!(r.latest, None);
    assert_eq!(r.released, "Dec 2, 2026");
}

#[test]
fn set_releases_released_ignores_a_newer_prerelease_while_a_stable_exists() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![
        dated("2.0.0-beta.1", true, true, "Dec 9, 2026"),
        dated("1.0.0", true, false, "Dec 1, 2026"),
    ]));
    assert_eq!(r.released, "Dec 1, 2026");
}

#[test]
fn set_releases_released_is_a_dash_when_the_date_is_unknown() {
    let mut r = bare("a", None);
    r.set_releases(Ok(vec![dated("1.0.0", true, false, "")]));
    assert_eq!(r.released, "—");
}

#[test]
fn set_releases_keeps_the_full_list_and_clears_an_earlier_problem() {
    let mut r = bare("a", None);
    r.set_releases(Err(RepoProblem::RateLimited));
    assert!(r.problem.is_some());
    r.set_releases(Ok(vec![dated("1.0.0", true, false, "Dec 1, 2026"), dated("0.9.0", false, false, "Nov 1, 2026")]));
    assert!(r.problem.is_none());
    assert_eq!(r.releases.len(), 2);
}

#[test]
fn set_releases_no_access_clears_what_was_known() {
    let mut r = row("a", Some("1.0.0"), Some("1.1.0"));
    r.set_releases(Err(RepoProblem::NoAccess));
    assert_eq!(r.latest, None);
    assert!(!r.preview);
    assert_eq!(r.released, "—");
    assert_eq!(r.note, None);
    assert!(r.releases.is_empty());
    assert_eq!(r.problem, Some(RepoProblem::NoAccess));
    assert!(!r.checking);
}

#[test]
fn set_releases_other_errors_keep_what_was_known() {
    for problem in [RepoProblem::RateLimited, RepoProblem::Error("boom".into())] {
        let mut r = row("a", Some("1.0.0"), Some("1.1.0"));
        r.set_releases(Err(problem.clone()));
        assert_eq!(r.latest, Some(v("1.1.0")));
        assert_eq!(r.releases.len(), 1);
        assert_eq!(r.released, "Dec 12, 2026");
        assert_eq!(r.problem, Some(problem));
        assert!(!r.checking);
    }
}

#[test]
fn new_row_has_no_icon_and_is_checking() {
    let r = bare("a", None);
    assert!(r.icon.is_none());
    assert!(r.checking);
    assert_eq!(r.released, "—");
    assert_eq!(r.note, None);
    assert!(!r.preview);
}

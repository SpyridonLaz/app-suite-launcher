//! `Command::RefreshNow` and the launcher-check throttle it bypasses.
//!
//! `refresh()` itself can't be driven against the local test server (`Backend::start` builds its
//! own client), so these tests cover `should_check_launcher`, the decision it makes, and the stamp.

mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::TempDir;
use suite_native::backend::{Command, record_launcher_check, should_check_launcher};

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn refresh_now_is_a_distinct_command_from_refresh() {
    assert_ne!(Command::RefreshNow, Command::Refresh);
    assert_eq!(Command::RefreshNow.clone(), Command::RefreshNow);
}

#[test]
fn fresh_stamp_throttles_automatic_check_but_not_forced_one() {
    let dir = TempDir::new("refresh-now-fresh");
    record_launcher_check(dir.path(), false, at(1_000_000));
    let now = at(1_000_060);
    assert!(!should_check_launcher(false, dir.path(), now));
    assert!(should_check_launcher(true, dir.path(), now));
}

#[test]
fn stale_or_missing_stamp_checks_either_way() {
    let dir = TempDir::new("refresh-now-stale");
    assert!(should_check_launcher(false, dir.path(), at(1_000_000)));
    record_launcher_check(dir.path(), false, at(1_000_000));
    let later = at(1_000_000 + 7 * 3600);
    assert!(should_check_launcher(false, dir.path(), later));
    assert!(should_check_launcher(true, dir.path(), later));
}

#[test]
fn found_update_removes_stamp_so_next_automatic_check_runs() {
    let dir = TempDir::new("refresh-now-found");
    record_launcher_check(dir.path(), false, at(1_000_000));
    record_launcher_check(dir.path(), true, at(1_000_010));
    assert!(should_check_launcher(false, dir.path(), at(1_000_020)));
}

#[test]
fn nothing_newer_after_forced_check_rewrites_stamp() {
    let dir = TempDir::new("refresh-now-rewrite");
    record_launcher_check(dir.path(), false, at(1_000_000));
    // Forced check at t+5h finds nothing: stamp restarts the 6 h window.
    record_launcher_check(dir.path(), false, at(1_000_000 + 5 * 3600));
    assert!(!should_check_launcher(false, dir.path(), at(1_000_000 + 10 * 3600)));
}

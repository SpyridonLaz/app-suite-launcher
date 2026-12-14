//! Single-instance lock and show-request hand-off.

mod common;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::TempDir;
use suite_native::shell::{self, Instance, RESTART_WAIT, RESTARTED_FLAG, SHOW_POLL, claim};

fn first(i: Instance) -> shell::Claim {
    match i {
        Instance::First(c) => c,
        Instance::AlreadyRunning => panic!("expected First, got AlreadyRunning"),
    }
}

#[test]
fn constants_have_documented_values() {
    assert_eq!(RESTARTED_FLAG, "--restarted");
    assert_eq!(RESTART_WAIT, Duration::from_secs(20));
    assert_eq!(SHOW_POLL, Duration::from_millis(250));
}

#[test]
fn first_claim_is_first_and_creates_lock_file() {
    let t = TempDir::new("shell-first");
    let _c = first(claim(t.path(), None));
    assert!(t.join("launcher.lock").is_file());
    assert!(!t.join("show-request").exists());
}

#[test]
fn second_claim_while_held_is_already_running_and_writes_show_request() {
    let t = TempDir::new("shell-second");
    let _c = first(claim(t.path(), None));
    assert!(matches!(claim(t.path(), None), Instance::AlreadyRunning));
    assert!(t.join("show-request").is_file());
}

#[test]
fn claim_after_drop_is_first_and_removes_stale_show_request() {
    let t = TempDir::new("shell-drop");
    let c = first(claim(t.path(), None));
    assert!(matches!(claim(t.path(), None), Instance::AlreadyRunning));
    assert!(t.join("show-request").exists());
    drop(c);
    let _c2 = first(claim(t.path(), None));
    assert!(!t.join("show-request").exists());
}

#[test]
fn wait_returns_already_running_after_about_the_wait_when_still_held() {
    let t = TempDir::new("shell-wait");
    let _c = first(claim(t.path(), None));
    let start = Instant::now();
    let r = claim(t.path(), Some(Duration::from_millis(600)));
    let el = start.elapsed();
    assert!(matches!(r, Instance::AlreadyRunning));
    assert!(el >= Duration::from_millis(600), "returned early: {el:?}");
    assert!(el < Duration::from_millis(2000), "waited too long: {el:?}");
    assert!(t.join("show-request").exists());
}

#[test]
fn wait_succeeds_as_soon_as_holder_is_dropped() {
    let t = TempDir::new("shell-wait-drop");
    let c = first(claim(t.path(), None));
    let h = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(c);
    });
    let start = Instant::now();
    let r = claim(t.path(), Some(Duration::from_secs(10)));
    let el = start.elapsed();
    h.join().unwrap();
    let _c2 = first(r);
    assert!(el >= Duration::from_millis(250), "too early: {el:?}");
    assert!(el < Duration::from_secs(3), "did not return promptly: {el:?}");
    assert!(!t.join("show-request").exists());
}

#[test]
fn zero_wait_behaves_like_no_wait() {
    let t = TempDir::new("shell-zero");
    let _c = first(claim(t.path(), None));
    assert!(matches!(claim(t.path(), Some(Duration::ZERO)), Instance::AlreadyRunning));
}

#[test]
fn missing_dir_is_created() {
    let t = TempDir::new("shell-mkdir");
    let dir = t.join("a/b/c");
    let _c = first(claim(&dir, None));
    assert!(dir.join("launcher.lock").is_file());
}

#[test]
fn unusable_dir_still_opens_as_first() {
    let t = TempDir::new("shell-file-dir");
    let not_a_dir = t.join("plain-file");
    std::fs::write(&not_a_dir, b"x").unwrap();
    let c = first(claim(&not_a_dir, None));
    // No lock held, so a second claim also runs rather than refusing.
    let _c2 = first(claim(&not_a_dir, None));
    drop(c);
}

#[test]
fn listen_for_show_calls_back_once_per_request_and_removes_file() {
    let t = TempDir::new("shell-listen");
    let c = first(claim(t.path(), None));
    let (tx, rx) = mpsc::channel();
    c.listen_for_show(move || {
        let _ = tx.send(());
    });
    let req = t.join("show-request");

    std::fs::write(&req, b"").unwrap();
    rx.recv_timeout(Duration::from_secs(2)).expect("first callback");
    assert!(!req.exists());
    assert!(rx.recv_timeout(Duration::from_millis(700)).is_err(), "callback fired twice for one request");

    std::fs::write(&req, b"").unwrap();
    rx.recv_timeout(Duration::from_secs(2)).expect("second callback");
    assert!(!req.exists());
}

#[test]
fn listen_for_show_without_request_never_calls_back() {
    let t = TempDir::new("shell-listen-idle");
    let c = first(claim(t.path(), None));
    let (tx, rx) = mpsc::channel();
    c.listen_for_show(move || {
        let _ = tx.send(());
    });
    assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
}

#[test]
fn second_launch_triggers_listener_of_first() {
    let t = TempDir::new("shell-e2e");
    let c = first(claim(t.path(), None));
    let (tx, rx) = mpsc::channel();
    c.listen_for_show(move || {
        let _ = tx.send(());
    });
    assert!(matches!(claim(t.path(), None), Instance::AlreadyRunning));
    rx.recv_timeout(Duration::from_secs(2)).expect("listener should be notified");
}

// ---------- cross-process ----------

const HOLD_ENV: &str = "SUITE_SHELL_TEST_HOLD_DIR";

/// Not a real test: when re-run by `cross_process_*` with the env var set, holds the lock until killed.
#[test]
fn helper_hold_lock_in_child_process() {
    let Ok(dir) = std::env::var(HOLD_ENV) else { return };
    let _c = first(claim(std::path::Path::new(&dir), None));
    println!("HOLDING");
    std::thread::sleep(Duration::from_secs(60));
}

fn spawn_holder(dir: &std::path::Path) -> std::process::Child {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["helper_hold_lock_in_child_process", "--exact", "--nocapture", "--test-threads=1"])
        .env(HOLD_ENV, dir)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let line = lines.next().expect("child exited early").unwrap();
        if line.contains("HOLDING") {
            break;
        }
        assert!(Instant::now() < deadline);
    }
    // Keep draining so the child never blocks on a full pipe.
    std::thread::spawn(move || for _ in lines {});
    child
}

#[test]
fn cross_process_lock_blocks_then_frees_when_holder_is_killed() {
    let t = TempDir::new("shell-xproc");
    let mut child = spawn_holder(t.path());
    assert!(matches!(claim(t.path(), None), Instance::AlreadyRunning));
    assert!(t.join("show-request").exists());

    child.kill().unwrap();
    child.wait().unwrap();
    // The OS releases the lock when the process dies (as after a crash).
    let _c = first(claim(t.path(), Some(Duration::from_secs(5))));
    assert!(!t.join("show-request").exists());
}

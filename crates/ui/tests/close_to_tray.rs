use std::sync::atomic::{AtomicBool, Ordering};

use suite_ui::hide_instead_of_close;

#[test]
fn no_tray_means_close_really_closes() {
    assert!(!hide_instead_of_close(None));
}

#[test]
fn tray_without_quit_hides() {
    let quit = AtomicBool::new(false);
    assert!(hide_instead_of_close(Some(&quit)));
}

#[test]
fn tray_with_quit_requested_really_closes() {
    let quit = AtomicBool::new(true);
    assert!(!hide_instead_of_close(Some(&quit)));
}

#[test]
fn flag_flip_changes_answer() {
    let quit = AtomicBool::new(false);
    assert!(hide_instead_of_close(Some(&quit)));
    quit.store(true, Ordering::SeqCst);
    assert!(!hide_instead_of_close(Some(&quit)));
}

use suite_ui::model::checked_ago;

#[test]
fn zero_is_just_now() {
    assert_eq!(checked_ago(0), "just now");
}

#[test]
fn fifty_nine_seconds_is_just_now() {
    assert_eq!(checked_ago(59), "just now");
}

#[test]
fn sixty_seconds_is_one_min() {
    assert_eq!(checked_ago(60), "1 min ago");
}

#[test]
fn one_nineteen_is_still_one_min() {
    assert_eq!(checked_ago(119), "1 min ago");
}

#[test]
fn two_minutes() {
    assert_eq!(checked_ago(120), "2 min ago");
}

#[test]
fn just_under_an_hour_is_59_min() {
    assert_eq!(checked_ago(3599), "59 min ago");
}

#[test]
fn one_hour_boundary() {
    assert_eq!(checked_ago(3600), "1 h ago");
}

#[test]
fn just_under_two_hours_is_one_h() {
    assert_eq!(checked_ago(7199), "1 h ago");
}

#[test]
fn one_day_is_24_h() {
    assert_eq!(checked_ago(86400), "24 h ago");
}

#[test]
fn u64_max_does_not_panic() {
    assert_eq!(checked_ago(u64::MAX), format!("{} h ago", u64::MAX / 3600));
}

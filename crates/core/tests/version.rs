use semver::Version;
use suite_core::UpdateState;
use suite_core::version::{latest, parse_tag, update_state};

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

#[test]
fn parse_tag_accepts() {
    for t in ["v1.2.3", "V1.2.3", "1.2.3", " v1.2.3 ", "\t1.2.3\n"] {
        assert_eq!(parse_tag(t), Some(v("1.2.3")), "{t:?}");
    }
    assert_eq!(parse_tag("v1.3.0-beta.1"), Some(v("1.3.0-beta.1")));
    assert_eq!(parse_tag("1.0.0+build5"), Some(v("1.0.0+build5")));
}

#[test]
fn parse_tag_rejects() {
    for t in ["1.2", "latest", "vv1.2.3", "", "v", "release-3", "v1.2.3.4", "v 1.2.3", "1.2.x", "v01.2.3", "-1.2.3"] {
        assert_eq!(parse_tag(t), None, "{t:?}");
    }
}

#[test]
fn latest_picks_max_semver_not_lexical() {
    assert_eq!(latest(["v1.2.0", "v1.10.0", "v1.9.0"], false), Some(v("1.10.0")));
}

#[test]
fn latest_empty_is_none() {
    assert_eq!(latest([], false), None);
    assert_eq!(latest([], true), None);
}

#[test]
fn latest_ignores_non_semver() {
    assert_eq!(latest(["nightly", "v1.0.0", "1.2", "latest"], false), Some(v("1.0.0")));
    assert_eq!(latest(["nightly", "1.2"], true), None);
}

#[test]
fn latest_excludes_prereleases_unless_asked() {
    let tags = ["v1.2.0", "v1.3.0-beta.1"];
    assert_eq!(latest(tags, false), Some(v("1.2.0")));
    assert_eq!(latest(tags, true), Some(v("1.3.0-beta.1")));
}

#[test]
fn latest_only_prereleases_without_flag_is_none() {
    assert_eq!(latest(["v1.0.0-rc.1"], false), None);
}

#[test]
fn latest_prefers_release_over_its_own_prerelease() {
    assert_eq!(latest(["v1.3.0-beta.1", "v1.3.0"], true), Some(v("1.3.0")));
    assert_eq!(latest(["v1.3.0", "v1.3.0-beta.1"], true), Some(v("1.3.0")));
}

#[test]
fn latest_works_with_string_iterators() {
    let tags = ["v2.0.0".to_string(), "v1.0.0".to_string()];
    assert_eq!(latest(tags.iter().map(String::as_str), false), Some(v("2.0.0")));
}

#[test]
fn update_state_unavailable() {
    assert_eq!(update_state(None, None), UpdateState::Unavailable);
}

#[test]
fn update_state_not_installed() {
    assert_eq!(update_state(None, Some(&v("1.0.0"))), UpdateState::NotInstalled { latest: v("1.0.0") });
}

#[test]
fn update_state_update_available() {
    assert_eq!(
        update_state(Some(&v("1.0.0")), Some(&v("1.0.1"))),
        UpdateState::UpdateAvailable { installed: v("1.0.0"), latest: v("1.0.1") }
    );
}

#[test]
fn update_state_prerelease_installed_updates_to_release() {
    assert!(matches!(update_state(Some(&v("1.3.0-beta.1")), Some(&v("1.3.0"))), UpdateState::UpdateAvailable { .. }));
}

#[test]
fn update_state_equal_is_installed() {
    assert_eq!(update_state(Some(&v("1.0.0")), Some(&v("1.0.0"))), UpdateState::Installed { installed: v("1.0.0") });
}

#[test]
fn update_state_never_downgrades() {
    assert_eq!(update_state(Some(&v("2.0.0")), Some(&v("1.0.0"))), UpdateState::Installed { installed: v("2.0.0") });
    assert_eq!(
        update_state(Some(&v("1.3.0")), Some(&v("1.3.0-beta.1"))),
        UpdateState::Installed { installed: v("1.3.0") }
    );
}

#[test]
fn update_state_installed_without_release_is_installed() {
    assert_eq!(update_state(Some(&v("1.0.0")), None), UpdateState::Installed { installed: v("1.0.0") });
}

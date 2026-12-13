use semver::Version;
use suite_native::github::Release;
use suite_native::newest_launcher_release;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn rel(tag: &str) -> Release {
    Release {
        tag_name: tag.into(),
        name: None,
        body: None,
        draft: false,
        prerelease: false,
        published_at: None,
        assets: Vec::new(),
    }
}

fn found(releases: &[Release], own: &str) -> Option<(Version, String)> {
    newest_launcher_release(releases, &v(own)).map(|(ver, r)| (ver, r.tag_name.clone()))
}

#[test]
fn newer_stable_release_is_found() {
    assert_eq!(found(&[rel("v0.4.0")], "0.3.0"), Some((v("0.4.0"), "v0.4.0".into())));
}

#[test]
fn equal_version_is_not_an_update() {
    assert_eq!(found(&[rel("v0.3.0")], "0.3.0"), None);
}

#[test]
fn older_version_is_not_an_update() {
    assert_eq!(found(&[rel("v0.2.0"), rel("v0.1.0")], "0.3.0"), None);
}

#[test]
fn empty_list_gives_none() {
    assert_eq!(found(&[], "0.3.0"), None);
}

#[test]
fn prerelease_flag_is_skipped() {
    let mut r = rel("v0.9.0");
    r.prerelease = true;
    assert_eq!(found(&[r], "0.3.0"), None);
}

#[test]
fn draft_is_skipped() {
    let mut r = rel("v0.9.0");
    r.draft = true;
    assert_eq!(found(&[r], "0.3.0"), None);
}

#[test]
fn draft_and_prerelease_skipped_but_older_stable_candidate_still_considered() {
    let mut d = rel("v0.9.0");
    d.draft = true;
    let mut p = rel("v0.8.0");
    p.prerelease = true;
    assert_eq!(found(&[d, p, rel("v0.4.0")], "0.3.0"), Some((v("0.4.0"), "v0.4.0".into())));
}

#[test]
fn beta_tag_is_skipped_even_without_the_prerelease_flag() {
    assert_eq!(found(&[rel("v0.9.0-beta.1")], "0.3.0"), None);
}

#[test]
fn non_semver_tags_are_skipped() {
    assert_eq!(found(&[rel("latest"), rel("1.2"), rel("release-3"), rel("")], "0.3.0"), None);
}

#[test]
fn picks_the_highest_not_the_first() {
    let rs = [rel("v0.4.0"), rel("v0.10.0"), rel("v0.5.0")];
    assert_eq!(found(&rs, "0.3.0"), Some((v("0.10.0"), "v0.10.0".into())));
}

#[test]
fn bare_and_v_prefixed_tags_both_work() {
    assert_eq!(found(&[rel("0.4.0")], "0.3.0"), Some((v("0.4.0"), "0.4.0".into())));
    assert_eq!(found(&[rel("V0.4.0")], "0.3.0"), Some((v("0.4.0"), "V0.4.0".into())));
}

#[test]
fn build_metadata_does_not_make_a_release_newer() {
    assert_eq!(found(&[rel("v0.3.0+build.9")], "0.3.0"), None);
    assert_eq!(found(&[rel("v0.3.0")], "0.3.0+build.1"), None);
}

#[test]
fn newer_release_with_build_metadata_is_found() {
    let got = found(&[rel("v0.4.0+abc")], "0.3.0").unwrap();
    assert_eq!(got.1, "v0.4.0+abc");
}

#[test]
fn own_prerelease_is_older_than_its_stable_release() {
    assert_eq!(found(&[rel("v0.4.0")], "0.4.0-beta.1"), Some((v("0.4.0"), "v0.4.0".into())));
}

#[test]
fn returns_a_reference_to_the_matching_release() {
    let mut r = rel("v1.0.0");
    r.body = Some("notes".into());
    let rs = [rel("v0.1.0"), r];
    let (_, got) = newest_launcher_release(&rs, &v("0.3.0")).unwrap();
    assert_eq!(got.body.as_deref(), Some("notes"));
}

#[test]
fn launcher_version_constant_is_semver() {
    assert!(Version::parse(suite_native::LAUNCHER_VERSION).is_ok());
}

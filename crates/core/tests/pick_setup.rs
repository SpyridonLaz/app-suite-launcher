use suite_core::catalog::WINDOWS_SETUP_SUFFIX;
use suite_core::{AppEntry, AssetIssue, Repo, Rgb};

fn entry() -> AppEntry {
    AppEntry::from_repo(Repo { owner: "o".into(), name: "app".into() }, Rgb([1, 2, 3])).unwrap()
}

#[test]
fn setup_suffix_constant() {
    assert_eq!(WINDOWS_SETUP_SUFFIX, "-win-x64-setup.exe");
}

#[test]
fn pick_setup_finds_the_single_setup() {
    assert_eq!(
        entry().pick_setup(["app-1.0.0-win-x64.zip", "app-1.0.0-win-x64-setup.exe", "SHA256SUMS.txt"]),
        Ok(Some("app-1.0.0-win-x64-setup.exe".into()))
    );
}

#[test]
fn pick_setup_is_none_without_a_setup() {
    for names in [vec![], vec!["app-win-x64.zip", "SHA256SUMS.txt", "app-win-x64.exe", "app-win-x86-setup.exe"]] {
        assert_eq!(entry().pick_setup(names), Ok(None));
    }
}

#[test]
fn pick_setup_is_case_insensitive_and_keeps_the_original_case() {
    assert_eq!(entry().pick_setup(["App-WIN-X64-SETUP.EXE"]), Ok(Some("App-WIN-X64-SETUP.EXE".into())));
}

#[test]
fn pick_setup_with_several_is_ambiguous_listing_all() {
    assert_eq!(
        entry().pick_setup(["a-win-x64-setup.exe", "x.txt", "b-win-x64-setup.exe"]),
        Err(AssetIssue::Ambiguous(vec!["a-win-x64-setup.exe".into(), "b-win-x64-setup.exe".into()]))
    );
}

#[test]
fn pick_setup_needs_the_suffix_at_the_end() {
    assert_eq!(entry().pick_setup(["app-win-x64-setup.exe.sig", "app-win-x64-setup.exe.blockmap"]), Ok(None));
}

#[test]
fn pick_asset_never_matches_a_setup() {
    assert_eq!(
        entry().pick_asset(&semver::Version::new(1, 0, 0), ["app-win-x64-setup.exe"]),
        Err(AssetIssue::NoWindowsPackage)
    );
}

#[test]
fn pick_asset_still_finds_the_zip_next_to_a_setup() {
    assert_eq!(
        entry().pick_asset(&semver::Version::new(1, 0, 0), ["app-win-x64-setup.exe", "app-win-x64.zip"]),
        Ok("app-win-x64.zip".into())
    );
}

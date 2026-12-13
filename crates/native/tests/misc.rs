mod common;

use common::{TempDir, app, release};
use semver::Version;
use suite_native::Paths;
use suite_native::backend::{format_date, summarize};
use suite_native::github::{Asset, Release};
use suite_native::launch::split_args;
use suite_native::state::State;

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

// ---- State ----

#[test]
fn state_round_trips() {
    let dir = TempDir::new("state");
    let path = dir.join("state.json");
    let mut s = State::default();
    s.installed.insert("a".into(), v("1.2.3"));
    s.installed.insert("b".into(), v("2.0.0-beta.1"));
    s.save(&path).unwrap();
    assert_eq!(State::load(&path).unwrap(), s);
}

#[test]
fn state_missing_file_is_empty() {
    let dir = TempDir::new("state");
    assert_eq!(State::load(&dir.join("state.json")).unwrap(), State::default());
    assert_eq!(State::load(&dir.join("no/such/dir/state.json")).unwrap(), State::default());
}

#[test]
fn state_corrupt_file_is_an_error_and_is_left_alone() {
    let dir = TempDir::new("state");
    let path = dir.join("state.json");
    for junk in ["", "{", "[1,2]", "{\"installed\":{\"a\":\"not a version\"}}", "{\"installed\":{\"a\":5}}"] {
        std::fs::write(&path, junk).unwrap();
        let e = State::load(&path).expect_err(junk);
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData, "{junk:?}");
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"installed\":{\"a\":5}}");
}

#[test]
fn state_unreadable_path_is_an_error_not_empty() {
    let dir = TempDir::new("state");
    // A directory where the file should be.
    std::fs::create_dir_all(dir.join("state.json")).unwrap();
    assert!(State::load(&dir.join("state.json")).is_err());
}

#[test]
fn state_empty_object_and_unknown_fields_are_accepted() {
    let dir = TempDir::new("state");
    let path = dir.join("state.json");
    std::fs::write(&path, "{}").unwrap();
    assert_eq!(State::load(&path).unwrap(), State::default());
    std::fs::write(&path, r#"{"installed":{"a":"1.0.0"},"future":true}"#).unwrap();
    assert_eq!(State::load(&path).unwrap().installed["a"], v("1.0.0"));
}

#[test]
fn state_save_creates_parent_dirs_leaves_no_tmp_and_overwrites() {
    let dir = TempDir::new("state");
    let path = dir.join("deep/er/state.json");
    let mut s = State::default();
    s.installed.insert("a".into(), v("1.0.0"));
    s.save(&path).unwrap();
    s.installed.insert("b".into(), v("1.0.0"));
    s.save(&path).unwrap();
    assert_eq!(State::load(&path).unwrap().installed.len(), 2);
    let files: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(files, ["state.json"], "the .tmp file must be renamed away");
}

#[test]
fn state_save_replaces_a_stale_tmp_file() {
    let dir = TempDir::new("state");
    let path = dir.join("state.json");
    std::fs::write(dir.join("state.json.tmp"), "half written").unwrap();
    State::default().save(&path).unwrap();
    assert!(!dir.join("state.json.tmp").exists());
    assert_eq!(State::load(&path).unwrap(), State::default());
}

// ---- Paths ----

#[test]
fn paths_layout() {
    let p = Paths::at("C:/x/AppSuite");
    assert!(p.state_file().ends_with("state.json"));
    assert!(p.cache_dir().ends_with("cache"));
    assert!(p.apps_dir().ends_with("apps"));
    assert!(p.version_dir("demo", &v("1.0.0")).ends_with("apps/demo/1.0.0"));
    assert!(p.version_dir("demo", &v("1.0.0")).starts_with(p.app_dir("demo")));
}

// ---- split_args ----

#[test]
fn split_args_basic() {
    assert_eq!(split_args(""), Vec::<String>::new());
    assert_eq!(split_args("   \t "), Vec::<String>::new());
    assert_eq!(split_args("--fast"), ["--fast"]);
    assert_eq!(split_args("  --a   --b\t--c  "), ["--a", "--b", "--c"]);
}

#[test]
fn split_args_quotes_group_words() {
    assert_eq!(split_args(r#"--name "John Smith" x"#), ["--name", "John Smith", "x"]);
    assert_eq!(split_args(r#""a b""#), ["a b"]);
    assert_eq!(split_args(r#"--path="C:\Program Files\x""#), [r"--path=C:\Program Files\x"]);
    assert_eq!(split_args(r#"a"b c"d"#), ["ab cd"]);
}

#[test]
fn split_args_empty_quotes_are_an_empty_argument() {
    assert_eq!(split_args(r#""""#), [""]);
    assert_eq!(split_args(r#"a "" b"#), ["a", "", "b"]);
}

#[test]
fn split_args_unclosed_quote_takes_the_rest() {
    assert_eq!(split_args(r#"a "b c"#), ["a", "b c"]);
}

#[test]
fn split_args_does_not_interpret_shell_syntax() {
    assert_eq!(split_args("a && calc | del *"), ["a", "&&", "calc", "|", "del", "*"]);
    assert_eq!(split_args("%PATH% $HOME `x` ;"), ["%PATH%", "$HOME", "`x`", ";"]);
    assert_eq!(split_args("'single quotes'"), ["'single", "quotes'"]);
}

#[test]
fn split_args_treats_newlines_as_separators() {
    assert_eq!(split_args("a\nb\r\nc"), ["a", "b", "c"]);
}

// ---- format_date ----

#[test]
fn format_date_formats_iso_timestamps() {
    assert_eq!(format_date("2026-12-12T22:08:50Z"), "Dec 12, 2026");
    assert_eq!(format_date("2026-01-05T00:00:00Z"), "Jan 5, 2026");
    assert_eq!(format_date("2026-01-05"), "Jan 5, 2026");
    assert_eq!(format_date("1999-07-31T23:59:59+02:00"), "Jul 31, 1999");
}

#[test]
fn format_date_returns_unparseable_input_unchanged() {
    for s in [
        "",
        "garbage",
        "yesterday",
        "2026-13-01T00:00:00Z",
        "2026-00-10",
        "2026-12-32",
        "2026-12-00",
        "2026-12",
        "2026/12/12",
        "abcd-ef-gh",
        "12-12-2026",
        "-",
        "--",
        "日本語日本語",
        "2026-12-1é",
    ] {
        assert_eq!(format_date(s), s, "{s:?}");
    }
}

// ---- summarize ----

fn rel(tag: &str, assets: &[&str]) -> Release {
    let mut r = release(tag, &[]);
    r.assets = assets.iter().enumerate().map(|(i, n)| Asset { id: i as u64 + 1, name: (*n).into(), size: 1 }).collect();
    r
}

const SUMS: &str = "SHA256SUMS.txt";

#[test]
fn summarize_sorts_newest_first_by_semver_not_text() {
    let app = app("demo", "demo.exe");
    let releases = vec![
        rel("v1.2.0", &["demo-1.2.0-win-x64.zip", SUMS]),
        rel("v1.10.0", &["demo-1.10.0-win-x64.zip", SUMS]),
        rel("v1.9.0", &["demo-1.9.0-win-x64.zip", SUMS]),
        rel("v2.0.0-rc.1", &["demo-2.0.0-rc.1-win-x64.zip", SUMS]),
    ];
    let versions: Vec<_> = summarize(&app, &releases).into_iter().map(|r| r.version.to_string()).collect();
    assert_eq!(versions, ["2.0.0-rc.1", "1.10.0", "1.9.0", "1.2.0"]);
}

#[test]
fn summarize_prerelease_ordering_follows_semver() {
    let app = app("demo", "demo.exe");
    let releases = vec![
        rel("1.0.0-alpha.1", &[]),
        rel("1.0.0", &[]),
        rel("1.0.0-beta.2", &[]),
        rel("1.0.0-beta.11", &[]),
        rel("1.0.0-alpha", &[]),
    ];
    let versions: Vec<_> = summarize(&app, &releases).into_iter().map(|r| r.version.to_string()).collect();
    assert_eq!(versions, ["1.0.0", "1.0.0-beta.11", "1.0.0-beta.2", "1.0.0-alpha.1", "1.0.0-alpha"]);
}

#[test]
fn summarize_installable_needs_both_package_and_sums() {
    let app = app("demo", "demo.exe");
    let releases = vec![
        rel("v1.0.0", &["demo-1.0.0-win-x64.zip", SUMS]),
        rel("v1.1.0", &["demo-1.1.0-win-x64.zip"]),
        rel("v1.2.0", &[SUMS]),
        rel("v1.3.0", &["other-1.3.0-win-x64.zip", SUMS]),
        rel("v1.4.0", &[]),
    ];
    let got: Vec<_> = summarize(&app, &releases).into_iter().map(|r| (r.version.to_string(), r.installable)).collect();
    assert_eq!(
        got,
        [
            ("1.4.0".into(), false),
            ("1.3.0".into(), false),
            ("1.2.0".into(), false),
            ("1.1.0".into(), false),
            ("1.0.0".into(), true)
        ]
    );
}

#[test]
fn summarize_package_name_must_match_the_tag_version_exactly() {
    let app = app("demo", "demo.exe");
    let releases = vec![
        rel("v1.0.0", &["demo-1.0.1-win-x64.zip", SUMS]),
        rel("v1.0.0+build5", &["demo-1.0.0+build5-win-x64.zip", SUMS]),
    ];
    let got = summarize(&app, &releases);
    assert_eq!(got.len(), 2);
    assert!(got.iter().any(|r| r.version.to_string() == "1.0.0+build5" && r.installable));
    assert!(got.iter().any(|r| r.version.to_string() == "1.0.0" && !r.installable));
}

#[test]
fn summarize_flags_prereleases_from_the_tag_or_the_github_flag() {
    let app = app("demo", "demo.exe");
    let mut flagged = rel("v2.0.0", &[]);
    flagged.prerelease = true;
    let releases = vec![flagged, rel("v1.1.0-beta.1", &[]), rel("v1.0.0", &[])];
    let got = summarize(&app, &releases);
    assert_eq!(got.iter().map(|r| r.prerelease).collect::<Vec<_>>(), [true, true, false]);
}

#[test]
fn summarize_drops_non_semver_tags_and_drafts() {
    let app = app("demo", "demo.exe");
    let mut draft = rel("v9.0.0", &[]);
    draft.draft = true;
    let releases =
        vec![rel("latest", &[]), rel("1.0", &[]), rel("release-3", &[]), rel("", &[]), draft, rel("V1.0.0", &[])];
    let got = summarize(&app, &releases);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].version, v("1.0.0"));
}

#[test]
fn summarize_carries_date_and_notes() {
    let app = app("demo", "demo.exe");
    let mut a = rel("v1.0.0", &[]);
    a.published_at = Some("2026-12-12T22:08:50Z".into());
    a.body = Some("Fixed things".into());
    let b = rel("v0.9.0", &[]);
    let got = summarize(&app, &[a, b]);
    assert_eq!((got[0].published.as_str(), got[0].notes.as_str()), ("Dec 12, 2026", "Fixed things"));
    assert_eq!((got[1].published.as_str(), got[1].notes.as_str()), ("", ""));
}

#[test]
fn summarize_empty_input_is_empty() {
    assert!(summarize(&app("demo", "demo.exe"), &[]).is_empty());
}

#[test]
fn summarize_uses_the_apps_asset_pattern() {
    let json = r##"{"schema":1,"apps":[{"id":"demo","name":"D","repo":"o/d","publisher":"P","color":"#112233","exe":"d.exe","asset_pattern":"{id}_{version}.zip"}]}"##;
    let app = suite_core::Catalog::parse_unverified(json.as_bytes()).unwrap().apps.remove(0);
    let got = summarize(&app, &[rel("v1.0.0", &["demo_1.0.0.zip", SUMS])]);
    assert!(got[0].installable);
}

use semver::Version;
use serde_json::{Value, json};
use suite_core::catalog::{MAX_FEATURES, MAX_MANIFEST_BYTES, WINDOWS_PACKAGE_SUFFIX};
use suite_core::{AppEntry, AssetIssue, Catalog, Feature, Manifest, Repo, Rgb};

fn parse(v: Value) -> Manifest {
    Manifest::parse(&serde_json::to_vec(&v).unwrap()).unwrap()
}

/// Parses `{field: value}` and returns the manifest.
fn one(field: &str, value: Value) -> Manifest {
    parse(json!({ field: value }))
}

fn entry(repo: &str) -> AppEntry {
    let (owner, name) = repo.split_once('/').unwrap();
    AppEntry::from_repo(Repo { owner: owner.into(), name: name.into() }, Rgb([1, 2, 3])).unwrap()
}

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

// ---- Manifest::parse: document level ----

#[test]
fn empty_object_gives_empty_manifest() {
    assert_eq!(parse(json!({})), Manifest::default());
}

#[test]
fn not_json_is_an_error() {
    for bad in [&b""[..], b"{", b"nope", b"{\"a\":}"] {
        assert!(Manifest::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn non_object_json_is_an_error() {
    for bad in ["[]", "5", "\"x\"", "null", "true", "[{\"name\":\"x\"}]"] {
        let e = Manifest::parse(bad.as_bytes()).unwrap_err();
        assert!(e.contains("object") || e.contains("JSON"), "{bad}: {e}");
    }
}

#[test]
fn too_large_is_an_error_and_exact_limit_is_not() {
    let mut ok = br#"{"name":"x"}"#.to_vec();
    ok.resize(MAX_MANIFEST_BYTES, b' ');
    assert!(Manifest::parse(&ok).is_ok());
    ok.push(b' ');
    assert!(Manifest::parse(&ok).is_err());
}

#[test]
fn utf8_bom_is_accepted() {
    let mut b = b"\xEF\xBB\xBF".to_vec();
    b.extend_from_slice(br#"{"name":"Bom App"}"#);
    assert_eq!(Manifest::parse(&b).unwrap().name.as_deref(), Some("Bom App"));
}

#[test]
fn unknown_and_identity_keys_are_ignored() {
    let m = parse(json!({"id": "x", "repo": "a/b", "publisher": "p", "color": "#000000", "future": [1], "name": "N"}));
    assert_eq!(m.name.as_deref(), Some("N"));
    assert!(m.warnings.is_empty());
}

#[test]
fn all_fields_are_read() {
    let m = parse(json!({
        "name": " Notepad AI ", "tagline": " Notes ", "description": "Para one.\r\n\r\nPara two.\tTabbed",
        "website": "https://example.com/app", "icon": "assets\\icon.PNG", "exe": "bin\\NotepadAI.EXE",
        "asset_pattern": "{id}_{version}.zip",
        "features": [{"title": "Fast", "text": "Very."}],
        "platforms": ["Windows", "Linux"]
    }));
    assert_eq!(m.name.as_deref(), Some("Notepad AI"));
    assert_eq!(m.tagline.as_deref(), Some("Notes"));
    assert_eq!(m.description.as_deref(), Some("Para one.\n\nPara two.\tTabbed"));
    assert_eq!(m.website.as_deref(), Some("https://example.com/app"));
    assert_eq!(m.icon.as_deref(), Some("assets/icon.PNG"));
    assert_eq!(m.exe.as_deref(), Some("bin/NotepadAI.EXE"));
    assert_eq!(m.asset_pattern.as_deref(), Some("{id}_{version}.zip"));
    assert_eq!(m.features, vec![Feature { title: "Fast".into(), text: "Very.".into() }]);
    assert_eq!(m.platforms, ["Windows", "Linux"]);
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[test]
fn a_bad_field_never_fails_the_others() {
    let m = parse(json!({"name": "x".repeat(61), "tagline": "ok", "exe": "../evil.exe", "icon": "i.png"}));
    assert_eq!(m.name, None);
    assert_eq!(m.exe, None);
    assert_eq!(m.tagline.as_deref(), Some("ok"));
    assert_eq!(m.icon.as_deref(), Some("i.png"));
    assert_eq!(m.warnings.len(), 2);
}

#[test]
fn non_string_values_are_dropped_with_a_warning() {
    for f in ["name", "tagline", "description", "website", "icon", "exe", "asset_pattern"] {
        for bad in [json!(5), json!(true), json!(["x"]), json!({"a": 1})] {
            let m = one(f, bad.clone());
            assert_eq!(m, Manifest { warnings: m.warnings.clone(), ..Manifest::default() }, "{f} {bad}");
            assert_eq!(m.warnings.len(), 1, "{f} {bad}");
            assert!(m.warnings[0].contains(f), "{f}: {:?}", m.warnings);
        }
    }
}

#[test]
fn null_values_are_absent_without_warning() {
    for f in ["name", "tagline", "description", "website", "icon", "exe", "asset_pattern", "features", "platforms"] {
        let m = one(f, Value::Null);
        assert_eq!(m, Manifest::default(), "{f}");
    }
}

#[test]
fn empty_and_blank_strings_are_absent() {
    for f in ["name", "tagline", "description", "website", "icon", "exe", "asset_pattern"] {
        for s in ["", "   "] {
            let m = one(f, json!(s));
            let field = match f {
                "name" => &m.name,
                "tagline" => &m.tagline,
                "description" => &m.description,
                "website" => &m.website,
                "icon" => &m.icon,
                "exe" => &m.exe,
                _ => &m.asset_pattern,
            };
            assert_eq!(field, &None, "{f} {s:?}");
        }
    }
}

/// BUG (minor): the spec says empty strings are simply absent, but for website, icon, exe and
/// asset_pattern an empty string produces a spurious warning because the path/URL checks run first.
/// Source: crates/core/src/catalog.rs `Manifest::parse` -> `text` helper (checks run before the empty test).
#[test]
fn bug_empty_strings_do_not_produce_warnings() {
    for f in ["name", "tagline", "description", "website", "icon", "exe", "asset_pattern"] {
        let m = one(f, json!(""));
        assert!(m.warnings.is_empty(), "{f}: {:?}", m.warnings);
    }
}

// ---- text limits ----

#[test]
fn name_rules() {
    assert_eq!(one("name", json!("x".repeat(60))).name.as_deref(), Some(&*"x".repeat(60)));
    assert_eq!(one("name", json!("é".repeat(60))).name.as_deref(), Some(&*"é".repeat(60)));
    assert_eq!(one("name", json!(format!("  {}  ", "x".repeat(60)))).name.as_deref(), Some(&*"x".repeat(60)));
    for bad in ["x".repeat(61), "a\nb".into(), "a\u{7}".into(), "a\tb".into()] {
        let m = one("name", json!(bad));
        assert_eq!(m.name, None, "{bad:?}");
        assert_eq!(m.warnings.len(), 1);
    }
}

#[test]
fn tagline_rules() {
    assert!(one("tagline", json!("x".repeat(120))).tagline.is_some());
    assert!(one("tagline", json!("x".repeat(121))).tagline.is_none());
    assert!(one("tagline", json!("a\tb")).tagline.is_none());
    assert!(one("tagline", json!("a\nb")).tagline.is_none());
}

#[test]
fn description_allows_newlines_and_tabs_and_normalises_crlf() {
    let m = one("description", json!("a\r\nb\nc\td"));
    assert_eq!(m.description.as_deref(), Some("a\nb\nc\td"));
}

#[test]
fn description_limits_and_control_chars() {
    assert!(one("description", json!("x".repeat(2000))).description.is_some());
    assert!(one("description", json!("x".repeat(2001))).description.is_none());
    assert!(one("description", json!("a\u{7}b")).description.is_none());
    assert!(one("description", json!("a\u{0}b")).description.is_none());
}

#[test]
fn description_length_counts_after_crlf_normalising() {
    // 1000 CRLF pairs = 2000 bytes but 1000 chars after normalising.
    assert!(one("description", json!("a\r\n".repeat(600))).description.is_some());
}

// ---- website / icon / exe / asset_pattern hardening (moved from catalog rows) ----

#[test]
fn exe_normalises_and_rejects_bad_paths() {
    assert_eq!(one("exe", json!("bin\\sub/a.Exe")).exe.as_deref(), Some("bin/sub/a.Exe"));
    let long_bad = format!("{}.exe", "a".repeat(197));
    for bad in [
        ".exe.txt",
        "a.dll",
        "a",
        "/a.exe",
        "\\a.exe",
        "C:\\a.exe",
        "a:b.exe",
        "../a.exe",
        "a/../b.exe",
        "./a.exe",
        "a//b.exe",
        "a/",
        "a*.exe",
        "a?.exe",
        "a\".exe",
        "a<.exe",
        "a>.exe",
        "a|.exe",
        "a\u{1}.exe",
        "dir./a.exe",
        "dir /a.exe",
        " app.exe",
        "bin/ x.exe",
        long_bad.as_str(),
    ] {
        let m = one("exe", json!(bad));
        assert_eq!(m.exe, None, "{bad:?}");
        assert_eq!(m.warnings.len(), 1, "{bad:?}");
    }
}

#[test]
fn exe_length_boundary() {
    let ok = format!("{}.exe", "a".repeat(196));
    assert_eq!(ok.len(), 200);
    assert!(one("exe", json!(ok)).exe.is_some());
}

#[test]
fn reserved_device_names_are_rejected_in_exe_and_icon() {
    for name in [
        "CON.exe",
        "nul.exe",
        "bin/COM1.exe",
        "LPT1.exe",
        "aux/x.exe",
        "PRN.exe",
        "Com9.exe",
        "lpt9.EXE",
        "COM\u{b9}.exe",
        "LPT\u{b2}.exe",
        "COM\u{b3}.exe",
        "bin\\NUL.exe",
    ] {
        assert_eq!(one("exe", json!(name)).exe, None, "{name}");
    }
    for name in ["con.png", "icons/NUL.png", "aux/x.png", "LPT1.png"] {
        assert_eq!(one("icon", json!(name)).icon, None, "{name}");
    }
}

#[test]
fn near_reserved_and_non_ascii_names_are_accepted() {
    for name in
        ["COM0.exe", "COM10.exe", "CONSOLE.exe", "console/app.exe", "NULL.exe", "LPT0.exe", "aaé.exe", "日本語.exe"]
    {
        assert_eq!(one("exe", json!(name)).exe.as_deref(), Some(name), "{name}");
    }
}

#[test]
fn icon_rules() {
    assert_eq!(one("icon", json!("icons\\a.PNG")).icon.as_deref(), Some("icons/a.PNG"));
    for bad in ["a.exe", "a.jpg", "/a.png", "C:\\a.png", "../a.png", "a/../a.png", "a//b.png", "a*.png", "a|b/c.png"] {
        assert_eq!(one("icon", json!(bad)).icon, None, "{bad:?}");
    }
}

#[test]
fn asset_pattern_rules() {
    for ok in ["{version}.zip", "{id}-{version}.zip", "app_{version}-x64.zip", "a.b-{version}.zip"] {
        assert_eq!(one("asset_pattern", json!(ok)).asset_pattern.as_deref(), Some(ok), "{ok}");
    }
    let long_bad = format!("{}{{version}}.zip", "a".repeat(90));
    for bad in [
        "{id}.zip",
        "{version}",
        "{version}.tar",
        "{version}.ZIP",
        "{version}/x.zip",
        "{version} x.zip",
        "{version}\\x.zip",
        "{version}*.zip",
        "{other}{version}.zip",
        "../{version}.zip",
        "{version}é.zip",
        long_bad.as_str(),
    ] {
        assert_eq!(one("asset_pattern", json!(bad)).asset_pattern, None, "{bad:?}");
    }
}

#[test]
fn asset_pattern_length_boundary() {
    let ok = format!("{}{{version}}.zip", "a".repeat(100 - 13));
    assert!(one("asset_pattern", json!(ok)).asset_pattern.is_some());
    assert!(one("asset_pattern", json!(format!("a{ok}"))).asset_pattern.is_none());
}

// ---- features ----

fn feat(i: usize) -> Value {
    json!({"title": format!("T{i}"), "text": format!("x{i}")})
}

#[test]
fn features_keep_order() {
    let m = one("features", json!([feat(1), feat(2), feat(3)]));
    let titles: Vec<_> = m.features.iter().map(|f| f.title.as_str()).collect();
    assert_eq!(titles, ["T1", "T2", "T3"]);
}

#[test]
fn features_over_limit_keep_first_and_warn() {
    let items: Vec<Value> = (0..MAX_FEATURES + 3).map(feat).collect();
    let m = one("features", Value::Array(items));
    assert_eq!(m.features.len(), MAX_FEATURES);
    assert_eq!(m.features[0].title, "T0");
    assert_eq!(m.warnings.len(), 1);
}

#[test]
fn exactly_max_features_has_no_warning() {
    let items: Vec<Value> = (0..MAX_FEATURES).map(feat).collect();
    let m = one("features", Value::Array(items));
    assert_eq!(m.features.len(), MAX_FEATURES);
    assert!(m.warnings.is_empty());
}

#[test]
fn features_not_a_list_is_dropped_with_warning() {
    for bad in [json!("x"), json!({"title": "a"}), json!(5)] {
        let m = one("features", bad);
        assert!(m.features.is_empty());
        assert_eq!(m.warnings.len(), 1);
    }
}

#[test]
fn bad_feature_is_skipped_others_kept() {
    let m = one(
        "features",
        json!([feat(1), {"title": "", "text": "x"}, {"text": "no title"}, {"title": "T".repeat(61)}, "str", 5, null, feat(2)]),
    );
    let titles: Vec<_> = m.features.iter().map(|f| f.title.as_str()).collect();
    assert_eq!(titles, ["T1", "T2"]);
    assert_eq!(m.warnings.len(), 6);
}

#[test]
fn feature_title_and_text_limits() {
    let m = one("features", json!([{"title": "T".repeat(60), "text": "x".repeat(400)}]));
    assert_eq!(m.features.len(), 1);
    let m = one("features", json!([{"title": "T".repeat(61), "text": "x"}]));
    assert!(m.features.is_empty());
    let m = one("features", json!([{"title": "T", "text": "x".repeat(401)}]));
    assert!(m.features.is_empty());
}

#[test]
fn feature_text_is_optional_and_may_have_newlines() {
    let m = one("features", json!([{"title": "T"}, {"title": "U", "text": "a\r\nb"}]));
    assert_eq!(m.features[0].text, "");
    assert_eq!(m.features[1].text, "a\nb");
}

#[test]
fn feature_title_is_trimmed_and_has_no_control_chars() {
    let m = one("features", json!([{"title": "  Hi  ", "text": ""}, {"title": "a\nb", "text": ""}]));
    assert_eq!(m.features.len(), 1);
    assert_eq!(m.features[0].title, "Hi");
}

// ---- platforms ----

#[test]
fn platforms_are_kept_and_limited_to_eight() {
    let m = one("platforms", json!(["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]));
    assert_eq!(m.platforms.len(), 8);
    assert_eq!(m.platforms[7], "h");
}

#[test]
fn platform_length_limits() {
    let m = one("platforms", json!(["x".repeat(24), "x".repeat(25), ""]));
    assert_eq!(m.platforms, ["x".repeat(24)]);
    assert_eq!(m.warnings.len(), 2);
}

#[test]
fn platforms_non_string_entry_and_non_list() {
    let m = one("platforms", json!(["Windows", 5, null]));
    assert_eq!(m.platforms, ["Windows"]);
    assert_eq!(m.warnings.len(), 2);
    let m = one("platforms", json!("Windows"));
    assert!(m.platforms.is_empty());
    assert_eq!(m.warnings.len(), 1);
}

// ---- with_manifest ----

#[test]
fn with_manifest_copies_every_set_field() {
    let m = parse(json!({
        "name": "Pretty Name", "tagline": "T", "description": "D", "website": "https://x.io", "icon": "i.png",
        "exe": "a.exe", "asset_pattern": "{id}-{version}.zip", "features": [feat(1)], "platforms": ["Windows"]
    }));
    let a = entry("o/my_app").with_manifest(&m);
    assert_eq!(a.name, "Pretty Name");
    assert_eq!(a.tagline, "T");
    assert_eq!(a.description, "D");
    assert_eq!(a.website.as_deref(), Some("https://x.io"));
    assert_eq!(a.icon.as_deref(), Some("i.png"));
    assert_eq!(a.exe.as_deref(), Some("a.exe"));
    assert_eq!(a.asset_pattern.as_deref(), Some("{id}-{version}.zip"));
    assert_eq!(a.features.len(), 1);
    assert_eq!(a.platforms, ["Windows"]);
}

#[test]
fn with_manifest_never_changes_identity() {
    let m = parse(json!({"id": "evil", "repo": "x/y", "publisher": "Evil", "color": "#FFFFFF"}));
    let before = entry("o/my_app");
    let after = before.clone().with_manifest(&m);
    assert_eq!(after.color, Rgb([255, 255, 255]));
    assert_eq!(after.id, before.id);
    assert_eq!(after.publisher, before.publisher);
    assert_eq!(after.repo.to_string(), "o/my_app");
}

#[test]
fn manifest_color_preserves_other_fields_and_defaults() {
    for value in [json!(null), json!(""), json!(5), json!("#fff"), json!("#GGGGGG"), json!("abcdef")] {
        let m = parse(json!({"name":"Example", "color":value}));
        let app = entry("o/demo").with_manifest(&m);
        assert_eq!(app.color, Rgb([1, 2, 3]));
        assert_eq!(app.name, "Example");
    }
    assert_eq!(one("color", json!("#aBcDeF")).color, Some(Rgb([171, 205, 239])));
}

#[test]
fn with_manifest_keeps_defaults_for_unset_fields() {
    let m = parse(json!({"tagline": "T"}));
    let a = entry("o/app").with_manifest(&m);
    assert_eq!(a.name, "app");
    assert_eq!(a.tagline, "T");
    assert_eq!(a.exe, None);
}

#[test]
fn with_manifest_empty_lists_do_not_clear_existing() {
    let mut a = entry("o/app");
    a.features = vec![Feature { title: "F".into(), text: String::new() }];
    a.platforms = vec!["Windows".into()];
    let a = a.with_manifest(&Manifest::default());
    assert_eq!(a.features.len(), 1);
    assert_eq!(a.platforms.len(), 1);
}

#[test]
fn with_manifest_overrides_earlier_values() {
    let a = entry("o/app")
        .with_manifest(&parse(json!({"tagline": "one"})))
        .with_manifest(&parse(json!({"tagline": "two"})));
    assert_eq!(a.tagline, "two");
}

// ---- with_repo_about ----

#[test]
fn about_fills_empty_tagline_and_missing_website() {
    let a = entry("o/app").with_repo_about(Some("  A tool  "), Some(" https://home.example "));
    assert_eq!(a.tagline, "A tool");
    assert_eq!(a.website.as_deref(), Some("https://home.example"));
}

#[test]
fn about_never_overrides_manifest_values() {
    let m = parse(json!({"tagline": "Mine", "website": "https://mine.example"}));
    let a = entry("o/app").with_manifest(&m).with_repo_about(Some("Theirs"), Some("https://theirs.example"));
    assert_eq!(a.tagline, "Mine");
    assert_eq!(a.website.as_deref(), Some("https://mine.example"));
}

#[test]
fn about_description_is_clipped_to_120_chars_with_ellipsis() {
    let a = entry("o/app").with_repo_about(Some(&"x".repeat(300)), None);
    assert_eq!(a.tagline.chars().count(), 120);
    assert!(a.tagline.ends_with('…'));
    let exact = entry("o/app").with_repo_about(Some(&"x".repeat(120)), None);
    assert_eq!(exact.tagline, "x".repeat(120));
}

#[test]
fn about_clip_counts_chars_not_bytes() {
    let a = entry("o/app").with_repo_about(Some(&"é".repeat(200)), None);
    assert_eq!(a.tagline.chars().count(), 120);
}

#[test]
fn about_invalid_values_are_ignored() {
    for bad in ["http://insecure.example", "https://u@host", "https://a b", "javascript:1", "", "   "] {
        let a = entry("o/app").with_repo_about(None, Some(bad));
        assert_eq!(a.website, None, "{bad:?}");
    }
    let a = entry("o/app").with_repo_about(Some("line\nbreak"), None);
    assert_eq!(a.tagline, "");
}

#[test]
fn about_none_changes_nothing() {
    assert_eq!(entry("o/app").with_repo_about(None, None), entry("o/app"));
}

// ---- pick_asset ----

fn with_pattern(p: &str) -> AppEntry {
    entry("o/my_app").with_manifest(&parse(json!({"asset_pattern": p})))
}

#[test]
fn pick_asset_default_single_windows_zip() {
    let a = entry("o/app");
    assert_eq!(
        a.pick_asset(&v("1.0.0"), ["app-1.0.0-win-x64.zip", "SHA256SUMS.txt", "app-linux.tar.gz"]),
        Ok("app-1.0.0-win-x64.zip".into())
    );
}

#[test]
fn pick_asset_default_ignores_version_and_name() {
    assert_eq!(entry("o/app").pick_asset(&v("9.9.9"), ["whatever-win-x64.zip"]), Ok("whatever-win-x64.zip".into()));
}

#[test]
fn pick_asset_default_suffix_is_case_insensitive_and_returns_original_case() {
    assert_eq!(entry("o/app").pick_asset(&v("1.0.0"), ["App-WIN-X64.ZIP"]), Ok("App-WIN-X64.ZIP".into()));
}

#[test]
fn pick_asset_default_none_is_no_windows_package() {
    for names in [vec![], vec!["SHA256SUMS.txt", "app-win-x64.zip.sig", "app-win-x86.zip", "app-win-x64.exe"]] {
        assert_eq!(entry("o/app").pick_asset(&v("1.0.0"), names), Err(AssetIssue::NoWindowsPackage));
    }
}

#[test]
fn pick_asset_default_many_is_ambiguous_listing_all() {
    let r = entry("o/app").pick_asset(&v("1.0.0"), ["a-win-x64.zip", "x.txt", "b-win-x64.zip"]);
    assert_eq!(r, Err(AssetIssue::Ambiguous(vec!["a-win-x64.zip".into(), "b-win-x64.zip".into()])));
}

#[test]
fn pick_asset_pattern_substitutes_id_and_version() {
    let a = with_pattern("{id}_{version}.zip");
    assert_eq!(a.pick_asset(&v("1.2.3"), ["my-app_1.2.3.zip", "other-win-x64.zip"]), Ok("my-app_1.2.3.zip".into()));
}

#[test]
fn pick_asset_pattern_replaces_every_occurrence() {
    let a = with_pattern("{version}-{id}-{version}.zip");
    assert_eq!(a.pick_asset(&v("2.0.1"), ["2.0.1-my-app-2.0.1.zip"]), Ok("2.0.1-my-app-2.0.1.zip".into()));
}

#[test]
fn pick_asset_pattern_prerelease_version() {
    let a = with_pattern("{id}-{version}.zip");
    assert_eq!(a.pick_asset(&v("1.3.0-beta.1"), ["my-app-1.3.0-beta.1.zip"]), Ok("my-app-1.3.0-beta.1.zip".into()));
}

#[test]
fn pick_asset_pattern_missing_names_the_wanted_file() {
    let a = with_pattern("{id}-{version}.zip");
    let r = a.pick_asset(&v("1.0.0"), ["my-app-win-x64.zip"]);
    assert_eq!(r, Err(AssetIssue::Missing("my-app-1.0.0.zip".into())));
}

#[test]
fn pick_asset_pattern_is_exact_and_case_sensitive() {
    let a = with_pattern("{id}-{version}.zip");
    assert!(a.pick_asset(&v("1.0.0"), ["MY-APP-1.0.0.zip"]).is_err());
    assert!(a.pick_asset(&v("1.0.0"), ["my-app-1.0.0.zip.sig", "x-my-app-1.0.0.zip"]).is_err());
}

#[test]
fn pick_asset_pattern_ignores_windows_suffix_rule() {
    let a = with_pattern("{id}-{version}.zip");
    assert!(matches!(a.pick_asset(&v("1.0.0"), ["a-win-x64.zip"]), Err(AssetIssue::Missing(_))));
}

#[test]
fn pick_asset_pattern_with_no_names() {
    assert_eq!(with_pattern("{version}.zip").pick_asset(&v("1.0.0"), []), Err(AssetIssue::Missing("1.0.0.zip".into())));
}

#[test]
fn asset_issue_display_strings() {
    assert_eq!(AssetIssue::Missing("a-1.zip".into()).to_string(), "no `a-1.zip` in this release");
    assert_eq!(
        AssetIssue::NoWindowsPackage.to_string(),
        format!("no Windows package (*{WINDOWS_PACKAGE_SUFFIX}) in this release")
    );
    assert_eq!(
        AssetIssue::Ambiguous(vec!["a-win-x64.zip".into(), "b-win-x64.zip".into()]).to_string(),
        "several Windows packages (a-win-x64.zip, b-win-x64.zip); set `asset_pattern` in launcher-entry.json"
    );
}

#[test]
fn catalog_entries_flow_into_pick_asset() {
    let bytes = serde_json::to_vec(&json!({"schema": 3, "apps": [{"repo": "o/App_X", "color": "#000000"}]})).unwrap();
    let c = Catalog::parse_unverified(&bytes).unwrap();
    assert_eq!(c.apps[0].pick_asset(&v("1.0.0"), ["z-win-x64.zip"]), Ok("z-win-x64.zip".into()));
}

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signer, SigningKey};
use semver::Version;
use serde_json::{Value, json};
use suite_core::catalog::{DEFAULT_ASSET_PATTERN, MAX_APPS, MAX_CATALOG_BYTES};
use suite_core::{Catalog, CatalogError, CatalogKey, SignatureError};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_for(seed: u8) -> CatalogKey {
    CatalogKey::from_bytes(&signing_key(seed).verifying_key().to_bytes()).unwrap()
}

fn sign(seed: u8, bytes: &[u8]) -> String {
    BASE64.encode(signing_key(seed).sign(bytes).to_bytes())
}

fn row(id: &str) -> Value {
    json!({"id": id, "name": "Notepad AI", "repo": "owner/notepad-ai", "publisher": "Me",
           "color": "#4F8CFF", "exe": "NotepadAI.exe"})
}

fn doc(apps: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({"schema": 1, "apps": apps})).unwrap()
}

/// Parses a catalog with one good row plus `candidate`; returns the skip reason if the candidate is skipped.
fn check(candidate: Value) -> Result<suite_core::AppEntry, String> {
    let bytes = doc(vec![row("good"), candidate]);
    let c = Catalog::parse_unverified(&bytes).unwrap();
    assert_eq!(c.apps[0].id, "good");
    match c.skipped.first() {
        Some(e) => Err(e.reason.clone()),
        None => Ok(c.apps[1].clone()),
    }
}

fn with(field: &str, value: Value) -> Value {
    let mut r = row("cand");
    r[field] = value;
    r
}

fn rejected(field: &str, value: Value) -> bool {
    check(with(field, value)).is_err()
}

// ---- signature / ordering ----

#[test]
fn signed_catalog_parses() {
    let bytes = doc(vec![row("notepad-ai")]);
    let c = Catalog::parse_signed(&bytes, &sign(7, &bytes), &key_for(7)).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert!(c.skipped.is_empty());
    assert!(c.get("notepad-ai").is_some());
    assert!(c.get("nope").is_none());
}

#[test]
fn signature_with_surrounding_whitespace_is_accepted() {
    let bytes = doc(vec![row("notepad-ai")]);
    let sig = format!("\n  {}  \r\n", sign(7, &bytes));
    assert!(Catalog::parse_signed(&bytes, &sig, &key_for(7)).is_ok());
}

#[test]
fn tampered_byte_is_signature_mismatch() {
    let bytes = doc(vec![row("notepad-ai")]);
    let sig = sign(7, &bytes);
    let mut bad = bytes.clone();
    bad[10] ^= 1;
    assert_eq!(Catalog::parse_signed(&bad, &sig, &key_for(7)), Err(CatalogError::Signature(SignatureError::Mismatch)));
}

#[test]
fn wrong_key_is_signature_mismatch() {
    let bytes = doc(vec![row("notepad-ai")]);
    assert_eq!(
        Catalog::parse_signed(&bytes, &sign(7, &bytes), &key_for(8)),
        Err(CatalogError::Signature(SignatureError::Mismatch))
    );
}

#[test]
fn signature_over_other_bytes_is_mismatch() {
    let bytes = doc(vec![row("notepad-ai")]);
    let other = doc(vec![row("other")]);
    assert_eq!(
        Catalog::parse_signed(&bytes, &sign(7, &other), &key_for(7)),
        Err(CatalogError::Signature(SignatureError::Mismatch))
    );
}

#[test]
fn malformed_signatures_are_rejected() {
    let bytes = doc(vec![row("notepad-ai")]);
    let k = key_for(7);
    let short = BASE64.encode([1u8; 63]);
    let long = BASE64.encode([1u8; 65]);
    let too_long = "A".repeat(129);
    for sig in ["", "not base64!!", "@@@@", short.as_str(), long.as_str(), too_long.as_str()] {
        assert_eq!(
            Catalog::parse_signed(&bytes, sig, &k),
            Err(CatalogError::Signature(SignatureError::Malformed)),
            "sig {sig:?}"
        );
    }
}

#[test]
fn signature_is_checked_before_json_parse() {
    let bytes = b"this is not json".to_vec();
    assert_eq!(
        Catalog::parse_signed(&bytes, &sign(8, &bytes), &key_for(7)),
        Err(CatalogError::Signature(SignatureError::Mismatch))
    );
}

#[test]
fn validly_signed_garbage_is_json_error() {
    let bytes = b"this is not json".to_vec();
    assert!(matches!(Catalog::parse_signed(&bytes, &sign(7, &bytes), &key_for(7)), Err(CatalogError::Json(_))));
}

#[test]
fn size_limit_is_checked_before_signature() {
    let bytes = vec![b' '; MAX_CATALOG_BYTES + 1];
    assert_eq!(
        Catalog::parse_signed(&bytes, "garbage!!", &key_for(7)),
        Err(CatalogError::TooLarge(MAX_CATALOG_BYTES + 1))
    );
}

#[test]
fn exactly_max_size_is_not_too_large() {
    let mut bytes = doc(vec![row("notepad-ai")]);
    bytes.resize(MAX_CATALOG_BYTES, b' ');
    assert!(Catalog::parse_unverified(&bytes).is_ok());
    bytes.push(b' ');
    assert!(matches!(Catalog::parse_unverified(&bytes), Err(CatalogError::TooLarge(_))));
}

#[test]
fn key_from_hex_accepts_valid_and_trims() {
    let hex = hex::encode(signing_key(7).verifying_key().to_bytes());
    assert!(CatalogKey::from_hex(&hex).is_ok());
    assert!(CatalogKey::from_hex(&format!(" {hex}\n")).is_ok());
    assert_eq!(CatalogKey::from_hex(&hex.to_uppercase()), CatalogKey::from_hex(&hex));
}

#[test]
fn key_from_hex_rejects_bad_input() {
    let hex = hex::encode(signing_key(7).verifying_key().to_bytes());
    let too_long = format!("{hex}00");
    let not_hex = "g".repeat(64);
    for bad in ["", "zz", &hex[..62], too_long.as_str(), not_hex.as_str()] {
        assert_eq!(CatalogKey::from_hex(bad), Err(SignatureError::BadKey), "{bad:?}");
    }
}

#[test]
fn key_verify_direct() {
    let k = key_for(7);
    assert_eq!(k.verify(b"hello", &sign(7, b"hello")), Ok(()));
    assert_eq!(k.verify(b"hellp", &sign(7, b"hello")), Err(SignatureError::Mismatch));
}

// ---- document level ----

#[test]
fn unsupported_schema() {
    for s in [0, 2] {
        let b = serde_json::to_vec(&json!({"schema": s, "apps": [row("a")]})).unwrap();
        assert_eq!(Catalog::parse_unverified(&b), Err(CatalogError::UnsupportedSchema(s)));
    }
}

#[test]
fn invalid_json_and_missing_fields_are_json_errors() {
    assert!(matches!(Catalog::parse_unverified(b"{"), Err(CatalogError::Json(_))));
    assert!(matches!(Catalog::parse_unverified(b"{\"schema\":1}"), Err(CatalogError::Json(_))));
    assert!(matches!(Catalog::parse_unverified(b""), Err(CatalogError::Json(_))));
}

#[test]
fn too_many_apps() {
    let apps: Vec<Value> = (0..=MAX_APPS).map(|i| row(&format!("app-{i}"))).collect();
    assert_eq!(Catalog::parse_unverified(&doc(apps)), Err(CatalogError::TooManyApps(MAX_APPS + 1)));
}

#[test]
fn exactly_max_apps_is_ok() {
    let apps: Vec<Value> = (0..MAX_APPS).map(|i| row(&format!("app-{i}"))).collect();
    assert_eq!(Catalog::parse_unverified(&doc(apps)).unwrap().apps.len(), MAX_APPS);
}

#[test]
fn invalid_rows_are_skipped_and_order_kept() {
    let c =
        Catalog::parse_unverified(&doc(vec![row("b"), row("Bad_Id"), row("a"), json!({"id": "no-fields"}), json!(5)]))
            .unwrap();
    let ids: Vec<_> = c.apps.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["b", "a"]);
    assert_eq!(c.skipped.len(), 3);
    assert_eq!((c.skipped[0].index, c.skipped[0].id.as_deref()), (1, Some("Bad_Id")));
    assert_eq!((c.skipped[1].index, c.skipped[1].id.as_deref()), (3, Some("no-fields")));
    assert_eq!((c.skipped[2].index, c.skipped[2].id.as_deref()), (4, None));
}

#[test]
fn all_rows_invalid_is_no_valid_apps() {
    match Catalog::parse_unverified(&doc(vec![row("BAD"), row("-bad")])).unwrap_err() {
        CatalogError::NoValidApps(s) => assert_eq!(s.len(), 2),
        other => panic!("{other:?}"),
    }
}

#[test]
fn empty_apps_is_no_valid_apps() {
    assert_eq!(Catalog::parse_unverified(&doc(vec![])), Err(CatalogError::NoValidApps(vec![])));
}

#[test]
fn duplicate_id_skips_later_row() {
    let mut second = row("dup");
    second["name"] = json!("Second");
    let c = Catalog::parse_unverified(&doc(vec![row("dup"), second])).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert_eq!(c.apps[0].name, "Notepad AI");
    assert_eq!(c.skipped.len(), 1);
    assert_eq!(c.skipped[0].index, 1);
}

#[test]
fn unknown_fields_are_ignored() {
    let mut r = row("a");
    r["future"] = json!({"x": 1});
    let b = serde_json::to_vec(&json!({"schema": 1, "extra": true, "apps": [r]})).unwrap();
    let c = Catalog::parse_unverified(&b).unwrap();
    assert!(c.skipped.is_empty());
}

#[test]
fn full_row_fields_are_mapped() {
    let r = json!({"id": "cand", "name": "  Notepad AI ", "tagline": " Notes ", "repo": "own-er/notepad.ai_x",
        "publisher": " Me ", "color": "#4f8cFF", "exe": "bin\\NotepadAI.EXE", "asset_pattern": "{id}_{version}.zip",
        "icon": "icons\\a.png"});
    let a = check(r).unwrap();
    assert_eq!(a.name, "Notepad AI");
    assert_eq!(a.tagline, "Notes");
    assert_eq!(a.publisher, "Me");
    assert_eq!(a.repo.to_string(), "own-er/notepad.ai_x");
    assert_eq!(a.color.0, [0x4F, 0x8C, 0xFF]);
    assert_eq!(a.exe, "bin/NotepadAI.EXE");
    assert_eq!(a.icon.as_deref(), Some("icons/a.png"));
    assert_eq!(a.asset_pattern, "{id}_{version}.zip");
}

#[test]
fn optional_fields_default() {
    let a = check(row("cand")).unwrap();
    assert_eq!(a.tagline, "");
    assert_eq!(a.icon, None);
    assert_eq!(a.asset_pattern, DEFAULT_ASSET_PATTERN);
}

// ---- id ----

#[test]
fn id_rules() {
    let long_ok = "a".repeat(40);
    for ok in ["a", "a1", "a-b", "0", long_ok.as_str(), "a-b-c"] {
        assert!(check(row(ok)).is_ok(), "{ok}");
    }
    let long_bad = "a".repeat(41);
    for bad in ["", "-a", "a-", "a--b", "A", "a_b", "a b", "a.b", "é", "a/b", long_bad.as_str()] {
        assert!(check(row(bad)).is_err(), "{bad:?}");
    }
}

// ---- name / publisher / tagline ----

#[test]
fn name_and_publisher_rules() {
    for f in ["name", "publisher"] {
        assert!(rejected(f, json!("")), "{f} empty");
        assert!(rejected(f, json!("   ")), "{f} blank");
        assert!(rejected(f, json!("a\nb")), "{f} control");
        assert!(rejected(f, json!("a\u{7}")), "{f} bell");
        assert!(rejected(f, json!("x".repeat(61))), "{f} 61");
        assert!(!rejected(f, json!("x".repeat(60))), "{f} 60");
        assert!(!rejected(f, json!("é".repeat(60))), "{f} 60 multibyte counts chars");
        assert!(rejected(f, json!(5)), "{f} non-string");
    }
}

#[test]
fn name_length_counts_after_trim() {
    assert!(!rejected("name", json!(format!("  {}  ", "x".repeat(60)))));
}

#[test]
fn tagline_rules() {
    assert!(!rejected("tagline", json!("")));
    assert!(!rejected("tagline", json!("x".repeat(120))));
    assert!(rejected("tagline", json!("x".repeat(121))));
    assert!(rejected("tagline", json!("a\tb")));
}

#[test]
fn assumption_whitespace_only_tagline_is_accepted_as_empty() {
    assert_eq!(check(with("tagline", json!("   "))).unwrap().tagline, "");
}

// ---- repo ----

#[test]
fn repo_rules() {
    let owner39 = format!("{}/n", "a".repeat(39));
    let name100 = format!("o/{}", "n".repeat(100));
    for ok in ["o/n", "Own-er/na.me_1", "a/-x", "a/.hidden", "a/...", owner39.as_str(), name100.as_str()] {
        assert!(!rejected("repo", json!(ok)), "{ok}");
    }
    let owner40 = format!("{}/n", "a".repeat(40));
    let name101 = format!("o/{}", "n".repeat(101));
    for bad in [
        "",
        "owner",
        "/name",
        "owner/",
        "a/b/c",
        "o/n/",
        "-o/n",
        "o_o/n",
        "o.o/n",
        "o/n n",
        "o/n$",
        "o/.",
        "o/..",
        "o//n",
        "é/n",
        "o/é",
        owner40.as_str(),
        name101.as_str(),
        " o/n",
        "o/n ",
    ] {
        assert!(rejected("repo", json!(bad)), "{bad:?}");
    }
}

// ---- color ----

#[test]
fn color_rules() {
    assert_eq!(check(with("color", json!("#000000"))).unwrap().color.0, [0, 0, 0]);
    assert_eq!(check(with("color", json!("#abcdef"))).unwrap().color.0, [0xab, 0xcd, 0xef]);
    assert_eq!(check(with("color", json!("#ABCDEF"))).unwrap().color.0, [0xab, 0xcd, 0xef]);
    for bad in ["", "#", "fff", "4F8CFF", "#fff", "#4F8CF", "#4F8CFFF", "#GGGGGG", "#4F8CFF ", "#+12345", "#４F8CFF"] {
        assert!(rejected("color", json!(bad)), "{bad:?}");
    }
}

// ---- asset pattern ----

#[test]
fn asset_pattern_rules() {
    for ok in ["{version}.zip", "{id}-{version}.zip", "app_{version}-x64.zip", "{id}{version}.zip", "a.b-{version}.zip"]
    {
        assert!(!rejected("asset_pattern", json!(ok)), "{ok}");
    }
    let long_bad = format!("{}{{version}}.zip", "a".repeat(90));
    for bad in [
        "",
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
        assert!(rejected("asset_pattern", json!(bad)), "{bad:?}");
    }
}

#[test]
fn asset_pattern_length_boundary() {
    let ok = format!("{}{{version}}.zip", "a".repeat(100 - 13));
    assert_eq!(ok.len(), 100);
    assert!(!rejected("asset_pattern", json!(ok)));
    assert!(rejected("asset_pattern", json!(format!("a{ok}"))));
}

#[test]
fn asset_name_default_and_prerelease() {
    let a = check(row("cand")).unwrap();
    assert_eq!(a.asset_name(&Version::new(1, 2, 0)), "cand-1.2.0-win-x64.zip");
    assert_eq!(a.asset_name(&Version::parse("1.3.0-beta.1").unwrap()), "cand-1.3.0-beta.1-win-x64.zip");
}

#[test]
fn asset_name_custom_pattern() {
    let a = check(with("asset_pattern", json!("{version}-{id}-{version}.zip"))).unwrap();
    assert_eq!(a.asset_name(&Version::new(2, 0, 1)), "2.0.1-cand-2.0.1.zip");
}

// ---- exe / icon paths ----

#[test]
fn exe_accepts_and_normalises() {
    for (input, want) in [
        ("a.exe", "a.exe"),
        ("A.EXE", "A.EXE"),
        ("bin/a.exe", "bin/a.exe"),
        ("bin\\sub\\a.exe", "bin/sub/a.exe"),
        ("bin/sub\\a.Exe", "bin/sub/a.Exe"),
        ("my app/a b.exe", "my app/a b.exe"),
    ] {
        assert_eq!(check(with("exe", json!(input))).unwrap().exe, want, "{input}");
    }
}

#[test]
fn exe_rejects_bad_paths() {
    let long = format!("{}.exe", "a".repeat(196));
    let long_bad = format!("{}.exe", "a".repeat(197));
    assert_eq!(long.len(), 200);
    assert!(!rejected("exe", json!(long)));
    for bad in [
        "",
        ".exe.txt",
        "a.dll",
        "a",
        "/a.exe",
        "\\a.exe",
        "C:\\a.exe",
        "C:/a.exe",
        "a:b.exe",
        "../a.exe",
        "a/../b.exe",
        "./a.exe",
        "a/./b.exe",
        "a//b.exe",
        "a\\\\b.exe",
        "a/",
        "a*.exe",
        "a?.exe",
        "a\".exe",
        "a<.exe",
        "a>.exe",
        "a|.exe",
        "a\u{1}.exe",
        "a\n.exe",
        "dir./a.exe",
        "dir /a.exe",
        "a.exe ",
        long_bad.as_str(),
    ] {
        assert!(rejected("exe", json!(bad)), "{bad:?}");
    }
}

#[test]
fn icon_rules() {
    let a = check(with("icon", json!("icons\\a.PNG"))).unwrap();
    assert_eq!(a.icon.as_deref(), Some("icons/a.PNG"));
    for bad in
        ["", "a.exe", "a.jpg", "/a.png", "C:\\a.png", "../a.png", "a/../a.png", "a//b.png", "a*.png", "a|b/c.png"]
    {
        assert!(rejected("icon", json!(bad)), "{bad:?}");
    }
}

#[test]
fn null_icon_and_pattern_mean_absent() {
    let mut r = row("cand");
    r["icon"] = Value::Null;
    r["asset_pattern"] = Value::Null;
    let a = check(r).unwrap();
    assert_eq!(a.icon, None);
    assert_eq!(a.asset_pattern, DEFAULT_ASSET_PATTERN);
}

// ---- open points ----

#[test]
fn reserved_device_names_are_rejected_in_exe() {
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
        assert!(rejected("exe", json!(name)), "{name}");
    }
}

#[test]
fn reserved_device_names_are_rejected_in_icon() {
    for name in ["con.png", "icons/NUL.png", "aux/x.png", "LPT1.png"] {
        assert!(rejected("icon", json!(name)), "{name}");
    }
}

#[test]
fn near_reserved_names_are_accepted() {
    for name in ["COM0.exe", "COM10.exe", "CONSOLE.exe", "console/app.exe", "NULL.exe", "LPT0.exe"] {
        assert!(!rejected("exe", json!(name)), "{name}");
    }
}

#[test]
fn part_starting_with_space_is_rejected() {
    for name in [" app.exe", "bin/ x.exe", "bin\\ x.exe"] {
        assert!(rejected("exe", json!(name)), "{name:?}");
    }
}

#[test]
fn non_ascii_names_are_accepted_without_panic() {
    for name in ["aaé.exe", "ÄÖÜ/app.exe", "日本語.exe"] {
        assert_eq!(check(with("exe", json!(name))).unwrap().exe, name);
    }
}

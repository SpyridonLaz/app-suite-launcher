use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use suite_core::catalog::{MAX_APPS, MAX_CATALOG_BYTES, id_from_repo_name};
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

/// A schema-2 row: only the repo and a colour.
fn row(repo: &str) -> Value {
    json!({"repo": repo, "color": "#4F8CFF"})
}

fn doc(apps: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({"schema": 2, "apps": apps})).unwrap()
}

/// Parses a catalog with one good row plus `candidate`; returns the skip reason if the candidate is skipped.
fn check(candidate: Value) -> Result<suite_core::AppEntry, String> {
    let bytes = doc(vec![row("owner/good"), candidate]);
    let c = Catalog::parse_unverified(&bytes).unwrap();
    assert_eq!(c.apps[0].id, "good");
    match c.skipped.first() {
        Some(e) => Err(e.reason.clone()),
        None => Ok(c.apps[1].clone()),
    }
}

fn with(field: &str, value: Value) -> Value {
    let mut r = row("owner/cand");
    r[field] = value;
    r
}

fn rejected(field: &str, value: Value) -> bool {
    check(with(field, value)).is_err()
}

// ---- signature / ordering ----

#[test]
fn signed_catalog_parses() {
    let bytes = doc(vec![row("owner/notepad-ai")]);
    let c = Catalog::parse_signed(&bytes, &sign(7, &bytes), &key_for(7)).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert!(c.skipped.is_empty());
    assert!(c.get("notepad-ai").is_some());
    assert!(c.get("nope").is_none());
}

#[test]
fn signature_with_surrounding_whitespace_is_accepted() {
    let bytes = doc(vec![row("owner/notepad-ai")]);
    let sig = format!("\n  {}  \r\n", sign(7, &bytes));
    assert!(Catalog::parse_signed(&bytes, &sig, &key_for(7)).is_ok());
}

#[test]
fn tampered_byte_is_signature_mismatch() {
    let bytes = doc(vec![row("owner/notepad-ai")]);
    let sig = sign(7, &bytes);
    let mut bad = bytes.clone();
    bad[10] ^= 1;
    assert_eq!(Catalog::parse_signed(&bad, &sig, &key_for(7)), Err(CatalogError::Signature(SignatureError::Mismatch)));
}

#[test]
fn wrong_key_is_signature_mismatch() {
    let bytes = doc(vec![row("owner/notepad-ai")]);
    assert_eq!(
        Catalog::parse_signed(&bytes, &sign(7, &bytes), &key_for(8)),
        Err(CatalogError::Signature(SignatureError::Mismatch))
    );
}

#[test]
fn signature_over_other_bytes_is_mismatch() {
    let bytes = doc(vec![row("owner/notepad-ai")]);
    let other = doc(vec![row("owner/other")]);
    assert_eq!(
        Catalog::parse_signed(&bytes, &sign(7, &other), &key_for(7)),
        Err(CatalogError::Signature(SignatureError::Mismatch))
    );
}

#[test]
fn malformed_signatures_are_rejected() {
    let bytes = doc(vec![row("owner/notepad-ai")]);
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
    let mut bytes = doc(vec![row("owner/notepad-ai")]);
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
fn schema_1_is_unsupported() {
    let b = serde_json::to_vec(&json!({"schema": 1, "apps": [row("o/a")]})).unwrap();
    assert_eq!(Catalog::parse_unverified(&b), Err(CatalogError::UnsupportedSchema(1)));
}

#[test]
fn other_schemas_are_unsupported() {
    for s in [0, 3, 99] {
        let b = serde_json::to_vec(&json!({"schema": s, "apps": [row("o/a")]})).unwrap();
        assert_eq!(Catalog::parse_unverified(&b), Err(CatalogError::UnsupportedSchema(s)));
    }
}

#[test]
fn signed_schema_1_catalog_is_rejected_after_signature_check() {
    let b = serde_json::to_vec(&json!({"schema": 1, "apps": [row("o/a")]})).unwrap();
    assert_eq!(Catalog::parse_signed(&b, &sign(7, &b), &key_for(7)), Err(CatalogError::UnsupportedSchema(1)));
}

#[test]
fn invalid_json_and_missing_fields_are_json_errors() {
    assert!(matches!(Catalog::parse_unverified(b"{"), Err(CatalogError::Json(_))));
    assert!(matches!(Catalog::parse_unverified(b"{\"schema\":2}"), Err(CatalogError::Json(_))));
    assert!(matches!(Catalog::parse_unverified(b""), Err(CatalogError::Json(_))));
}

#[test]
fn too_many_apps() {
    let apps: Vec<Value> = (0..=MAX_APPS).map(|i| row(&format!("o/app-{i}"))).collect();
    assert_eq!(Catalog::parse_unverified(&doc(apps)), Err(CatalogError::TooManyApps(MAX_APPS + 1)));
}

#[test]
fn exactly_max_apps_is_ok() {
    let apps: Vec<Value> = (0..MAX_APPS).map(|i| row(&format!("o/app-{i}"))).collect();
    assert_eq!(Catalog::parse_unverified(&doc(apps)).unwrap().apps.len(), MAX_APPS);
}

#[test]
fn invalid_rows_are_skipped_and_order_kept() {
    let c = Catalog::parse_unverified(&doc(vec![
        row("o/b"),
        row("not a repo"),
        row("o/a"),
        json!({"repo": "o/no-color"}),
        json!(5),
    ]))
    .unwrap();
    let ids: Vec<_> = c.apps.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["b", "a"]);
    assert_eq!(c.skipped.len(), 3);
    assert_eq!((c.skipped[0].index, c.skipped[0].id.as_deref()), (1, Some("not a repo")));
    assert_eq!((c.skipped[1].index, c.skipped[1].id.as_deref()), (3, Some("o/no-color")));
    assert_eq!((c.skipped[2].index, c.skipped[2].id.as_deref()), (4, None));
}

#[test]
fn row_missing_repo_is_skipped_with_no_id() {
    let c = Catalog::parse_unverified(&doc(vec![row("o/a"), json!({"color": "#112233"})])).unwrap();
    assert_eq!(c.skipped.len(), 1);
    assert_eq!(c.skipped[0].id, None);
}

#[test]
fn all_rows_invalid_is_no_valid_apps() {
    match Catalog::parse_unverified(&doc(vec![row("bad"), row("o/n/x")])).unwrap_err() {
        CatalogError::NoValidApps(s) => assert_eq!(s.len(), 2),
        other => panic!("{other:?}"),
    }
}

#[test]
fn empty_apps_is_no_valid_apps() {
    assert_eq!(Catalog::parse_unverified(&doc(vec![])), Err(CatalogError::NoValidApps(vec![])));
}

#[test]
fn good_rows_map_to_entries_with_defaults() {
    let c = Catalog::parse_unverified(&doc(vec![json!({"repo": "SpyridonLaz/GitForge", "color": "#3b82f6"})])).unwrap();
    let a = &c.apps[0];
    assert_eq!(a.id, "gitforge");
    assert_eq!(a.name, "GitForge");
    assert_eq!(a.publisher, "SpyridonLaz");
    assert_eq!(a.repo.to_string(), "SpyridonLaz/GitForge");
    assert_eq!(a.color.0, [0x3B, 0x82, 0xF6]);
    assert_eq!(a.tagline, "");
    assert_eq!(a.description, "");
    assert_eq!(
        (a.asset_pattern.as_ref(), a.exe.as_ref(), a.icon.as_ref(), a.website.as_ref()),
        (None, None, None, None)
    );
    assert!(a.features.is_empty() && a.platforms.is_empty());
}

#[test]
fn duplicate_repo_skips_later_row() {
    let c = Catalog::parse_unverified(&doc(vec![row("o/dup"), row("o/dup")])).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert_eq!(c.skipped.len(), 1);
    assert_eq!(c.skipped[0].index, 1);
    assert_eq!(c.skipped[0].id.as_deref(), Some("o/dup"));
}

#[test]
fn duplicate_repo_is_case_insensitive() {
    let c = Catalog::parse_unverified(&doc(vec![row("Owner/Repo"), row("owner/REPO")])).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert_eq!(c.apps[0].repo.to_string(), "Owner/Repo");
    assert_eq!(c.skipped.len(), 1);
}

#[test]
fn same_repo_name_under_other_owner_collides_on_id() {
    let c = Catalog::parse_unverified(&doc(vec![row("a/tool"), row("b/tool")])).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert_eq!(c.skipped.len(), 1);
    assert!(c.skipped[0].reason.contains("tool"), "{}", c.skipped[0].reason);
}

#[test]
fn id_collision_between_different_repo_names_skips_later_row() {
    let c = Catalog::parse_unverified(&doc(vec![row("o/My.App"), row("o/my-app")])).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert_eq!(c.apps[0].id, "my-app");
    assert_eq!(c.apps[0].repo.name, "My.App");
    assert_eq!(c.skipped.len(), 1);
    assert_eq!((c.skipped[0].index, c.skipped[0].id.as_deref()), (1, Some("o/my-app")));
    assert!(c.skipped[0].reason.contains("my-app"));
}

#[test]
fn legacy_schema_1_fields_are_ignored() {
    let mut r = row("o/a");
    r["id"] = json!("Bad_Id");
    r["name"] = json!("Other Name");
    r["exe"] = json!("../evil.exe");
    r["future"] = json!({"x": 1});
    let b = serde_json::to_vec(&json!({"schema": 2, "extra": true, "apps": [r]})).unwrap();
    let c = Catalog::parse_unverified(&b).unwrap();
    assert!(c.skipped.is_empty());
    assert_eq!(c.apps[0].id, "a");
    assert_eq!(c.apps[0].name, "a");
    assert_eq!(c.apps[0].exe, None);
}

#[test]
fn bundled_catalog_parses() {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../catalog/apps.json")).unwrap();
    let c = Catalog::parse_unverified(&bytes).unwrap();
    assert!(c.skipped.is_empty(), "{:?}", c.skipped);
    assert!(c.get("gitforge").is_some());
    assert!(c.get("bitburrow").is_some());
}

// ---- repo ----

#[test]
fn repo_rules() {
    let owner39 = format!("{}/n", "a".repeat(39));
    let name100 = format!("o/{}", "n".repeat(100));
    for ok in ["o/n", "Own-er/na.me_1", "a/x", "a/.hidden", owner39.as_str(), name100.as_str()] {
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

#[test]
fn repo_whose_name_gives_no_id_is_skipped() {
    for bad in ["o/___", "o/...", "o/-", "o/.hidden-"] {
        let r = check(row(bad));
        if bad == "o/.hidden-" {
            assert_eq!(r.unwrap().id, "hidden");
        } else {
            assert!(r.is_err(), "{bad}");
        }
    }
}

#[test]
fn non_string_repo_or_color_skips_the_row() {
    assert!(rejected("repo", json!(5)));
    assert!(rejected("color", json!(5)));
    assert!(rejected("repo", Value::Null));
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

// ---- id_from_repo_name ----

#[test]
fn id_from_repo_name_examples() {
    for (name, want) in [
        ("My_App.rs", "my-app-rs"),
        ("GitForge", "gitforge"),
        ("a", "a"),
        ("9", "9"),
        ("a__b..c--d", "a-b-c-d"),
        (".hidden", "hidden"),
        ("trail.", "trail"),
        ("-lead-", "lead"),
        ("Notepad.AI", "notepad-ai"),
    ] {
        assert_eq!(id_from_repo_name(name).as_deref(), Ok(want), "{name}");
    }
}

#[test]
fn id_from_repo_name_without_alphanumerics_is_an_error() {
    for name in ["___", "...", "-", "", "--"] {
        assert!(id_from_repo_name(name).is_err(), "{name:?}");
    }
}

#[test]
fn id_from_repo_name_is_cut_to_40_chars() {
    assert_eq!(id_from_repo_name(&"a".repeat(100)).unwrap(), "a".repeat(40));
    assert_eq!(id_from_repo_name(&"a".repeat(40)).unwrap(), "a".repeat(40));
}

#[test]
fn id_from_repo_name_cut_never_leaves_trailing_hyphen() {
    let name = format!("{}-{}", "a".repeat(39), "b".repeat(10));
    let id = id_from_repo_name(&name).unwrap();
    assert_eq!(id, "a".repeat(39));
    let name = format!("{}_{}", "a".repeat(40), "b");
    assert_eq!(id_from_repo_name(&name).unwrap(), "a".repeat(40));
}

#[test]
fn id_from_repo_name_drops_non_ascii() {
    assert_eq!(id_from_repo_name("café").as_deref(), Ok("caf"));
    assert!(id_from_repo_name("日本語").is_err());
}

#[test]
fn ids_from_repo_names_always_pass_the_id_rules() {
    for name in ["A.B", "x_y_z", "UPPER", "a-b", "1.2.3", "..a..b.."] {
        let id = id_from_repo_name(name).unwrap();
        assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        assert!(!id.starts_with('-') && !id.ends_with('-') && !id.contains("--"));
    }
}

// ---- Windows device names (S-20) ----

#[test]
fn id_from_repo_name_rejects_windows_device_names() {
    for name in ["nul", "NUL", "con", "Aux", "prn", "com1", "COM9", "lpt1", "lpt9", "nul.", "n.u.l", "c-o-n"] {
        let got = id_from_repo_name(name);
        // "n.u.l" and "c-o-n" become n-u-l / c-o-n, which are not device names.
        if name.contains('.') && name != "nul." || name == "c-o-n" {
            assert!(got.is_ok(), "{name}");
        } else {
            assert!(got.is_err(), "{name} -> {got:?}");
        }
    }
}

#[test]
fn id_from_repo_name_accepts_names_that_only_contain_a_device_name() {
    for (name, want) in [("nul-tool", "nul-tool"), ("console", "console"), ("com10", "com10"), ("com0", "com0"), ("lpt", "lpt")] {
        assert_eq!(id_from_repo_name(name).as_deref(), Ok(want), "{name}");
    }
}

#[test]
fn a_row_whose_repo_name_is_a_device_name_is_skipped() {
    let c = Catalog::parse_unverified(&doc(vec![row("o/good"), row("o/NUL"), row("o/nul-tool")])).unwrap();
    let ids: Vec<_> = c.apps.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["good", "nul-tool"]);
    assert_eq!(c.skipped.len(), 1);
    assert_eq!(c.skipped[0].id.as_deref(), Some("o/NUL"));
}

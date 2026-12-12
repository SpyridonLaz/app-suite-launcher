use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signer, SigningKey};
use semver::Version;
use serde_json::{Value, json};
use suite_core::catalog::{MAX_CATALOG_BYTES, MAX_SIGNATURE_CHARS};
use suite_core::version::{latest, update_state};
use suite_core::{Catalog, CatalogError, CatalogKey, SignatureError, UpdateState};

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn sk() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn key() -> CatalogKey {
    CatalogKey::from_bytes(&sk().verifying_key().to_bytes()).unwrap()
}

fn row(id: &str) -> Value {
    json!({"id": id, "name": "N", "repo": "o/n", "publisher": "P", "color": "#112233", "exe": "a.exe"})
}

fn doc() -> Vec<u8> {
    serde_json::to_vec(&json!({"schema": 1, "apps": [row("a")]})).unwrap()
}

// ---- R-5: SemVer precedence, build metadata ignored ----

#[test]
fn build_metadata_is_not_an_update() {
    assert_eq!(
        update_state(Some(&v("1.0.0")), Some(&v("1.0.0+build.2"))),
        UpdateState::Installed { installed: v("1.0.0") }
    );
    assert!(matches!(
        update_state(Some(&v("1.0.0+build.2")), Some(&v("1.0.0+build.1"))),
        UpdateState::Installed { .. }
    ));
}

#[test]
fn build_metadata_does_not_hide_a_real_update() {
    assert!(matches!(update_state(Some(&v("1.0.0+a")), Some(&v("1.0.1"))), UpdateState::UpdateAvailable { .. }));
    assert!(matches!(update_state(Some(&v("1.0.0-beta.1+x")), Some(&v("1.0.0"))), UpdateState::UpdateAvailable { .. }));
}

#[test]
fn latest_among_build_metadata_ties_first_listed_wins() {
    assert_eq!(latest(["v1.0.0+zzz", "v1.0.0+aaa"], false), Some(v("1.0.0+zzz")));
    assert_eq!(latest(["v1.0.0+aaa", "v1.0.0+zzz"], false), Some(v("1.0.0+aaa")));
}

#[test]
fn latest_still_orders_by_precedence_with_metadata() {
    assert_eq!(latest(["v1.0.0+zzz", "v1.0.1+aaa", "v1.0.0+bbb"], false), Some(v("1.0.1+aaa")));
}

#[test]
fn prerelease_ordering_unchanged() {
    assert_eq!(latest(["v1.0.0-beta.1", "v1.0.0"], true), Some(v("1.0.0")));
    assert_eq!(latest(["v1.0.0", "v1.0.0-beta.1"], true), Some(v("1.0.0")));
    assert_eq!(latest(["v1.0.0-beta.2", "v1.0.0-beta.10"], true), Some(v("1.0.0-beta.10")));
    assert_eq!(latest(["v1.0.0-alpha", "v1.0.0-beta"], true), Some(v("1.0.0-beta")));
}

// ---- R-6: tagline null ----

fn tagline_result(t: Option<Value>) -> Result<String, String> {
    let mut r = row("cand");
    if let Some(t) = t {
        r["tagline"] = t;
    }
    let bytes = serde_json::to_vec(&json!({"schema": 1, "apps": [row("good"), r]})).unwrap();
    let c = Catalog::parse_unverified(&bytes).unwrap();
    match c.skipped.first() {
        Some(e) => Err(e.reason.clone()),
        None => Ok(c.apps[1].tagline.clone()),
    }
}

#[test]
fn null_tagline_is_empty() {
    assert_eq!(tagline_result(Some(Value::Null)), Ok(String::new()));
}

#[test]
fn missing_tagline_is_empty() {
    assert_eq!(tagline_result(None), Ok(String::new()));
}

#[test]
fn non_string_tagline_skips_row() {
    for t in [json!(5), json!(true), json!(["x"]), json!({"a": 1})] {
        assert!(tagline_result(Some(t.clone())).is_err(), "{t}");
    }
}

#[test]
fn string_tagline_still_trimmed() {
    assert_eq!(tagline_result(Some(json!("  hi "))), Ok("hi".into()));
}

// ---- R-2: verify_strict ----

/// Identity-point key with signature R = identity, s = 0. Non-strict Ed25519 verification
/// accepts this for ANY message; `verify_strict` rejects it (small-order key and R).
#[test]
fn identity_key_with_identity_signature_is_not_accepted() {
    let mut identity = [0u8; 32];
    identity[0] = 1;
    let mut sig = [0u8; 64];
    sig[0] = 1;
    let sig_text = BASE64.encode(sig);
    let bytes = doc();
    match CatalogKey::from_bytes(&identity) {
        Err(SignatureError::BadKey) => {} // rejecting the weak key outright is also fine
        Err(e) => panic!("{e:?}"),
        Ok(k) => {
            assert_eq!(k.verify(&bytes, &sig_text), Err(SignatureError::Mismatch));
            assert_eq!(
                Catalog::parse_signed(&bytes, &sig_text, &k),
                Err(CatalogError::Signature(SignatureError::Mismatch))
            );
            assert_eq!(k.verify(b"anything else", &sig_text), Err(SignatureError::Mismatch));
        }
    }
}

#[test]
fn identity_key_from_hex_is_not_accepted_for_that_signature() {
    let hex = format!("01{}", "00".repeat(31));
    let mut sig = [0u8; 64];
    sig[0] = 1;
    if let Ok(k) = CatalogKey::from_hex(&hex) {
        assert!(k.verify(&doc(), &BASE64.encode(sig)).is_err());
    }
}

#[test]
fn small_order_r_with_real_key_is_rejected() {
    // A valid key, signature R = identity, s = 0: never valid for a real key.
    let mut sig = [0u8; 64];
    sig[0] = 1;
    assert_eq!(key().verify(&doc(), &BASE64.encode(sig)), Err(SignatureError::Mismatch));
}

#[test]
fn non_canonical_s_is_rejected() {
    let bytes = doc();
    let mut sig = sk().sign(&bytes).to_bytes();
    // s + L (group order) encodes the same scalar non-canonically; s' must be < 2^256 to fit.
    let l: [u8; 32] = [
        0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
    ];
    let mut carry = 0u16;
    for i in 0..32 {
        let sum = sig[32 + i] as u16 + l[i] as u16 + carry;
        sig[32 + i] = sum as u8;
        carry = sum >> 8;
    }
    if carry == 0 {
        assert_eq!(key().verify(&bytes, &BASE64.encode(sig)), Err(SignatureError::Mismatch));
    }
}

// ---- R-9: size and signature-length boundaries ----

fn padded_doc(size: usize) -> Vec<u8> {
    let mut b = doc();
    b.resize(size, b' ');
    b
}

#[test]
fn signed_catalog_at_exactly_max_size_is_accepted() {
    let b = padded_doc(MAX_CATALOG_BYTES);
    let sig = BASE64.encode(sk().sign(&b).to_bytes());
    assert!(Catalog::parse_signed(&b, &sig, &key()).is_ok());
}

#[test]
fn signed_catalog_one_over_max_is_too_large() {
    let b = padded_doc(MAX_CATALOG_BYTES + 1);
    let sig = BASE64.encode(sk().sign(&b).to_bytes());
    assert_eq!(Catalog::parse_signed(&b, &sig, &key()), Err(CatalogError::TooLarge(MAX_CATALOG_BYTES + 1)));
}

#[test]
fn signature_text_length_boundary() {
    let b = doc();
    let sig = BASE64.encode(sk().sign(&b).to_bytes());
    assert_eq!(sig.len(), 88);
    let at_limit = format!("{sig}{}", " ".repeat(MAX_SIGNATURE_CHARS - sig.len()));
    assert_eq!(at_limit.len(), MAX_SIGNATURE_CHARS);
    assert!(Catalog::parse_signed(&b, &at_limit, &key()).is_ok());
    let over = format!("{at_limit} ");
    assert_eq!(Catalog::parse_signed(&b, &over, &key()), Err(CatalogError::Signature(SignatureError::Malformed)));
    let way_over = format!("{sig}{}", "\n".repeat(1000));
    assert_eq!(key().verify(&b, &way_over), Err(SignatureError::Malformed));
}

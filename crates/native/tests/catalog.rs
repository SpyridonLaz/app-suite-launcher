mod common;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use common::{Reply, Server, TempDir};
use ed25519_dalek::{Signer, SigningKey};
use suite_core::{Catalog, CatalogKey};
use suite_native::catalog::{self, Source, load, load_cache};
use suite_native::github::Client;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key(seed: u8) -> CatalogKey {
    CatalogKey::from_bytes(&signing_key(seed).verifying_key().to_bytes()).unwrap()
}

fn sign(seed: u8, bytes: &[u8]) -> String {
    BASE64.encode(signing_key(seed).sign(bytes).to_bytes())
}

const DOC: &[u8] = br##"{"schema":2,"apps":[{"repo":"o/demo","color":"#112233"}]}"##;

fn write_cache(dir: &TempDir, bytes: &[u8], sig: &str) {
    std::fs::write(dir.join("apps.v2.json"), bytes).unwrap();
    std::fs::write(dir.join("apps.v2.json.sig"), sig).unwrap();
}

// ---- load_cache (test key) ----

#[test]
fn cache_with_a_good_signature_loads() {
    let dir = TempDir::new("cache");
    write_cache(&dir, DOC, &sign(1, DOC));
    let c = load_cache(dir.path(), &key(1)).expect("good signature must verify");
    assert_eq!(c.apps[0].id, "demo");
}

#[test]
fn cache_signature_with_trailing_newline_loads() {
    let dir = TempDir::new("cache");
    write_cache(&dir, DOC, &format!("{}\n", sign(1, DOC)));
    assert!(load_cache(dir.path(), &key(1)).is_some());
}

#[test]
fn cache_with_a_bad_signature_is_none() {
    let dir = TempDir::new("cache");
    let mut sig = sign(1, DOC).into_bytes();
    sig[10] = if sig[10] == b'A' { b'B' } else { b'A' };
    write_cache(&dir, DOC, &String::from_utf8(sig).unwrap());
    assert!(load_cache(dir.path(), &key(1)).is_none());
}

#[test]
fn cache_signed_by_another_key_is_none() {
    let dir = TempDir::new("cache");
    write_cache(&dir, DOC, &sign(2, DOC));
    assert!(load_cache(dir.path(), &key(1)).is_none());
}

#[test]
fn cache_edited_after_signing_is_none() {
    let dir = TempDir::new("cache");
    let sig = sign(1, DOC);
    let tampered = String::from_utf8(DOC.to_vec()).unwrap().replace("o/demo", "o/evil");
    write_cache(&dir, tampered.as_bytes(), &sig);
    assert!(load_cache(dir.path(), &key(1)).is_none());
}

#[test]
fn cache_with_garbage_or_empty_signature_is_none() {
    for sig in ["", "not base64 !!!", "AAAA", &"A".repeat(500)] {
        let dir = TempDir::new("cache");
        write_cache(&dir, DOC, sig);
        assert!(load_cache(dir.path(), &key(1)).is_none(), "{sig:?}");
    }
}

#[test]
fn cache_missing_either_file_is_none() {
    let dir = TempDir::new("cache");
    assert!(load_cache(dir.path(), &key(1)).is_none(), "empty dir");
    assert!(load_cache(&dir.join("nope"), &key(1)).is_none(), "no dir");
    std::fs::write(dir.join("apps.v2.json"), DOC).unwrap();
    assert!(load_cache(dir.path(), &key(1)).is_none(), "no sig");
    std::fs::remove_file(dir.join("apps.v2.json")).unwrap();
    std::fs::write(dir.join("apps.v2.json.sig"), sign(1, DOC)).unwrap();
    assert!(load_cache(dir.path(), &key(1)).is_none(), "no catalog");
}

#[test]
fn cache_validly_signed_but_not_a_catalog_is_none() {
    let dir = TempDir::new("cache");
    let junk = b"{\"schema\":2,\"apps\":[]}";
    write_cache(&dir, junk, &sign(1, junk));
    assert!(load_cache(dir.path(), &key(1)).is_none(), "no valid apps");
}

// ---- pinned key / bundled ----

#[test]
fn the_committed_catalog_verifies_against_the_pinned_key() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog");
    let bytes = std::fs::read(root.join("apps.json")).unwrap();
    let sig = std::fs::read_to_string(root.join("apps.json.sig")).unwrap();
    Catalog::parse_signed(&bytes, &sig, &catalog::key())
        .expect("catalog/apps.json.sig must match the pinned public key");
}

#[test]
fn bundled_catalog_has_apps() {
    assert!(!catalog::bundled().apps.is_empty());
}

#[test]
fn pinned_key_parses() {
    let _ = catalog::key();
}

// ---- load (pinned key; the network can't produce a valid signature here) ----

#[test]
fn load_falls_back_to_bundled_when_the_network_fails() {
    let server = Server::start(); // every path is a 404
    let dir = TempDir::new("load");
    let client = Client::with_base(&server.base(), None);
    let loaded = load(&client, "o/launcher", "main", &dir.join("cache"));
    assert_eq!(loaded.source, Source::Bundled);
    assert!(loaded.warning.as_deref().unwrap_or("").contains("catalog"), "{:?}", loaded.warning);
    assert_eq!(loaded.catalog.apps, catalog::bundled().apps);
}

#[test]
fn load_rejects_a_network_catalog_signed_with_the_wrong_key() {
    let server = Server::start();
    server.route("/repos/o/launcher/contents/catalog/apps.v2.json?ref=main", Reply::ok(DOC));
    server.route("/repos/o/launcher/contents/catalog/apps.v2.json.sig?ref=main", Reply::ok(sign(9, DOC)));
    let dir = TempDir::new("load");
    let cache = dir.join("cache");
    let loaded = load(&Client::with_base(&server.base(), None), "o/launcher", "main", &cache);
    assert_eq!(loaded.source, Source::Bundled, "an untrusted catalog must never be used");
    assert!(loaded.catalog.get("demo").is_none());
    assert!(loaded.warning.unwrap().contains("rejected"));
    assert!(!cache.join("apps.v2.json").exists(), "an unverified catalog must not be cached");
}

#[test]
fn load_ignores_a_cache_that_was_not_signed_with_the_pinned_key() {
    let server = Server::start();
    let dir = TempDir::new("load");
    write_cache(&dir, DOC, &sign(9, DOC));
    let loaded = load(&Client::with_base(&server.base(), None), "o/launcher", "main", dir.path());
    assert_eq!(loaded.source, Source::Bundled);
    assert!(loaded.catalog.get("demo").is_none());
}

#[test]
fn load_rejects_a_non_text_signature() {
    let server = Server::start();
    server.route("/repos/o/launcher/contents/catalog/apps.v2.json?ref=main", Reply::ok(DOC));
    server.route("/repos/o/launcher/contents/catalog/apps.v2.json.sig?ref=main", Reply::ok(vec![0xff, 0xfe]));
    let dir = TempDir::new("load");
    let loaded = load(&Client::with_base(&server.base(), None), "o/launcher", "main", dir.path());
    assert_eq!(loaded.source, Source::Bundled);
    assert!(loaded.warning.is_some());
}

#[test]
fn load_asks_for_the_catalog_and_signature_paths_on_the_branch() {
    let server = Server::start();
    let dir = TempDir::new("load");
    let _ = load(&Client::with_base(&server.base(), None), "o/launcher", "dev", dir.path());
    let paths: Vec<_> = server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(paths[0], "/repos/o/launcher/contents/catalog/apps.v2.json?ref=dev");
}

#[test]
fn catalog_branch_is_the_orphan_catalog_branch() {
    assert_eq!(suite_native::CATALOG_BRANCH, "catalog");
}

#[test]
fn load_on_the_catalog_branch_asks_for_both_files_on_that_ref() {
    let server = Server::start();
    let dir = TempDir::new("load-catalog-branch");
    // The signature is only requested once the catalog itself downloaded.
    server.route("/repos/o/launcher/contents/catalog/apps.v2.json?ref=catalog", Reply::ok(DOC));
    server.route("/repos/o/launcher/contents/catalog/apps.v2.json.sig?ref=catalog", Reply::ok("x"));
    let _ = load(&Client::with_base(&server.base(), None), "o/launcher", suite_native::CATALOG_BRANCH, dir.path());
    let paths: Vec<_> = server.requests().into_iter().map(|r| r.path).collect();
    assert!(paths.contains(&"/repos/o/launcher/contents/catalog/apps.v2.json?ref=catalog".to_string()), "{paths:?}");
    assert!(
        paths.contains(&"/repos/o/launcher/contents/catalog/apps.v2.json.sig?ref=catalog".to_string()),
        "{paths:?}"
    );
}

#[test]
fn cache_with_the_old_schema_1_name_is_not_read() {
    let dir = TempDir::new("cache");
    std::fs::write(dir.join("apps.json"), DOC).unwrap();
    std::fs::write(dir.join("apps.json.sig"), sign(1, DOC)).unwrap();
    assert!(load_cache(dir.path(), &key(1)).is_none());
}

#[test]
fn cache_with_a_validly_signed_schema_1_catalog_is_none() {
    let dir = TempDir::new("cache");
    let old = br##"{"schema":1,"apps":[{"id":"demo","name":"Demo","repo":"o/demo","publisher":"P","color":"#112233","exe":"demo.exe"}]}"##;
    write_cache(&dir, old, &sign(1, old));
    assert!(load_cache(dir.path(), &key(1)).is_none());
}

#[test]
fn bundled_catalog_is_schema_2_with_gitforge_and_bitburrow() {
    let c = catalog::bundled();
    assert!(c.get("gitforge").is_some());
    assert!(c.get("bitburrow").is_some());
    assert_eq!(c.get("gitforge").unwrap().repo.to_string(), "SpyridonLaz/gitforge");
}

#[test]
fn catalog_paths_are_the_v2_files() {
    assert_eq!(catalog::CATALOG_PATH, "catalog/apps.v2.json");
    assert_eq!(catalog::SIGNATURE_PATH, "catalog/apps.v2.json.sig");
}

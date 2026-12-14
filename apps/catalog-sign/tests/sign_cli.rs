use std::path::PathBuf;
use std::process::{Command, Output};

fn catalog() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../catalog/apps.json")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("catalog-sign-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(key: Option<&str>, out: &PathBuf) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_catalog-sign"));
    cmd.arg("sign").arg(catalog()).arg(out).env_remove("CATALOG_SIGNING_KEY");
    if let Some(k) = key {
        cmd.env("CATALOG_SIGNING_KEY", k);
    }
    cmd.output().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn sign_refuses_key_that_is_not_the_pinned_one_and_writes_nothing() {
    let dir = temp_dir("mismatch");
    let out = dir.join("apps.json.sig");
    let o = run(Some(&"07".repeat(32)), &out);
    assert!(!o.status.success());
    let err = stderr(&o);
    assert!(err.contains("doesn't match the launcher's pinned public key"), "{err}");
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sign_mismatch_with_whitespace_padded_secret_still_refused() {
    let dir = temp_dir("padded");
    let out = dir.join("apps.json.sig");
    let o = run(Some(&format!("{}\n", "07".repeat(32))), &out);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("pinned public key"));
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sign_fails_when_env_var_missing() {
    let dir = temp_dir("missing");
    let out = dir.join("apps.json.sig");
    let o = run(None, &out);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("CATALOG_SIGNING_KEY is not set"));
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sign_fails_on_non_hex_secret() {
    let dir = temp_dir("nonhex");
    let out = dir.join("apps.json.sig");
    let o = run(Some("not-a-hex-key"), &out);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("64 hex"));
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sign_checks_key_before_reading_catalog() {
    let dir = temp_dir("order");
    let out = dir.join("apps.json.sig");
    let o = Command::new(env!("CARGO_BIN_EXE_catalog-sign"))
        .arg("sign")
        .arg(dir.join("does-not-exist.json"))
        .arg(&out)
        .env("CATALOG_SIGNING_KEY", "07".repeat(32))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(stderr(&o).contains("pinned public key"), "{}", stderr(&o));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unknown_subcommand_prints_usage() {
    let o = Command::new(env!("CARGO_BIN_EXE_catalog-sign")).arg("bogus").output().unwrap();
    assert!(!o.status.success());
    assert!(stderr(&o).contains("usage"));
}

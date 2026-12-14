//! catalog-sign keygen <public-key-out> <private-key-out>
//!     New Ed25519 keypair. Public key: 64 hex chars (commit it). Private key: 64 hex chars
//!     (put it in the repo secret CATALOG_SIGNING_KEY, then delete the file).
//! catalog-sign sign <catalog.json> <signature-out>
//!     Signs with the private key read from the CATALOG_SIGNING_KEY environment variable (hex),
//!     writes base64, and checks the result against the launcher's pinned public key
//!     (`crates/core/assets/catalog.pub`) and the catalog rules. A key that isn't the pinned one is
//!     refused, so CI never publishes a signature every launcher would reject.

use std::process::ExitCode;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signer, SigningKey};

/// The public key compiled into the launcher (64 hex chars). Signatures must verify against it.
const PINNED_PUBLIC_KEY_HEX: &str = include_str!("../../../crates/core/assets/catalog.pub");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keygen", public_out, private_out] => keygen(public_out, private_out),
        ["sign", catalog, signature_out] => sign(catalog, signature_out),
        _ => Err("usage: catalog-sign keygen <public-out> <private-out> | sign <catalog.json> <signature-out>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("catalog-sign: {e}");
            ExitCode::FAILURE
        }
    }
}

fn keygen(public_out: &str, private_out: &str) -> Result<(), String> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|e| format!("no randomness: {e}"))?;
    let key = SigningKey::from_bytes(&seed);
    if std::path::Path::new(private_out).exists() {
        return Err(format!("{private_out} already exists; refusing to overwrite a private key"));
    }
    std::fs::write(public_out, format!("{}\n", hex::encode(key.verifying_key().to_bytes())))
        .map_err(|e| e.to_string())?;
    std::fs::write(private_out, hex::encode(seed)).map_err(|e| e.to_string())?;
    eprintln!(
        "public key → {public_out}\nprivate key → {private_out} (add it as the CATALOG_SIGNING_KEY secret, then delete it)"
    );
    Ok(())
}

fn sign(catalog: &str, signature_out: &str) -> Result<(), String> {
    let secret = std::env::var("CATALOG_SIGNING_KEY").map_err(|_| "CATALOG_SIGNING_KEY is not set".to_owned())?;
    let mut seed = [0u8; 32];
    hex::decode_to_slice(secret.trim(), &mut seed)
        .map_err(|_| "CATALOG_SIGNING_KEY must be 64 hex characters".to_owned())?;
    let key = SigningKey::from_bytes(&seed);
    check_pinned(&key.verifying_key().to_bytes(), PINNED_PUBLIC_KEY_HEX)?;
    let bytes = std::fs::read(catalog).map_err(|e| format!("{catalog}: {e}"))?;
    let signature = BASE64.encode(key.sign(&bytes).to_bytes());

    // Refuse to publish a signature the launcher would reject: verify with the pinned key itself.
    let public = suite_core::CatalogKey::from_hex(PINNED_PUBLIC_KEY_HEX)
        .map_err(|e| format!("the pinned public key is invalid: {e}"))?;
    let parsed = suite_core::Catalog::parse_signed(&bytes, &signature, &public).map_err(|e| e.to_string())?;
    for skipped in &parsed.skipped {
        eprintln!("warning: row {} ({:?}) would be skipped: {}", skipped.index, skipped.id, skipped.reason);
    }
    std::fs::write(signature_out, format!("{signature}\n")).map_err(|e| e.to_string())?;
    eprintln!("signed {} apps → {signature_out}", parsed.apps.len());
    Ok(())
}

/// Errors unless `public` (the key derived from CATALOG_SIGNING_KEY) is the pinned public key.
fn check_pinned(public: &[u8; 32], pinned_hex: &str) -> Result<(), String> {
    let mut pinned = [0u8; 32];
    hex::decode_to_slice(pinned_hex.trim(), &mut pinned)
        .map_err(|_| "the pinned public key (crates/core/assets/catalog.pub) must be 64 hex characters".to_owned())?;
    if *public != pinned {
        return Err(format!(
            "CATALOG_SIGNING_KEY doesn't match the launcher's pinned public key: it signs for {}, launchers expect {}",
            hex::encode(public),
            hex::encode(pinned)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public_of(seed: u8) -> [u8; 32] {
        SigningKey::from_bytes(&[seed; 32]).verifying_key().to_bytes()
    }

    #[test]
    fn check_pinned_accepts_matching_key() {
        let public = public_of(1);
        assert!(check_pinned(&public, &hex::encode(public)).is_ok());
    }

    #[test]
    fn check_pinned_allows_surrounding_whitespace_and_newline() {
        let public = public_of(1);
        let pinned = format!("  {}\r\n", hex::encode(public));
        assert!(check_pinned(&public, &pinned).is_ok());
    }

    #[test]
    fn check_pinned_rejects_different_key_naming_both() {
        let (a, b) = (public_of(1), public_of(2));
        let err = check_pinned(&a, &hex::encode(b)).unwrap_err();
        assert!(err.contains(&hex::encode(a)), "{err}");
        assert!(err.contains(&hex::encode(b)), "{err}");
        assert!(err.contains("doesn't match"), "{err}");
    }

    #[test]
    fn check_pinned_rejects_wrong_length_pinned() {
        let err = check_pinned(&public_of(1), "abcd").unwrap_err();
        assert!(err.contains("64 hex"), "{err}");
    }

    #[test]
    fn check_pinned_rejects_non_hex_pinned() {
        let err = check_pinned(&public_of(1), &"zz".repeat(32)).unwrap_err();
        assert!(err.contains("64 hex"), "{err}");
    }

    #[test]
    fn check_pinned_rejects_empty_pinned() {
        assert!(check_pinned(&public_of(1), "").is_err());
    }

    #[test]
    fn real_pinned_key_is_valid_hex() {
        assert!(check_pinned(&[0u8; 32], PINNED_PUBLIC_KEY_HEX).is_err_and(|e| e.contains("doesn't match")));
    }
}

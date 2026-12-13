//! catalog-sign keygen <public-key-out> <private-key-out>
//!     New Ed25519 keypair. Public key: 64 hex chars (commit it). Private key: 64 hex chars
//!     (put it in the repo secret CATALOG_SIGNING_KEY, then delete the file).
//! catalog-sign sign <catalog.json> <signature-out>
//!     Signs with the private key read from the CATALOG_SIGNING_KEY environment variable (hex),
//!     writes base64, and checks the result against the public key and the catalog rules.

use std::process::ExitCode;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signer, SigningKey};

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
    let bytes = std::fs::read(catalog).map_err(|e| format!("{catalog}: {e}"))?;
    let signature = BASE64.encode(key.sign(&bytes).to_bytes());

    // Refuse to publish a signature the launcher would reject.
    let public = suite_core::CatalogKey::from_bytes(&key.verifying_key().to_bytes()).map_err(|e| e.to_string())?;
    let parsed = suite_core::Catalog::parse_signed(&bytes, &signature, &public).map_err(|e| e.to_string())?;
    for skipped in &parsed.skipped {
        eprintln!("warning: row {} ({:?}) would be skipped: {}", skipped.index, skipped.id, skipped.reason);
    }
    std::fs::write(signature_out, format!("{signature}\n")).map_err(|e| e.to_string())?;
    eprintln!("signed {} apps → {signature_out}", parsed.apps.len());
    Ok(())
}

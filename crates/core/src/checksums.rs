//! `SHA256SUMS.txt` from a release: every package is checked against it before it is extracted.
//!
//! Accepted line format (what `sha256sum` writes): `<64 hex>  <name>` or `<64 hex> *<name>`.
//! Blank lines and `#` comments are ignored. Any other line rejects the whole file — a
//! half-understood checksum file is not trusted.

use std::fmt;

use sha2::{Digest, Sha256};

/// Largest checksum file accepted.
pub const MAX_SUMS_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sha256Sums {
    entries: Vec<(String, [u8; 32])>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksumError {
    TooLarge(usize),
    /// 1-based line number and the reason.
    BadLine(usize, String),
    /// The same file is listed twice with different digests.
    Conflict(String),
    /// The release lists no digest for this file.
    Missing(String),
    /// The file's digest is not the listed one.
    Mismatch {
        name: String,
        expected: String,
        actual: String,
    },
}

impl fmt::Display for ChecksumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge(n) => write!(f, "checksum file is {n} bytes; the limit is {MAX_SUMS_BYTES}"),
            Self::BadLine(line, why) => write!(f, "checksum file line {line}: {why}"),
            Self::Conflict(name) => write!(f, "checksum file lists `{name}` twice with different digests"),
            Self::Missing(name) => write!(f, "the release has no checksum for `{name}`"),
            Self::Mismatch { name, expected, actual } => {
                write!(f, "`{name}` is corrupted or was tampered with (expected {expected}, got {actual})")
            }
        }
    }
}

impl std::error::Error for ChecksumError {}

impl Sha256Sums {
    pub fn parse(text: &str) -> Result<Self, ChecksumError> {
        if text.len() > MAX_SUMS_BYTES {
            return Err(ChecksumError::TooLarge(text.len()));
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut entries: Vec<(String, [u8; 32])> = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let line_no = i + 1;
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let (hex_part, rest) = line
                .split_at_checked(64)
                .ok_or_else(|| ChecksumError::BadLine(line_no, "expected a 64-character SHA-256 digest".into()))?;
            let mut digest = [0u8; 32];
            hex::decode_to_slice(hex_part, &mut digest)
                .map_err(|_| ChecksumError::BadLine(line_no, "the digest is not hex".into()))?;
            let name = rest.strip_prefix("  ").or_else(|| rest.strip_prefix(" *")).ok_or_else(|| {
                ChecksumError::BadLine(line_no, "expected two spaces or ` *` after the digest".into())
            })?;
            if name.is_empty()
                || name.starts_with(' ')
                || name.contains(['/', '\\'])
                || name.chars().any(char::is_control)
            {
                return Err(ChecksumError::BadLine(line_no, format!("invalid file name `{name}`")));
            }
            match entries.iter().find(|(n, _)| n == name) {
                Some((_, existing)) if *existing != digest => return Err(ChecksumError::Conflict(name.to_owned())),
                Some(_) => {}
                None => entries.push((name.to_owned(), digest)),
            }
        }
        Ok(Self { entries })
    }

    /// The listed digest for an asset name (exact, case-sensitive match).
    pub fn digest_for(&self, name: &str) -> Option<&[u8; 32]> {
        self.entries.iter().find(|(n, _)| n == name).map(|(_, d)| d)
    }

    /// Checks a digest computed while downloading against the listed one.
    pub fn verify(&self, name: &str, actual: &[u8; 32]) -> Result<(), ChecksumError> {
        let expected = self.digest_for(name).ok_or_else(|| ChecksumError::Missing(name.to_owned()))?;
        if expected == actual {
            Ok(())
        } else {
            Err(ChecksumError::Mismatch {
                name: name.to_owned(),
                expected: hex::encode(expected),
                actual: hex::encode(actual),
            })
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// SHA-256 of an in-memory buffer. Large downloads hash while streaming (`sha2::Sha256` directly).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

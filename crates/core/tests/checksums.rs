use suite_core::checksums::{MAX_SUMS_BYTES, sha256};
use suite_core::{ChecksumError, Sha256Sums};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn bytes(s: &str) -> [u8; 32] {
    hex::decode(s).unwrap().try_into().unwrap()
}

#[test]
fn sha256_known_vectors() {
    assert_eq!(hex::encode(sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(hex::encode(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn parses_both_separators() {
    let s = Sha256Sums::parse(&format!("{A}  one.zip\n{B} *two.zip\n")).unwrap();
    assert_eq!(s.len(), 2);
    assert!(!s.is_empty());
    assert_eq!(s.digest_for("one.zip"), Some(&bytes(A)));
    assert_eq!(s.digest_for("two.zip"), Some(&bytes(B)));
    assert_eq!(s.digest_for("three.zip"), None);
}

#[test]
fn empty_and_comment_only_files_are_empty() {
    for t in ["", "\n\n", "# hi\n   \n  # x\n"] {
        let s = Sha256Sums::parse(t).unwrap();
        assert!(s.is_empty());
        assert_eq!(s.len(), 0);
    }
}

#[test]
fn crlf_and_bom_are_accepted() {
    let s = Sha256Sums::parse(&format!("\u{feff}# c\r\n{A}  a.zip\r\n\r\n{B} *b.zip\r\n")).unwrap();
    assert_eq!(s.len(), 2);
    assert_eq!(s.digest_for("a.zip"), Some(&bytes(A)));
    assert_eq!(s.digest_for("b.zip"), Some(&bytes(B)));
}

#[test]
fn no_trailing_newline_ok() {
    assert_eq!(Sha256Sums::parse(&format!("{A}  a.zip")).unwrap().len(), 1);
}

#[test]
fn hex_is_case_insensitive() {
    let s = Sha256Sums::parse(&format!("{}  a.zip\n", A.to_uppercase())).unwrap();
    assert_eq!(s.digest_for("a.zip"), Some(&bytes(A)));
}

#[test]
fn names_may_contain_spaces() {
    let s = Sha256Sums::parse(&format!("{A}  my app 1.0.zip\n")).unwrap();
    assert!(s.digest_for("my app 1.0.zip").is_some());
}

#[test]
fn bad_lines_reject_whole_file_with_line_number() {
    let cases: Vec<(String, usize)> = vec![
        (format!("{A}  ok.zip\ngarbage\n"), 2),
        (format!("{A}  ok.zip\n\n# c\n{}  x.zip\n", &A[..63]), 4),
        (format!("{}g  x.zip\n", &A[..63]), 1),
        (format!("{A} x.zip\n"), 1),
        (format!("{A}x.zip\n"), 1),
        (format!("{A}\n"), 1),
        (format!("{A}  \n"), 1),
        (format!("{A}\tx.zip\n"), 1),
        (format!("{A}  dir/x.zip\n"), 1),
        (format!("{A}  dir\\x.zip\n"), 1),
        (format!("{A} *dir/x.zip\n"), 1),
        (format!("{A}  a\u{1}b.zip\n"), 1),
        (format!("{A}0  x.zip\n"), 1),
        ("é".repeat(40) + "\n", 1),
    ];
    for (text, line) in cases {
        match Sha256Sums::parse(&text) {
            Err(ChecksumError::BadLine(n, _)) => assert_eq!(n, line, "{text:?}"),
            other => panic!("{text:?} -> {other:?}"),
        }
    }
}

#[test]
fn name_starting_with_space_is_bad_line() {
    for t in [format!("{A}   x.zip\n"), format!("{A} * x.zip\n")] {
        assert!(matches!(Sha256Sums::parse(&t), Err(ChecksumError::BadLine(1, _))), "{t:?}");
    }
}

#[test]
fn line_number_counts_after_bom_and_crlf() {
    let t = "\u{feff}\r\n\r\nnope\r\n";
    assert!(matches!(Sha256Sums::parse(t), Err(ChecksumError::BadLine(3, _))));
}

#[test]
fn conflict_on_same_name_different_digest() {
    let t = format!("{A}  a.zip\n{B}  a.zip\n");
    assert_eq!(Sha256Sums::parse(&t), Err(ChecksumError::Conflict("a.zip".into())));
}

#[test]
fn same_name_same_digest_is_fine() {
    let t = format!("{A}  a.zip\n{}  a.zip\n", A.to_uppercase());
    assert_eq!(Sha256Sums::parse(&t).unwrap().len(), 1);
}

#[test]
fn size_limit() {
    let mut ok = format!("#{}\n", "x".repeat(MAX_SUMS_BYTES - 2));
    assert_eq!(ok.len(), MAX_SUMS_BYTES);
    assert!(Sha256Sums::parse(&ok).is_ok());
    ok.push_str(&format!("{A}  a.zip\n"));
    assert!(matches!(Sha256Sums::parse(&ok), Err(ChecksumError::TooLarge(n)) if n == ok.len()));
}

#[test]
fn verify_ok_missing_mismatch() {
    let s = Sha256Sums::parse(&format!("{A}  a.zip\n")).unwrap();
    assert_eq!(s.verify("a.zip", &bytes(A)), Ok(()));
    assert_eq!(s.verify("b.zip", &bytes(A)), Err(ChecksumError::Missing("b.zip".into())));
    assert_eq!(
        s.verify("a.zip", &bytes(B)),
        Err(ChecksumError::Mismatch { name: "a.zip".into(), expected: A.into(), actual: B.into() })
    );
}

#[test]
fn names_match_case_sensitively() {
    let s = Sha256Sums::parse(&format!("{A}  App.zip\n")).unwrap();
    assert!(s.digest_for("app.zip").is_none());
    assert!(matches!(s.verify("APP.ZIP", &bytes(A)), Err(ChecksumError::Missing(_))));
}

#[test]
fn end_to_end_with_real_digest() {
    let data = b"package bytes";
    let s = Sha256Sums::parse(&format!("{}  pkg.zip\n", hex::encode(sha256(data)))).unwrap();
    assert_eq!(s.verify("pkg.zip", &sha256(data)), Ok(()));
    assert!(s.verify("pkg.zip", &sha256(b"other")).is_err());
}

#[test]
fn error_display_mentions_line() {
    assert!(ChecksumError::BadLine(3, "x".into()).to_string().contains("line 3"));
}

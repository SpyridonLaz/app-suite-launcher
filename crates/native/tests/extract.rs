mod common;

use common::{Entry, TempDir, build_zip};
use suite_native::install::{InstallError, extract, safe_relative_path};

/// Extracts `entries` into `<tmp>/out`; returns the temp dir (to inspect) and the result.
fn run(entries: &[Entry]) -> (TempDir, Result<(), InstallError>) {
    let tmp = TempDir::new("extract");
    let zip_path = tmp.join("pkg.zip");
    std::fs::write(&zip_path, build_zip(entries)).unwrap();
    let out = tmp.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let result = extract(&zip_path, &out, &mut |_| true);
    (tmp, result)
}

fn unsafe_entry(entries: &[Entry]) -> TempDir {
    let (tmp, result) = run(entries);
    assert!(matches!(result, Err(InstallError::UnsafeEntry(_))), "expected UnsafeEntry, got {result:?}");
    tmp
}

#[test]
fn normal_nested_zip_extracts() {
    let (tmp, result) = run(&[
        Entry::File("app.exe", b"MZ"),
        Entry::Dir("data/"),
        Entry::File("data/sub/readme.txt", b"hello"),
        Entry::File("lib/x.dll", b"dll"),
    ]);
    result.unwrap();
    assert_eq!(std::fs::read(tmp.join("out/app.exe")).unwrap(), b"MZ");
    assert_eq!(std::fs::read(tmp.join("out/data/sub/readme.txt")).unwrap(), b"hello");
    assert_eq!(std::fs::read(tmp.join("out/lib/x.dll")).unwrap(), b"dll");
}

#[test]
fn empty_zip_extracts_nothing() {
    let (tmp, result) = run(&[]);
    result.unwrap();
    assert_eq!(std::fs::read_dir(tmp.join("out")).unwrap().count(), 0);
}

#[test]
fn zip_slip_parent_is_rejected_and_nothing_escapes() {
    let tmp = unsafe_entry(&[Entry::File("../x", b"evil")]);
    assert!(!tmp.join("x").exists(), "file escaped to the parent folder");
    assert!(!tmp.join("out/x").exists());
}

#[test]
fn zip_slip_nested_parent_is_rejected() {
    let tmp = unsafe_entry(&[Entry::File("ok/../../x", b"evil")]);
    assert!(!tmp.join("x").exists());
}

#[test]
fn absolute_unix_path_is_rejected() {
    unsafe_entry(&[Entry::File("/x", b"evil")]);
}

#[test]
fn drive_letter_path_is_rejected() {
    let tmp = unsafe_entry(&[Entry::File("C:x", b"evil")]);
    assert!(!tmp.join("out/C:x").exists());
    unsafe_entry(&[Entry::File("C:/x", b"evil")]);
}

#[test]
fn alternate_data_stream_name_is_rejected() {
    unsafe_entry(&[Entry::File("a.txt:stream", b"evil")]);
}

#[test]
fn backslash_names_are_rejected() {
    unsafe_entry(&[Entry::File("dir\\file.txt", b"x")]);
    unsafe_entry(&[Entry::File("..\\x", b"x")]);
}

#[test]
fn symlink_entry_is_rejected() {
    let tmp = unsafe_entry(&[Entry::File("a.txt", b"x"), Entry::Symlink("link", "C:/Windows")]);
    assert!(!tmp.join("out/link").exists());
}

#[test]
fn duplicate_entry_is_rejected() {
    // The zip writer refuses duplicates, so build the archive from two single-entry zips' bytes:
    // write "a.txt" twice by naming the second one differently and patching the name in place.
    let zip = build_zip(&[Entry::File("a.txt", b"one"), Entry::File("b.txt", b"two")]);
    let patched = patch_name(&zip, "b.txt", "a.txt");
    let tmp = TempDir::new("dup");
    let zip_path = tmp.join("pkg.zip");
    std::fs::write(&zip_path, patched).unwrap();
    let out = tmp.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let result = extract(&zip_path, &out, &mut |_| true);
    // ASSUMPTION: zip 2.x collapses duplicate names while reading the central directory, so the
    // archive may show one entry. Either outcome is safe: refused, or exactly one file "a.txt"
    // (never two writes to the same path that silently mix content).
    match result {
        Err(InstallError::UnsafeEntry(_)) => {}
        Ok(()) => {
            let names: Vec<_> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name()).collect();
            assert_eq!(names, ["a.txt"], "duplicate must not produce extra files");
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// Replaces every occurrence of the same-length file name `from` by `to` (local + central headers).
fn patch_name(zip: &[u8], from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let mut out = zip.to_vec();
    let (f, t) = (from.as_bytes(), to.as_bytes());
    let mut i = 0;
    while i + f.len() <= out.len() {
        if &out[i..i + f.len()] == f {
            out[i..i + f.len()].copy_from_slice(t);
            i += f.len();
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(windows)]
#[test]
fn case_only_duplicate_is_rejected_on_windows() {
    let tmp = unsafe_entry(&[Entry::File("Data.txt", b"one"), Entry::File("data.txt", b"two")]);
    assert_eq!(std::fs::read(tmp.join("out/Data.txt")).unwrap(), b"one", "first copy untouched");
}

#[test]
fn device_names_are_rejected() {
    for name in [
        "CON",
        "con.txt",
        "PRN",
        "AUX.log",
        "NUL",
        "nul.tar.gz",
        "COM1",
        "com1",
        "COM9.txt",
        "LPT1",
        "lpt9.x",
        "dir/CON.txt",
        "CONIN$",
        "CONOUT$",
        "COM\u{b9}",
        "LPT\u{b2}.txt",
        "con .txt",
    ] {
        let (_t, result) = run(&[Entry::File(name, b"x")]);
        assert!(matches!(result, Err(InstallError::UnsafeEntry(_))), "{name:?} -> {result:?}");
    }
}

#[test]
fn names_that_only_look_like_devices_are_allowed() {
    for name in ["CONSOLE.txt", "com10.txt", "COM0.txt", "LPT0", "console/app.exe", "aux1.txt", "nullable.dll"] {
        let (_t, result) = run(&[Entry::File(name, b"x")]);
        assert!(result.is_ok(), "{name:?} -> {result:?}");
    }
}

#[test]
fn trailing_dot_or_space_is_rejected() {
    unsafe_entry(&[Entry::File("a.txt.", b"x")]);
    unsafe_entry(&[Entry::File("a.txt ", b"x")]);
    unsafe_entry(&[Entry::File("dir./a.txt", b"x")]);
}

#[test]
fn dot_empty_and_control_parts_are_rejected() {
    unsafe_entry(&[Entry::File("./a.txt", b"x")]);
    unsafe_entry(&[Entry::File("a//b.txt", b"x")]);
    unsafe_entry(&[Entry::File("a/./b.txt", b"x")]);
    unsafe_entry(&[Entry::File("a\u{1}b.txt", b"x")]);
    unsafe_entry(&[Entry::File("a\nb.txt", b"x")]);
}

#[test]
fn rejected_zip_after_a_good_entry_leaves_no_escape() {
    let tmp = unsafe_entry(&[Entry::File("good.txt", b"ok"), Entry::File("../bad.txt", b"evil")]);
    assert!(!tmp.join("bad.txt").exists());
}

#[test]
fn garbage_file_is_an_unsafe_entry_error() {
    let tmp = TempDir::new("garbage");
    std::fs::write(tmp.join("pkg.zip"), b"this is not a zip").unwrap();
    std::fs::create_dir_all(tmp.join("out")).unwrap();
    let r = extract(&tmp.join("pkg.zip"), &tmp.join("out"), &mut |_| true);
    assert!(matches!(r, Err(InstallError::UnsafeEntry(_))), "{r:?}");
}

#[test]
fn missing_zip_is_an_io_error() {
    let tmp = TempDir::new("nozip");
    let r = extract(&tmp.join("absent.zip"), tmp.path(), &mut |_| true);
    assert!(matches!(r, Err(InstallError::Io(_))), "{r:?}");
}

#[test]
fn progress_callback_can_cancel() {
    let tmp = TempDir::new("cancel");
    std::fs::write(tmp.join("pkg.zip"), build_zip(&[Entry::File("a", b"1"), Entry::File("b", b"2")])).unwrap();
    std::fs::create_dir_all(tmp.join("out")).unwrap();
    let r = extract(&tmp.join("pkg.zip"), &tmp.join("out"), &mut |_| false);
    assert_eq!(r, Err(InstallError::Cancelled));
    assert!(!tmp.join("out/a").exists());
}

#[test]
fn progress_goes_up_and_ends_at_one() {
    let tmp = TempDir::new("progress");
    std::fs::write(tmp.join("pkg.zip"), build_zip(&[Entry::File("a", b"1"), Entry::File("b", b"2")])).unwrap();
    std::fs::create_dir_all(tmp.join("out")).unwrap();
    let mut seen = Vec::new();
    extract(&tmp.join("pkg.zip"), &tmp.join("out"), &mut |f| {
        seen.push(f);
        true
    })
    .unwrap();
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
    assert_eq!(seen.last(), Some(&1.0));
}

// ---- safe_relative_path directly ----

#[test]
fn safe_relative_path_accepts_normal_names() {
    assert_eq!(safe_relative_path("a/b/c.txt").unwrap(), Some(["a", "b", "c.txt"].iter().collect()));
    assert_eq!(safe_relative_path("dir/").unwrap(), Some("dir".into()));
    assert_eq!(safe_relative_path("").unwrap(), None);
    assert_eq!(safe_relative_path("/").unwrap_or(None), None);
}

#[test]
fn safe_relative_path_rejects_bad_names() {
    for name in
        ["..", "../a", "a/..", "/a", "C:a", "a\\b", "a//b", "./a", "a.", "a ", "CON", "x/nul.txt", "a\u{0}b", "a:b"]
    {
        assert!(safe_relative_path(name).is_err(), "{name:?} should be rejected");
    }
}

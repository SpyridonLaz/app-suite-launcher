use std::path::{Path, PathBuf};

use suite_ui::model::{LibraryPrefs, parse_install_folder};
use suite_ui::theme::name_split;

const DEF: &str = "C:\\Users\\me\\AppData\\Local\\AppSuite\\apps";

fn parse(t: &str) -> Result<Option<PathBuf>, &'static str> {
    parse_install_folder(t, Path::new(DEF))
}

#[test]
fn empty_and_blank_mean_default() {
    assert_eq!(parse(""), Ok(None));
    assert_eq!(parse("   "), Ok(None));
    assert_eq!(parse("\"\""), Ok(None));
}

#[test]
fn relative_path_is_an_error() {
    assert!(parse("Apps").is_err());
    assert!(parse("..\\x").is_err());
}

#[test]
fn absolute_path_is_returned() {
    assert_eq!(parse("D:\\Apps"), Ok(Some(PathBuf::from("D:\\Apps"))));
}

#[test]
fn spaces_and_quotes_are_trimmed() {
    assert_eq!(parse("  \"D:\\Apps\"  "), Ok(Some(PathBuf::from("D:\\Apps"))));
    assert_eq!(parse(" \" D:\\Apps \" "), Ok(Some(PathBuf::from("D:\\Apps"))));
}

#[test]
fn default_in_any_case_or_with_trailing_slash_is_none() {
    assert_eq!(parse(DEF), Ok(None));
    assert_eq!(parse(&DEF.to_uppercase()), Ok(None));
    assert_eq!(parse(&format!("{DEF}\\")), Ok(None));
    assert_eq!(parse(&format!("{DEF}/")), Ok(None));
    assert_eq!(parse(&format!("\"{DEF}\\\"")), Ok(None));
}

#[test]
fn subfolder_of_default_is_not_default() {
    assert!(matches!(parse(&format!("{DEF}\\x")), Ok(Some(_))));
}

#[test]
fn old_prefs_without_install_dir_deserialize() {
    let p: LibraryPrefs = serde_json::from_str(r#"{"pinned":["a"],"hidden":[],"launch_args":{}}"#).unwrap();
    assert_eq!(p.install_dir, None);
    assert_eq!(p.pinned, ["a"]);
}

#[test]
fn prefs_install_dir_round_trips() {
    let p = LibraryPrefs { install_dir: Some(PathBuf::from("D:\\Apps")), ..Default::default() };
    let back: LibraryPrefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back, p);
}

#[test]
fn name_split_splits_before_last_word() {
    assert_eq!(name_split("BitBurrow"), ("Bit", "Burrow"));
    assert_eq!(name_split("GitForge"), ("Git", "Forge"));
    assert_eq!(name_split("NoteCraft"), ("Note", "Craft"));
    assert_eq!(name_split("MyFooBar"), ("MyFoo", "Bar"));
}

#[test]
fn name_split_keeps_unsplittable_names_whole() {
    assert_eq!(name_split("Notes"), ("Notes", ""));
    assert_eq!(name_split("AISTUDIO"), ("AISTUDIO", ""));
    assert_eq!(name_split(""), ("", ""));
    assert_eq!(name_split("lower"), ("lower", ""));
}

#[test]
fn name_split_keeps_names_with_whitespace_whole() {
    assert_eq!(name_split("Bit Burrow"), ("Bit Burrow", ""));
    assert_eq!(name_split("BitBurrow "), ("BitBurrow ", ""));
}

#[test]
fn name_split_handles_lowercase_first_and_non_ascii_without_panicking() {
    assert_eq!(name_split("iPhoneApp"), ("iPhone", "App"));
    assert_eq!(name_split("éCole"), ("é", "Cole"));
    assert_eq!(name_split("日本語"), ("日本語", ""));
    let (a, b) = name_split("ÄpfelBäume");
    assert_eq!(format!("{a}{b}"), "ÄpfelBäume");
}

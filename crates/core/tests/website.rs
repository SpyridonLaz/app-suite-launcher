use serde_json::{Value, json};
use suite_core::Manifest;

/// Parses a manifest with just a `website`; Ok(website) or Err(warning) when it was dropped.
fn entry(website: Option<Value>) -> Result<Option<String>, String> {
    let mut obj = json!({"name": "N"});
    if let Some(w) = website {
        obj["website"] = w;
    }
    let m = Manifest::parse(&serde_json::to_vec(&obj).unwrap()).unwrap();
    assert_eq!(m.name.as_deref(), Some("N"), "a bad website never affects other fields");
    match m.warnings.first() {
        Some(w) => Err(w.clone()),
        None => Ok(m.website),
    }
}

fn site(url: &str) -> Result<Option<String>, String> {
    entry(Some(json!(url)))
}

#[test]
fn missing_website_is_none() {
    assert_eq!(entry(None), Ok(None));
    assert_eq!(entry(Some(Value::Null)), Ok(None));
}

#[test]
fn valid_websites_are_kept_verbatim() {
    for u in [
        "https://example.com",
        "https://example.com/",
        "https://example.com/path?q=1#x",
        "https://example.com?q=1",
        "https://example.com#frag",
        "https://example.com:8443/x",
        "https://a.b.c/p@x",
        "https://example.com/?mail=a@b.c",
    ] {
        assert_eq!(site(u), Ok(Some(u.to_owned())), "{u}");
    }
}

#[test]
fn invalid_websites_are_dropped_with_a_warning() {
    for u in [
        "http://example.com",
        "https:/example.com",
        "https:",
        "https://",
        "https:///x",
        "https://?q=1",
        "https://#x",
        "https://user@host",
        "https://user:pw@host/x",
        "https://@host",
        "https://host@/x",
        "javascript:alert(1)",
        "data:text/html,hi",
        "ftp://example.com",
        "example.com",
        "//example.com",
        "https://a b",
        "https://example.com/a b",
        "https://example.com/\n",
        "https://example.com/\t",
        "https://example.com/\u{7}",
        "https://exa\u{a0}mple.com",
    ] {
        assert!(site(u).is_err(), "{u:?}");
    }
}

#[test]
fn empty_website_is_none_not_a_warning() {
    assert_eq!(site(""), Ok(None));
}

#[test]
fn non_string_website_is_dropped_with_a_warning() {
    assert!(entry(Some(json!(5))).is_err());
}

#[test]
fn website_length_boundary() {
    let ok = format!("https://example.com/{}", "a".repeat(200 - 20));
    assert_eq!(ok.len(), 200);
    assert!(site(&ok).unwrap().is_some());
    assert!(site(&format!("{ok}a")).is_err());
}

/// ASSUMPTION: the scheme is case-sensitive, so `HTTPS://` is rejected (current behaviour).
#[test]
fn assumption_uppercase_scheme_is_rejected() {
    assert!(site("HTTPS://example.com").is_err());
    assert!(site("Https://example.com").is_err());
}

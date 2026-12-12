use serde_json::{Value, json};
use suite_core::Catalog;

fn entry(website: Option<Value>) -> Result<Option<String>, String> {
    let mut r = json!({"id": "cand", "name": "N", "repo": "o/n", "publisher": "P", "color": "#112233", "exe": "a.exe"});
    if let Some(w) = website {
        r["website"] = w;
    }
    let good = json!({"id": "good", "name": "N", "repo": "o/n", "publisher": "P", "color": "#112233", "exe": "a.exe"});
    let bytes = serde_json::to_vec(&json!({"schema": 1, "apps": [good, r]})).unwrap();
    let c = Catalog::parse_unverified(&bytes).unwrap();
    match c.skipped.first() {
        Some(e) => Err(e.reason.clone()),
        None => Ok(c.apps[1].website.clone()),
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
fn invalid_websites_skip_the_row() {
    for u in [
        "",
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
        " https://example.com",
        "https://example.com ",
        "https://example.com/\u{7}",
        "https://exa\u{a0}mple.com",
    ] {
        assert!(site(u).is_err(), "{u:?}");
    }
}

#[test]
fn non_string_website_skips_the_row() {
    assert!(entry(Some(json!(5))).is_err());
}

#[test]
fn website_length_boundary() {
    let ok = format!("https://example.com/{}", "a".repeat(200 - 20));
    assert_eq!(ok.len(), 200);
    assert!(site(&ok).is_ok());
    assert!(site(&format!("{ok}a")).is_err());
}

/// ASSUMPTION: the scheme is case-sensitive, so `HTTPS://` is rejected (current behaviour).
#[test]
fn assumption_uppercase_scheme_is_rejected() {
    assert!(site("HTTPS://example.com").is_err());
    assert!(site("Https://example.com").is_err());
}

#[test]
fn bad_website_skips_only_that_row() {
    let good = json!({"id": "good", "name": "N", "repo": "o/n", "publisher": "P", "color": "#112233", "exe": "a.exe"});
    let mut bad = good.clone();
    bad["id"] = json!("bad");
    bad["website"] = json!("http://x.com");
    let bytes = serde_json::to_vec(&json!({"schema": 1, "apps": [bad, good]})).unwrap();
    let c = Catalog::parse_unverified(&bytes).unwrap();
    assert_eq!(c.apps.len(), 1);
    assert_eq!(c.skipped[0].id.as_deref(), Some("bad"));
}

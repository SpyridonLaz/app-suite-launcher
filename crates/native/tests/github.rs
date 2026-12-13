mod common;

use common::{Reply, Server, asset_path};
use suite_native::github::{Asset, Client, FetchError, copy_limited, read_limited};

const RELEASES: &str = "/repos/o/app/releases?per_page=50";

fn asset(id: u64) -> Asset {
    Asset { id, name: "x.zip".into(), size: 0 }
}

fn download(client: &Client, id: u64, max: u64) -> (Result<u64, FetchError>, Vec<u8>) {
    let mut out = Vec::new();
    let r = client.download_asset("o/app", &asset(id), max, &mut out, &mut |_| true);
    (r, out)
}

// ---- status mapping ----

fn error_for(reply: Reply) -> FetchError {
    let server = Server::start();
    server.route(RELEASES, reply);
    Client::with_base(&server.base(), None).releases("o/app").unwrap_err()
}

#[test]
fn status_404_is_not_found() {
    assert_eq!(error_for(Reply::status(404)), FetchError::NotFound);
}

#[test]
fn status_403_with_exhausted_quota_is_rate_limited() {
    assert_eq!(error_for(Reply::status(403).header("x-ratelimit-remaining", "0")), FetchError::RateLimited);
}

#[test]
fn status_403_with_quota_left_is_denied() {
    assert_eq!(error_for(Reply::status(403).header("x-ratelimit-remaining", "42")), FetchError::Denied);
    assert_eq!(error_for(Reply::status(403)), FetchError::Denied);
}

#[test]
fn status_401_is_denied() {
    assert_eq!(error_for(Reply::status(401)), FetchError::Denied);
}

#[test]
fn status_429_is_rate_limited() {
    assert_eq!(error_for(Reply::status(429)), FetchError::RateLimited);
}

#[test]
fn status_500_is_http_500() {
    assert_eq!(error_for(Reply::status(500)), FetchError::Http(500));
}

#[test]
fn unexpected_success_code_is_http_error() {
    assert_eq!(error_for(Reply::status(204)), FetchError::Http(204));
}

#[test]
fn nothing_listening_is_a_network_error() {
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let client = Client::with_base(&format!("http://127.0.0.1:{port}"), None);
    assert!(matches!(client.releases("o/app"), Err(FetchError::Network(_))));
}

#[test]
fn invalid_json_is_a_bad_response() {
    assert!(matches!(error_for(Reply::ok("not json")), FetchError::BadResponse(_)));
}

// ---- releases ----

#[test]
fn releases_parse_and_drop_drafts() {
    let server = Server::start();
    server.route(
        RELEASES,
        Reply::ok(
            r#"[{"tag_name":"v1.0.0","draft":false,"prerelease":false,"published_at":"2026-12-12T22:08:50Z",
                 "assets":[{"id":1,"name":"a.zip","size":10}]},
                {"tag_name":"v2.0.0","draft":true},
                {"tag_name":"v1.1.0-beta.1","prerelease":true}]"#,
        ),
    );
    let releases = Client::with_base(&server.base(), None).releases("o/app").unwrap();
    let tags: Vec<_> = releases.iter().map(|r| r.tag_name.as_str()).collect();
    assert_eq!(tags, ["v1.0.0", "v1.1.0-beta.1"]);
    assert_eq!(releases[0].assets[0].size, 10);
    assert!(releases[1].prerelease);
}

#[test]
fn repo_file_asks_for_the_raw_media_type() {
    let server = Server::start();
    server.route("/repos/o/app/contents/catalog/apps.json?ref=main", Reply::ok("RAW"));
    let bytes = Client::with_base(&server.base(), None).repo_file("o/app", "catalog/apps.json", "main").unwrap();
    assert_eq!(bytes, b"RAW");
    let req = &server.requests()[0];
    assert_eq!(req.headers["accept"], "application/vnd.github.raw");
}

#[test]
fn base_url_trailing_slash_is_tolerated() {
    let server = Server::start();
    server.route(RELEASES, Reply::ok("[]"));
    let client = Client::with_base(&format!("{}/", server.base()), None);
    assert!(client.releases("o/app").unwrap().is_empty());
}

#[test]
fn etag_is_reused_on_304() {
    let server = Server::start();
    server.route_with(RELEASES, |req| match req.headers.get("if-none-match") {
        Some(tag) if tag == "\"v1\"" => Reply::status(304),
        _ => Reply::ok(r#"[{"tag_name":"v1.0.0"}]"#).header("ETag", "\"v1\""),
    });
    let client = Client::with_base(&server.base(), None);
    let first = client.releases("o/app").unwrap();
    let second = client.releases("o/app").unwrap();
    assert_eq!(first, second);
    assert_eq!(second.len(), 1);
    let reqs = server.requests_to(RELEASES);
    assert_eq!(reqs.len(), 2);
    assert!(!reqs[0].headers.contains_key("if-none-match"));
    assert_eq!(reqs[1].headers["if-none-match"], "\"v1\"");
}

#[test]
fn oversized_text_response_is_too_large() {
    let server = Server::start();
    let big = vec![b' '; 8 * 1024 * 1024 + 10];
    server.route(RELEASES, Reply::ok(big));
    assert_eq!(Client::with_base(&server.base(), None).releases("o/app").unwrap_err(), FetchError::TooLarge);
}

// ---- token handling ----

#[test]
fn token_is_sent_on_api_requests_only_as_bearer_header() {
    let server = Server::start();
    server.route(RELEASES, Reply::ok("[]"));
    let client = Client::with_base(&server.base(), Some("sekret".into()));
    assert!(client.is_signed_in());
    client.releases("o/app").unwrap();
    let req = &server.requests()[0];
    assert_eq!(req.headers["authorization"], "Bearer sekret");
    assert!(!req.path.contains("sekret"), "token must never be in a URL");
}

#[test]
fn no_token_means_no_authorization_header() {
    let server = Server::start();
    server.route(RELEASES, Reply::ok("[]"));
    for token in [None, Some(String::new())] {
        let client = Client::with_base(&server.base(), token);
        assert!(!client.is_signed_in());
        client.releases("o/app").unwrap();
    }
    assert!(server.requests().iter().all(|r| !r.headers.contains_key("authorization")));
}

#[test]
fn debug_output_never_shows_the_token() {
    let client = Client::with_base("http://127.0.0.1:1", Some("sekret-token".into()));
    assert!(!format!("{client:?}").contains("sekret-token"));
}

#[test]
fn login_reads_the_user_name() {
    let server = Server::start();
    server.route("/user", Reply::ok(r#"{"login":"octo"}"#));
    assert_eq!(Client::with_base(&server.base(), Some("t".into())).login().unwrap(), "octo");
}

// ---- download_asset ----

#[test]
fn direct_200_download_sends_the_token_to_the_api() {
    let server = Server::start();
    server.route(&asset_path(5), Reply::ok("PAYLOAD"));
    let client = Client::with_base(&server.base(), Some("tok".into()));
    let (r, out) = download(&client, 5, 1000);
    assert_eq!(r, Ok(7));
    assert_eq!(out, b"PAYLOAD");
    let req = &server.requests()[0];
    assert_eq!(req.headers["accept"], "application/octet-stream");
    assert_eq!(req.headers["authorization"], "Bearer tok");
}

#[test]
fn redirect_sends_token_to_api_but_not_to_storage() {
    for code in [301, 302, 303, 307, 308] {
        let server = Server::start();
        let storage = format!("{}/storage/blob", server.base());
        server.route(&asset_path(5), Reply::redirect(code, &storage));
        server.route("/storage/blob", Reply::ok("PAYLOAD"));
        let client = Client::with_base(&server.base(), Some("tok".into()));
        let (r, out) = download(&client, 5, 1000);
        assert_eq!(r, Ok(7), "code {code}");
        assert_eq!(out, b"PAYLOAD");

        let api = server.requests_to(&asset_path(5));
        let blob = server.requests_to("/storage/blob");
        assert_eq!(api.len(), 1);
        assert_eq!(blob.len(), 1, "storage must be requested exactly once");
        assert_eq!(api[0].headers["authorization"], "Bearer tok", "API request carries the token");
        assert!(!blob[0].headers.contains_key("authorization"), "storage request leaked the token (code {code})");
    }
}

#[test]
fn storage_that_redirects_again_still_never_sees_the_token() {
    let server = Server::start();
    server.route(&asset_path(5), Reply::redirect(302, &format!("{}/s1", server.base())));
    server.route("/s1", Reply::redirect(302, &format!("{}/s2", server.base())));
    server.route("/s2", Reply::ok("DATA"));
    let client = Client::with_base(&server.base(), Some("tok".into()));
    let (r, out) = download(&client, 5, 1000);
    assert_eq!(r, Ok(4), "{r:?}");
    assert_eq!(out, b"DATA");
    for path in ["/s1", "/s2"] {
        assert!(server.requests_to(path).iter().all(|r| !r.headers.contains_key("authorization")), "{path}");
    }
}

#[test]
fn redirect_to_plain_http_elsewhere_is_refused() {
    for location in
        ["http://example.com/file", "ftp://example.com/file", "file:///C:/x", "//example.com/x", "/relative"]
    {
        let server = Server::start();
        server.route(&asset_path(5), Reply::redirect(302, location));
        let client = Client::with_base(&server.base(), Some("tok".into()));
        let (r, out) = download(&client, 5, 1000);
        assert!(matches!(r, Err(FetchError::BadResponse(_))), "{location} -> {r:?}");
        assert!(out.is_empty());
    }
}

/// `starts_with("http://127.0.0.1")` also matches a host such as `127.0.0.1.evil.example`.
#[test]
fn redirect_to_a_lookalike_loopback_host_is_refused() {
    for location in ["http://127.0.0.1.evil.example/x", "http://127.0.0.1@evil.example/x", "http://127.0.0.10/x"] {
        let server = Server::start();
        server.route(&asset_path(5), Reply::redirect(302, location));
        let client = Client::with_base(&server.base(), Some("tok".into()));
        let (r, _) = download(&client, 5, 1000);
        assert!(matches!(r, Err(FetchError::BadResponse(_))), "{location} -> {r:?}");
    }
}

#[test]
fn redirect_without_location_is_a_bad_response() {
    let server = Server::start();
    server.route(&asset_path(5), Reply::status(302));
    let client = Client::with_base(&server.base(), None);
    assert!(matches!(download(&client, 5, 1000).0, Err(FetchError::BadResponse(_))));
}

#[test]
fn download_over_the_cap_is_too_large() {
    let server = Server::start();
    server.route(&asset_path(5), Reply::ok(vec![0u8; 100]));
    let client = Client::with_base(&server.base(), None);
    assert_eq!(download(&client, 5, 99).0, Err(FetchError::TooLarge));
    assert_eq!(download(&client, 5, 100).0, Ok(100), "exactly the cap is fine");
}

#[test]
fn download_status_errors_map_like_api_errors() {
    for (reply, expected) in [
        (Reply::status(404), FetchError::NotFound),
        (Reply::status(401), FetchError::Denied),
        (Reply::status(403).header("x-ratelimit-remaining", "0"), FetchError::RateLimited),
    ] {
        let server = Server::start();
        server.route(&asset_path(5), reply);
        let client = Client::with_base(&server.base(), None);
        assert_eq!(download(&client, 5, 10).0, Err(expected));
    }
}

#[test]
fn storage_404_after_redirect_is_not_found() {
    let server = Server::start();
    server.route(&asset_path(5), Reply::redirect(302, &format!("{}/gone", server.base())));
    let client = Client::with_base(&server.base(), Some("t".into()));
    assert_eq!(download(&client, 5, 10).0, Err(FetchError::NotFound));
}

#[test]
fn download_can_be_cancelled_by_the_chunk_callback() {
    let server = Server::start();
    server.route(&asset_path(5), Reply::ok(vec![1u8; 1000]));
    let client = Client::with_base(&server.base(), None);
    let mut out = Vec::new();
    let r = client.download_asset("o/app", &asset(5), 10_000, &mut out, &mut |_| false);
    assert_eq!(r, Err(FetchError::Cancelled));
}

// ---- read_limited / copy_limited ----

#[test]
fn read_limited_accepts_up_to_the_cap() {
    assert_eq!(read_limited(&b"abc"[..], 3).unwrap(), b"abc");
    assert_eq!(read_limited(&b""[..], 0).unwrap(), b"");
    assert_eq!(read_limited(&b""[..], 5).unwrap(), b"");
}

#[test]
fn read_limited_refuses_one_byte_over_the_cap() {
    assert_eq!(read_limited(&b"abcd"[..], 3), Err(FetchError::TooLarge));
    assert_eq!(read_limited(&b"a"[..], 0), Err(FetchError::TooLarge));
}

#[test]
fn read_limited_with_u64_max_does_not_overflow_or_hang() {
    // max + 1 would overflow; the call must not panic in debug builds.
    let r = std::panic::catch_unwind(|| read_limited(&b"abc"[..], u64::MAX));
    assert!(r.is_ok(), "read_limited panicked on max = u64::MAX");
}

#[test]
fn copy_limited_copies_and_reports_the_total() {
    let data = vec![7u8; 200_000]; // more than one 64 KiB chunk
    let mut out = Vec::new();
    let mut seen = Vec::new();
    let n = copy_limited(&data[..], &mut out, 200_000, &mut |t| {
        seen.push(t);
        true
    })
    .unwrap();
    assert_eq!(n, 200_000);
    assert_eq!(out, data);
    assert!(seen.len() >= 3 && seen.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(seen.last(), Some(&200_000));
}

#[test]
fn copy_limited_refuses_over_the_cap_and_does_not_write_the_excess() {
    let data = vec![7u8; 200_000];
    let mut out = Vec::new();
    let r = copy_limited(&data[..], &mut out, 199_999, &mut |_| true);
    assert_eq!(r, Err(FetchError::TooLarge));
    assert!(out.len() as u64 <= 199_999, "wrote {} bytes past the cap", out.len());
}

#[test]
fn copy_limited_exact_cap_is_fine_and_empty_input_is_zero() {
    let mut out = Vec::new();
    assert_eq!(copy_limited(&b"abc"[..], &mut out, 3, &mut |_| true), Ok(3));
    let mut out = Vec::new();
    assert_eq!(copy_limited(&b""[..], &mut out, 0, &mut |_| true), Ok(0));
}

#[test]
fn copy_limited_cancel_stops_early() {
    let data = vec![0u8; 300_000];
    let mut out = Vec::new();
    let mut calls = 0;
    let r = copy_limited(&data[..], &mut out, u64::MAX, &mut |_| {
        calls += 1;
        calls < 2
    });
    assert_eq!(r, Err(FetchError::Cancelled));
    assert_eq!(calls, 2);
    assert!(out.len() < data.len());
}

struct FailingWriter;
impl std::io::Write for FailingWriter {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("disk full"))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn copy_limited_write_failure_is_an_io_error() {
    let r = copy_limited(&b"abc"[..], &mut FailingWriter, 10, &mut |_| true);
    assert!(matches!(r, Err(FetchError::Io(ref m)) if m.contains("disk full")), "{r:?}");
}

#[test]
fn fetch_error_messages_do_not_panic() {
    for e in [
        FetchError::NotFound,
        FetchError::Denied,
        FetchError::RateLimited,
        FetchError::Http(500),
        FetchError::Network("x".into()),
        FetchError::TooLarge,
        FetchError::Cancelled,
        FetchError::Io("x".into()),
        FetchError::BadResponse("x".into()),
    ] {
        assert!(!e.to_string().is_empty());
    }
}

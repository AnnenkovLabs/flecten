use fl_base::error::codes;
use fl_provider_wire::{is_secret_header, merge_headers, sanitize_body};

use crate::support::headers;

#[test]
fn headers_from_the_settings_are_checked_and_their_secrets_removed() {
    let mut target = headers(&[("Authorization", "Bearer old")]);
    let source = |name: &str, value: &str| {
        [(name.to_owned(), value.to_owned())]
            .into_iter()
            .collect::<indexmap::IndexMap<_, _>>()
    };
    merge_headers(&mut target, &source("AUTHORIZATION", " Bearer new-token ")).expect("a header");
    merge_headers(&mut target, &source("X-Goog-Api-Key", "gemini-token")).expect("a header");
    assert_eq!(target.len(), 2);
    assert!(!format!("{target:?}").contains("token"));
    let text = sanitize_body("new-token, Bearer new-token, gemini-token, old", &target);
    assert_eq!(text, "[redacted], [redacted], [redacted], old");
    assert_eq!(
        sanitize_body(&"я".repeat(3000), &target).chars().count(),
        2000
    );

    let error = merge_headers(&mut target, &source("bad name", "x")).expect_err("a bad name");
    assert_eq!(error.code, codes::INVALID_INPUT);
    assert!(merge_headers(&mut target, &source("x-line", "a\nb")).is_err());
    assert!(is_secret_header(" Cookie ") && !is_secret_header("x-title"));
}

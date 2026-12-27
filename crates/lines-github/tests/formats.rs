use std::process::Command;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::testing::temp_dir;
use fl_lines_github::{
    app_jwt, fence, fix_link, mentions, render_block, repo_of_remote, thread_id, valid_signature,
};
use fl_proto::task_progress::TaskProgress;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaKeyPair, UnparsedPublicKey};
use serde_json::json;

/// A new PKCS#1 key, the form GitHub issues.
pub fn private_key() -> String {
    let folder = temp_dir();
    let path = folder.join("key.pem");
    let made = Command::new("openssl")
        .args(["genrsa", "-traditional", "-out"])
        .arg(&path)
        .arg("2048")
        .output()
        .unwrap();
    assert!(made.status.success(), "openssl could not make a key");
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn the_app_token_is_signed_with_the_key_of_the_app() {
    let pem = private_key();
    let token = app_jwt(42, &pem, 1_000_000).unwrap();
    let parts: Vec<_> = token.split('.').collect();
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).unwrap();
    assert_eq!(decode(parts[0]), br#"{"alg":"RS256","typ":"JWT"}"#);
    assert_eq!(decode(parts[1]), br#"{"iat":970,"exp":1510,"iss":"42"}"#);
    let body: String = pem.lines().filter(|l| !l.starts_with('-')).collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(body)
        .unwrap();
    let public = RsaKeyPair::from_der(&der).unwrap();
    let key = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, public.public().as_ref());
    let signed = format!("{}.{}", parts[0], parts[1]);
    key.verify(signed.as_bytes(), &decode(parts[2])).unwrap();
}

#[test]
fn webhooks_are_verified_on_the_raw_body() {
    // The example of GitHub's documentation.
    let header = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
    let raw = b"Hello, World!";
    assert!(valid_signature(
        "It's a Secret to Everybody",
        raw,
        Some(header)
    ));
    assert!(!valid_signature("another", raw, Some(header)));
    assert!(!valid_signature(
        "It's a Secret to Everybody",
        b"Hello",
        Some(header)
    ));
    assert!(!valid_signature("", raw, Some(header)));
    assert!(!valid_signature("x", raw, Some("sha256=zz")));
    assert!(!valid_signature("x", raw, None));
}

#[test]
fn names_quotes_and_links() {
    assert!(mentions("hi @flecten-test, look", "flecten-test"));
    assert!(!mentions("@flecten-testing", "flecten-test"));
    assert!(!mentions("me@flecten-test", "flecten-test"));
    assert!(mentions("@Flecten-Test look", "flecten-test"));
    assert_eq!(fence("a ```` b"), "`````text\na ```` b\n`````");
    assert_eq!(thread_id("Acme/My.Widgets", 7), "github-acme-my-widgets-7");
    let long = thread_id(&format!("owner/{}", "n".repeat(90)), 12345);
    assert_eq!(long.len(), 80);
    assert!(long.ends_with("n-12345"));
    let widgets = Some("acme/widgets".to_owned());
    assert_eq!(repo_of_remote("git@github.com:acme/widgets.git\n"), widgets);
    assert_eq!(repo_of_remote("https://github.com/acme/widgets"), widgets);
    assert_eq!(
        repo_of_remote("ssh://git@github.com/acme/widgets.git"),
        widgets
    );
    assert_eq!(repo_of_remote("https://gitlab.com/acme/widgets"), None);
    assert_eq!(repo_of_remote("https://github.com/acme"), None);
    assert_eq!(
        fix_link("lines", "acme/widgets", 7, 100),
        "[Fix in Flecten](https://annenkovlabs.github.io/flecten/open/#line=lines&repo=acme%2Fwidgets&number=7&comment=100)"
    );
}

#[test]
fn the_progress_block_comes_from_the_snapshot_of_the_task() {
    let progress: TaskProgress = serde_json::from_value(json!({
        "taskId": "t", "revision": 1, "status": "running", "phase": "working",
        "basis": "steps", "rounds": 1, "check": "absent", "reviewed": false,
        "value": 0.42, "confirmed": 0.4, "at": 1000, "startedAt": 0, "activeMs": 1000,
        "detail": { "unit": "steps", "done": 2, "total": 5 }, "step": "Testing",
        "eta": { "lowMs": 60000, "highMs": 150000 },
    }))
    .unwrap();
    assert_eq!(
        render_block("Review", "Lines", &progress, 1000),
        "Review · Lines\n[████████░░░░░░░░░░░░] 42%  Testing (2 of 5) · about 3 min left"
    );
}

//! Secrets and the tags that stand for them.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use fl_base::redact::redact;
use fl_events::ToolResult;
use fl_policy::Vault;
use fl_ports::SecretVault;
use serde_json::{Value, json};

const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwx123456789012";
const OPENAI: &str = "sk-proj-abcdefghijklmnop_1234567890";
const PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIIE-sealed-value\n-----END PRIVATE KEY-----";

fn jwt() -> String {
    let parts = [
        r#"{"alg":"HS256","typ":"JWT"}"#,
        r#"{"sub":"test-user"}"#,
        "signature-1234567890",
    ];
    parts.map(|part| URL_SAFE_NO_PAD.encode(part)).join(".")
}

/// Protects a text and brings it back.
fn hides(source: &str, secret: &str) {
    let vault = Vault::new();
    let protected = vault.protect_text(source);
    assert!(!protected.contains(secret), "{protected}");
    assert!(protected.contains("[[secret_"), "{source}");
    assert_eq!(vault.try_restore(json!(protected)).unwrap(), json!(source));
    assert_eq!(vault.protect_text(&protected), protected);
}

#[test]
fn recognizes_credentials_by_name_place_and_format() {
    let google = format!("AIza{}", "A".repeat(35));
    let jwt = jwt();
    for (source, secret) in [
        (
            "export SERVICE_API_KEY='opaque-real-credential' # comment",
            "opaque-real-credential",
        ),
        (
            r#"{"headers":{"Authorization":"Bearer opaque-json-credential"}}"#,
            "opaque-json-credential",
        ),
        (
            r#"  database_password: "correct horse battery staple""#,
            "correct horse battery staple",
        ),
        (
            "credential AKIAIOSFODNN7EXAMPLE done",
            "AKIAIOSFODNN7EXAMPLE",
        ),
        (&format!("credential {google} done"), &google),
        (&format!("credential {TOKEN} done"), TOKEN),
        (&format!("credential {OPENAI} done"), OPENAI),
        (&format!("credential {jwt} done"), &jwt),
        (&format!("before\n{PEM}\nafter"), PEM),
        (
            "-----BEGIN RSA PRIVATE KEY-----\nprivate material",
            "private material",
        ),
        (
            "send Bearer bearer-opaque-value to service",
            "bearer-opaque-value",
        ),
        (
            "Authorization: Basic dXNlcjpwYXNzd29yZDEyMw==",
            "dXNlcjpwYXNzd29yZDEyMw==",
        ),
        (
            "postgres://admin:p4sswordvalue@database.test:5432/project",
            "p4sswordvalue",
        ),
        // The escape is no real one, but the password is.
        (
            "postgres://admin:p4ss%word100%@database.test:5432/project",
            "p4ss%word100%",
        ),
        (
            "https://service.test/api?access_token=opaque-query-token&count=2",
            "opaque-query-token",
        ),
        (&format!("key={OPENAI}"), OPENAI),
    ] {
        hides(source, secret);
    }
    for prefix in [
        "xoxb-", "xoxp-", "xapp-", "npm_", "pypi-", "glpat-", "hf_", "lin_api_", "sk_live_",
        "rk_test_",
    ] {
        let token = prefix.to_owned() + &"a".repeat(40);
        hides(&format!("see {token}."), &token);
    }
}

#[test]
fn leaves_ordinary_text_alone() {
    let vault = Vault::new();
    let ordinary = "count=1234\nmax_tokens=4096\ntoken_count=3\npath=src/index.ts\npassword=\"x\"\nissue ghp_short\nidentifier abcdef1234567890";
    assert_eq!(vault.protect_text(ordinary), ordinary);
    assert!(vault.values().is_empty());
}

#[test]
fn restores_tags_anywhere_in_edits_and_commands() {
    let vault = Vault::new();
    let tagged = vault.protect_text("PRIVATE_TOKEN=opaque-edit-secret-123456");
    let tag = tagged.strip_prefix("PRIVATE_TOKEN=").unwrap();
    let digits = tag
        .strip_prefix("[[secret_")
        .unwrap()
        .strip_suffix("]]")
        .unwrap();
    assert!(digits.len() == 64 && digits.chars().all(|char| char.is_ascii_hexdigit()));
    let call = json!({ "edit": format!("before {tag} after"), "command": format!("tool --token='{tag}'") });
    assert_eq!(
        vault.restore(call),
        json!({
            "edit": "before opaque-edit-secret-123456 after",
            "command": "tool --token='opaque-edit-secret-123456'",
        })
    );
    assert!(vault.contains("a opaque-edit-secret-123456 b"));
    assert!(!vault.contains(tag));
    assert_eq!(
        vault.register("opaque-edit-secret-123456").as_deref(),
        Some(tag)
    );
}

#[test]
fn searches_a_whole_structure_before_it_changes_any_of_it() {
    let vault = Vault::new();
    let secret = "opaque-structured-credential-5231";
    let input = json!({
        "earlier": format!("copy {secret}"),
        "credentials": { "apiKey": secret, "nested": [{ "authorization": format!("Bearer {TOKEN}") }] },
        secret: { "zero": 0, "yes": true, "no": null },
    });
    let protected = vault.protect(input.clone());
    let text = protected.to_string();
    assert!(!text.contains(secret) && !text.contains(TOKEN), "{text}");
    let last = protected.as_object().unwrap().values().next_back();
    assert_eq!(last, Some(&json!({ "zero": 0, "yes": true, "no": null })));
    assert_eq!(vault.try_restore(protected).unwrap(), input);
}

#[test]
fn hides_the_encodings_of_a_known_secret() {
    let vault = Vault::new();
    let secret = r#"opaque / "credential" 987654321"#;
    vault.seed(&[secret.into()]);
    let variants = json!([
        secret,
        "opaque%20%2F%20%22credential%22%20987654321",
        r#"opaque / \"credential\" 987654321"#,
        STANDARD.encode(secret),
        URL_SAFE_NO_PAD.encode(secret),
        fl_base::hash::hex(secret.as_bytes()),
    ]);
    let protected = vault.protect(variants.clone());
    for tag in protected.as_array().unwrap() {
        let tag = tag.as_str().unwrap();
        assert!(tag.starts_with("[[secret_") && tag.ends_with("]]"), "{tag}");
    }
    assert_eq!(vault.try_restore(protected).unwrap(), variants);
}

#[test]
fn tags_of_another_vault_and_broken_tags_are_refused() {
    let (first, second) = (Vault::new(), Vault::new());
    let tag = first.register("same-secret-in-two-sessions").unwrap();
    assert_ne!(second.register("same-secret-in-two-sessions").unwrap(), tag);
    let refuse = |vault: &Vault, text: &str| vault.try_restore(json!(text)).unwrap_err().message;
    assert_eq!(refuse(&second, &tag), "Unknown provider secret tag");
    assert_eq!(
        refuse(&first, "[[secret_missing]]"),
        "Unknown provider secret tag"
    );
    assert_eq!(
        refuse(&first, "[[secret_incomplete"),
        "Unknown or incomplete provider secret tag"
    );
    assert_eq!(second.restore(json!(tag)), json!(tag));
}

#[test]
fn overlapping_values_and_short_secrets_do_not_break_tags() {
    let vault = Vault::new();
    vault.seed(&[
        "aaaa".into(),
        "aaaa-longer-value".into(),
        "1234".into(),
        "e".into(),
    ]);
    let input = "aaaa-longer-value aaaa 1234 e";
    let output = vault.protect_text(input);
    assert_eq!(vault.try_restore(json!(output)).unwrap(), json!(input));
    assert_eq!(vault.protect_text(&output), output);
}

#[test]
fn text_that_only_looks_like_a_tag_shelters_nothing() {
    let vault = Vault::new();
    let secret = "opaque-tag-shelter-value-5632";
    vault.register(secret);
    for source in [
        format!("[[secret_{secret}]]"),
        format!("[[secret_incomplete {secret}"),
    ] {
        assert!(!vault.protect_text(&source).contains(secret));
    }
    // A value that holds a tag already is no reason to fail.
    let tag = vault.register(secret).unwrap();
    let command = format!("tool --token={tag}' && echo \"$ORIGINAL\"");
    assert_eq!(vault.protect_text(&command), command);
}

#[test]
fn secrets_are_masked_in_logs_while_any_vault_knows_them() {
    let secret = "opaque-log-boundary-credential-4321";
    let (first, second) = (Vault::new(), Vault::new());
    first.register(secret);
    second.register(secret);
    assert_eq!(redact(secret), "[redacted]");
    assert_eq!(redact(&STANDARD.encode(secret)), "[redacted]");
    drop(first);
    assert_eq!(redact(secret), "[redacted]");
    drop(second);
    assert_eq!(redact(secret), secret);
}

#[test]
fn a_result_is_protected_in_every_text_a_tool_wrote() {
    let vault = Vault::new();
    let result = ToolResult {
        output: format!("PASSWORD={TOKEN}"),
        error: Some(format!("no {TOKEN}")),
        notice: Some(TOKEN.into()),
        trailer: Some(TOKEN.into()),
        data: Some(json!({ "stdout": TOKEN })),
        full_output_path: Some(format!("/logs/{TOKEN}")),
        ..ToolResult::default()
    };
    let protected = serde_json::to_value(vault.protect_result(result)).unwrap();
    assert!(!protected.to_string().contains(TOKEN));
    assert_eq!(protected["ok"], Value::Bool(false));
}

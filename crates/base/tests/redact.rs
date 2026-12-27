use fl_base::redact::{
    RedactionStream, Redactor, has_used_secrets, hide_from_models, hide_used_secrets, redact,
    redact_string, redact_value, register_secret,
};
use serde_json::json;

const JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlMTIzNDU2";

fn chunks(text: &str, size: usize, known: &[&str]) -> String {
    let known: Vec<String> = known.iter().map(|secret| secret.to_string()).collect();
    let mut stream = RedactionStream::new(&known);
    let chars: Vec<char> = text.chars().collect();
    let mut output: String = chars
        .chunks(size)
        .map(|chunk| stream.push(&chunk.iter().collect::<String>()))
        .collect();
    output.push_str(&stream.finish());
    output
}

#[test]
fn tokens_are_known_by_their_format() {
    let google = format!("AIza{}", "A".repeat(35));
    let cases = [
        ("AKIAIOSFODNN7EXAMPLE", "[redacted:AKIA…MPLE]"),
        (google.as_str(), "[redacted:AIza…AAAA]"),
        ("ghp_bbbbbbbbbbbbbbbbbbbbbbbbbbbb", "[redacted:ghp_…bbbb]"),
        (
            "github_pat_cccccccccccccccccccccccc",
            "[redacted:gith…cccc]",
        ),
        (JWT, "[redacted:eyJh…NDU2]"),
        ("Bearer abcdefghijklmnopqrst", "Bearer [redacted:abcd…qrst]"),
    ];
    for (secret, masked) in cases {
        let once = redact(&format!("use {secret} now")).into_owned();
        assert_eq!(once, format!("use {masked} now"));
        assert_eq!(redact(&once), once);
    }
    let pem = "a\n-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----\nb";
    assert_eq!(redact(pem), "a\n[redacted:pem]\nb");
}

#[test]
fn a_value_is_masked_after_the_name_of_a_credential() {
    let cases = [
        (
            "apiKey=\"abcdefghijklmnopqrstu\"",
            "apiKey=\"[redacted:abcd…rstu]\"",
        ),
        (
            "\"secret\" = 'abcdefghijklmnopqrstu'",
            "\"secret\" = '[redacted:abcd…rstu]'",
        ),
        (
            "Authorization: Bearer abcdefghijklmnopqrst",
            "Authorization: Bearer [redacted:abcd…qrst]",
        ),
        (
            "{apiKey:\"abcdefghijklmnopqrstu\"}",
            "{apiKey:\"[redacted:abcd…rstu]\"}",
        ),
        (
            r#"{"AWS_SECRET_ACCESS_KEY":"abc1234567890","set-cookie":"sid=1","authorization_url":"https://a.test/login"}"#,
            r#"{"AWS_SECRET_ACCESS_KEY":"[redacted]","set-cookie":"[redacted]","authorization_url":"https://a.test/login"}"#,
        ),
        ("TOKEN=one two\nnext", "TOKEN=[redacted]\nnext"),
        ("password: \"it\\\"s\" ok", "password: \"[redacted]\" ok"),
        // The text was cut before the closing quote.
        (
            "password = \"correct horse\nnext",
            "password = \"[redacted]\nnext",
        ),
        ("{\"max_tokens\":\"100\"}", "{\"max_tokens\":\"100\"}"),
    ];
    for (text, masked) in cases {
        assert_eq!(redact(text), masked);
        assert_eq!(redact(masked), masked);
    }
}

#[test]
fn json_changes_only_where_a_secret_stands() {
    let plain = r#"{ "id": 12345678901234567890, "cost": 1.50, "token_count": 3, "u": "\u00e9" }"#;
    assert!(matches!(
        redact_string(plain),
        std::borrow::Cow::Borrowed(_)
    ));
    let text = r#"{ "id": 12345678901234567890, "token": "abcdefghijklmnopqrstu", "cookie": {"a": ["]"]}, "secret": 5, "n": "{\"apiKey\": \"abc\", \"x\": 1.0}" }"#;
    let masked = r#"{ "id": 12345678901234567890, "token": "[redacted:abcd…rstu]", "cookie": "[redacted]", "secret": 5, "n": "{\"apiKey\": \"[redacted]\", \"x\": 1.0}" }"#;
    assert_eq!(redact_string(text), masked);
}

#[test]
fn values_are_masked_at_any_depth() {
    let mut value = json!({
        "provider": { "apiKey": "short", "headers": { "authorization": format!("Bearer {JWT}") } },
        "calls": [{ "args": { "token": ["a", "b"] }, "output": format!("got {JWT}") }],
        "count": 2,
        "missing": null,
    });
    redact_value(&mut value);
    let expected = json!({
        "provider": { "apiKey": "[redacted]", "headers": { "authorization": "Bearer [redacted:eyJh…NDU2]" } },
        "calls": [{ "args": { "token": "[redacted]" }, "output": "got [redacted:eyJh…NDU2]" }],
        "count": 2,
        "missing": null,
    });
    assert_eq!(value, expected);

    let mut deep = json!({ "token": "abc" });
    let mut text = r#"{"token":"abc"}"#.to_owned();
    for _ in 0..100 {
        deep = json!([deep]);
        text = format!("[{text}]");
    }
    redact_value(&mut deep);
    assert!(!deep.to_string().contains("abc") && !redact_string(&text).contains("abc"));
}

#[test]
fn a_registered_secret_is_masked_while_somebody_holds_it() {
    let first = register_secret("registered two words");
    let second = register_secret("registered two words");
    drop(first);
    assert_eq!(redact("a registered two words b"), "a [redacted] b");
    assert_eq!(chunks("a registered two words b", 3, &[]), "a [redacted] b");
    drop(second);
    assert_eq!(
        redact("a registered two words b"),
        "a registered two words b"
    );
    let known = Redactor::new(&["abcd".into(), "abcdef".into(), "abc".into()]);
    assert_eq!(known.text("abc abcd abcdef"), "abc [redacted] [redacted]");
}

#[test]
fn a_stream_keeps_ordinary_text_in_any_pieces() {
    let text = "Прочитал файл.\nconst value = 42; and https://example.com/path\n-----BEGIN CERTIFICATE-----\npublic\n-----END CERTIFICATE-----\n";
    for size in 1..80 {
        assert_eq!(chunks(text, size, &[]), text);
    }
    let long = "ж".repeat(50_000);
    assert_eq!(chunks(&long, 128, &[]), long);
}

#[test]
fn a_stream_masks_credentials_in_any_pieces() {
    let secrets = [
        "sk-abcdefghijklmnopqrstuvwxyz",
        "AKIAABCDEFGHIJKLMNOP",
        "ghp_abcdefghijklmnopqrstuvwxyz012345",
        "known secret with spaces",
        "opaque-value-1234",
        "some long value",
        "single-secret",
        "privatevalue",
    ];
    let text = format!(
        "{} {} {} {}\nAuthorization: Bearer {}\napi_key = \"{}\"\npassword='{}'\n-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\nfinished\n",
        secrets[0],
        secrets[1],
        secrets[2],
        secrets[3],
        secrets[4],
        secrets[5],
        secrets[6],
        secrets[7]
    );
    for size in 1..50 {
        let safe = chunks(&text, size, &["known", secrets[3]]);
        assert!(
            secrets.iter().all(|secret| !safe.contains(secret)),
            "{size}: {safe}"
        );
        assert!(
            safe.ends_with("[redacted:pem]\nfinished\n"),
            "{size}: {safe}"
        );
    }
}

#[test]
fn a_stream_needs_bounded_memory_for_long_secrets() {
    let long = "a".repeat(100_000);
    assert_eq!(
        chunks(&format!("Bearer {long} end"), 128, &[]),
        "Bearer [redacted] end"
    );
    assert_eq!(
        chunks(&format!("TOKEN=\"{long} rest\"\nend"), 128, &[]),
        "[redacted] [redacted]\nend"
    );
    let pem = format!("-----BEGIN PRIVATE KEY-----\n{long}\n-----END PRIVATE KEY-----\nend");
    assert_eq!(chunks(&pem, 128, &[]), "[redacted:pem]\nend");
    let header = format!(
        "-----BEGIN{}PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----\nend",
        " ".repeat(1000)
    );
    assert_eq!(chunks(&header, 128, &[]), "[redacted:pem]\nend");
}

#[test]
fn a_private_key_inside_quotes_neither_shows_nor_hides_what_follows() {
    let key = "\"-----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----\"\nafter\n";
    let line =
        "{\"tls\": \"-----BEGIN PRIVATE KEY-----\\nbody\\n-----END PRIVATE KEY-----\\n\"}\nafter\n";
    let code = "if text.contains(\"-----BEGIN PRIVATE KEY-----\") {\nafter\n";
    for size in 1..60 {
        assert_eq!(chunks(key, size, &[]), "\"[redacted:pem]\"\nafter\n");
        assert_eq!(
            chunks(line, size, &[]),
            "{\"tls\": \"[redacted:pem]\\n\"}\nafter\n"
        );
        assert_eq!(chunks(code, size, &[]), code);
    }
}

#[test]
fn a_used_secret_is_replaced_longest_form_first_and_a_code_only_as_a_word() {
    assert_eq!(hide_used_secrets("used-word"), "used-word");
    let forms = ["used-word".to_owned(), "used-word-long".to_owned()];
    hide_from_models(forms.to_vec(), "[[password:a.test]]", false);
    hide_from_models(
        vec!["730915".to_owned(), "used-word".to_owned()],
        "[[code:a.test]]",
        true,
    );
    // A secret that is a part of a placeholder does not break it.
    hide_from_models(vec!["a.test".to_owned()], "[[password:b.test]]", false);
    assert!(has_used_secrets());
    assert_eq!(
        hide_used_secrets("used-word-long xused-wordx 730915, 1730915 730915"),
        "[[password:a.test]] x[[password:a.test]]x [[code:a.test]], 1730915 [[code:a.test]]"
    );
}

#[test]
fn a_password_inside_an_address_is_masked_whatever_the_scheme() {
    let cases = [
        (
            "postgres://u:hunter2@host/db",
            "postgres://u:[redacted]@host/db",
        ),
        (
            "see redis://:hunter2@host:6379 and https://a:b@c@d.io/x?y=1",
            "see redis://:[redacted]@host:6379 and https://a:[redacted]@d.io/x?y=1",
        ),
    ];
    for (address, masked) in cases {
        assert_eq!(redact(address), masked);
        assert_eq!(redact(masked), masked);
        assert_eq!(chunks(address, 3, &[]), masked);
    }
    for harmless in [
        "http://localhost:3000/@vite/client",
        "ssh://git@github.com/o/r.git",
        "postgres://{user}:{password}@{host}/db",
        "amqp://guest:${PASS}@host",
    ] {
        assert_eq!(redact(harmless), harmless);
    }
}

#[test]
fn a_word_about_tokens_is_no_credential() {
    for text in [
        "Design tokens: colors, spacing and type",
        "max_tokens: 4000",
        "run it with --password-stdin and --token --yes",
    ] {
        assert_eq!(fl_base::redact::redact(text), text);
    }
    for text in [
        "PASSWORD_PROD=hunter22x",
        "mysql --password hunter22x -u root",
        "curl --cookie sid=hunter22x https://a.test",
    ] {
        let masked = fl_base::redact::redact(text);
        assert!(!masked.contains("hunter22x"), "{masked}");
    }
}

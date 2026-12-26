//! The person's data on its way to a model and back.

use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::redact::{has_used_secrets, hide_used_secrets};
use fl_base::strings::encode_uri_component;
use fl_base::{BoxFuture, Error, Result};
use fl_browser_vault::{
    Known, NamedLogin, PrivateData, PrivateSource, SecretKind, VAULT_LOCKED, remember_secret,
};
use fl_proto_services::browser::{BrowserPrivacy, Contact};
use serde_json::{Value, json};

struct Source(Mutex<Option<Known>>);

impl PrivateSource for Source {
    fn known(&self) -> BoxFuture<'static, Result<Known>> {
        let known = self.0.lock().unwrap().clone();
        Box::pin(async { known.ok_or_else(|| Error::new(VAULT_LOCKED, "locked")) })
    }
}

fn source() -> Arc<Source> {
    let login = |id: &str, username: &str, created_at| NamedLogin {
        id: id.to_owned(),
        sites: vec!["github.com".to_owned()],
        username: username.to_owned(),
        created_at,
    };
    let contact = json!({
        "id": "1", "label": "Home",
        "fields": {"given-name": "Marta", "address-level2": "Lviv", "tel": "+380 44 111 22 33"},
        "emails": ["marta@example.org"], "phones": ["+380 50 444 55 66"],
    });
    Arc::new(Source(Mutex::new(Some(Known {
        privacy: BrowserPrivacy::default(),
        contacts: vec![Contact::parse(contact).unwrap()],
        logins: vec![login("a", "octo-marta", 1), login("b", "work-marta", 2)],
    }))))
}

async fn hide(data: &PrivateData, text: &str, host: Option<&str>) -> String {
    match data.hide(text.into(), host).await.unwrap() {
        Value::String(text) => text,
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn values_are_hidden_by_the_settings_on_whole_words_and_filled_back() {
    let data = PrivateData::new(source());
    let page = json!({
        "text": "Hi OCTO-MARTA of Lviv, marta@example.org, Martabella, +380 44 111 22 33",
        "image": {"mediaType": "image/png", "data": "Lviv"},
    });
    // Emails stay visible by default; usernames and contacts do not.
    let expected = json!({
        "text": "Hi [[username:github.com]] of [[home.address-level2]], marta@example.org, \
                 Martabella, [[home.tel]]",
        "image": {"mediaType": "image/png", "data": "Lviv"},
    });
    assert_eq!(data.hide(page, None).await.unwrap(), expected);
    let value = json!({"value": "[[username:github.com:2]] [[email:1]] [[home.tel:2]] [[Wiki]]"});
    let filled = json!({"value": "work-marta marta@example.org +380 50 444 55 66 [[Wiki]]"});
    assert_eq!(data.fill(value, None).await.unwrap(), filled);
    let names = data.names().await.unwrap();
    assert!(names.iter().any(|name| name == "[[home.given-name]]"));
    assert!(!names.iter().any(|name| name.starts_with("[[username")));
    let refused = data
        .fill("[[password:github.com]]".into(), Some("evil.example"))
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "[[password:github.com]] is never typed by hand: call browser_login on github.com, which \
         fills it. This page is evil.example."
    );
    let missing = data
        .fill("[[username:nowhere.example]]".into(), None)
        .await
        .unwrap_err();
    assert!(
        missing
            .message
            .contains("There is no [[username:nowhere.example]].")
    );
    // Letters that change their length in lower case move nothing.
    assert_eq!(
        hide(&data, "\u{130}\u{130} Lviv \u{130}", None).await,
        "\u{130}\u{130} [[home.address-level2]] \u{130}"
    );
}

#[tokio::test]
async fn used_logins_keep_their_names_and_a_locked_vault_hides_what_it_last_knew() {
    let source = source();
    let data = PrivateData::new(source.clone());
    for number in 0..12 {
        data.used_login("fresh.example", &format!("person-{number}"));
        data.used_login("fresh.example", &format!("person-{number}"));
    }
    assert_eq!(
        hide(&data, "person-1", None).await,
        "[[username:fresh.example:2]]"
    );
    assert_eq!(
        hide(&data, "person-11", None).await,
        "[[username:fresh.example:12]]"
    );
    *source.0.lock().unwrap() = None;
    assert_eq!(hide(&data, "Lviv", None).await, "[[home.address-level2]]");
}

#[tokio::test]
async fn a_used_secret_leaves_no_text_in_any_form() {
    let secret = "p@ss \"w/rd\"&1";
    remember_secret("github.com", secret, SecretKind::Password);
    remember_secret("github.com", "481516", SecretKind::Code);
    assert!(has_used_secrets());
    let once = json!({"password": secret}).to_string();
    let mut texts = vec![
        secret.to_owned(),
        encode_uri_component(secret),
        "p=p%40ss+%22w%2Frd%22%261".to_owned(),
        json!(once).to_string(),
        once,
        STANDARD.encode(secret),
    ];
    texts.extend(
        ["a", "ab", "abc"]
            .map(|user| format!("Basic {}", STANDARD.encode(format!("{user}:{secret}")))),
    );
    for text in &texts {
        let hidden = hide_used_secrets(text);
        assert!(hidden.contains("[[password:github.com]]"), "{hidden}");
        assert!(
            !hidden.contains("w/rd") && !hidden.contains("w%2Frd"),
            "{hidden}"
        );
    }
    let code = hide_used_secrets("code 481516, order 14815162").into_owned();
    assert_eq!(code, "code [[code:github.com]], order 14815162");
}

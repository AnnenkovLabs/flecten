//! `fixtures/written.json` holds files that Flecten 0.2.12 wrote, with invented data.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::hash::sha256;
use fl_base::testing::temp_dir;
use fl_browser_vault::{History, Library, VisitQuery};
use fl_proto_services::browser::{LoginSecretKind, LoginUse, VaultState};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use serde_json::{Value, json};
use std::sync::Arc;

use crate::common::{library, put};

fn written() -> Value {
    serde_json::from_str(include_str!("fixtures/written.json")).unwrap()
}

fn text<'a>(written: &'a Value, name: &str) -> &'a str {
    written[name].as_str().unwrap()
}

async fn check(vault: &Library, written: &Value) {
    let (work, id) = (
        text(written, "workId").to_owned(),
        text(written, "loginId").to_owned(),
    );
    let state = vault.storage_state(None).await.unwrap();
    assert_eq!(state.cookies[0].value, "v \u{e9}\u{4e2d}\"\\");
    assert_eq!(
        (state.cookies[0].expires, state.cookies[1].expires),
        (-1.0, 4_102_444_800.5)
    );
    assert_eq!(state.origins[0].local_storage[0].value, "ada");
    assert_eq!(
        vault.storage_state(Some(work.clone())).await.unwrap(),
        state
    );
    assert_eq!(
        vault.profile_for("/project".to_owned()).await.unwrap(),
        work
    );
    assert!(vault.offered().await.unwrap());

    let items = vault.logins(String::new()).await.unwrap();
    assert_eq!((items.len(), items[1].profile.as_ref()), (2, Some(&work)));
    assert_eq!(
        (items[0].use_, items[0].passkeys, items[0].has_code),
        (LoginUse::Always, 1, true)
    );
    for (what, value) in [
        (LoginSecretKind::Password, "second-Passw0rd"),
        (LoginSecretKind::Previous, "first-Passw0rd"),
        (LoginSecretKind::Notes, "note"),
    ] {
        assert_eq!(vault.reveal(id.clone(), what).await.unwrap().value, value);
    }
    let contact = serde_json::to_value(vault.contacts().await.unwrap()).unwrap();
    let fields = json!({"tel": "+1 555 0100", "given-name": "Marta"});
    let expected = json!([{"id": "1", "label": "home", "fields": fields, "emails": ["m@example.org"], "phones": []}]);
    assert_eq!(contact, expected);
    let privacy =
        json!({"hideUsernames": true, "hideEmails": true, "hideContacts": false, "historyDays": 7});
    assert_eq!(
        serde_json::to_value(vault.privacy().await.unwrap()).unwrap(),
        privacy
    );

    let request = json!({"challenge": "bmV4dA"});
    let signed = vault
        .sign_passkey(request, "https://example.com".to_owned(), Some(id))
        .await
        .unwrap();
    let bytes = |value: &Value| URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap();
    let response = &signed["response"];
    let client = sha256(&bytes(&response["clientDataJSON"])).to_vec();
    let payload = [bytes(&response["authenticatorData"]), client].concat();
    let public = bytes(&written["publicKey"]);
    let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, &public[26..]);
    key.verify(&payload, &bytes(&response["signature"]))
        .unwrap();
}

#[tokio::test]
async fn a_vault_and_a_history_that_flecten_wrote_before_are_read() {
    let written = written();
    let dir = temp_dir();
    let vault = library(&dir);
    put(&dir.join("logins.json"), text(&written, "vault"));
    put(&dir.join(text(&written, "keyFile")), text(&written, "key"));
    check(&vault, &written).await;

    put(&dir.join("logins.json"), text(&written, "locked"));
    let vault = library(&dir);
    let VaultState {
        locked,
        lock_after_minutes,
        ..
    } = vault.state().unwrap();
    assert!(locked && lock_after_minutes == 10);
    vault.unlock("open sesame".to_owned()).await.unwrap();
    check(&vault, &written).await;

    put(&dir.join("history.jsonl"), text(&written, "history"));
    let days = || -> fl_base::BoxFuture<'static, _> { Box::pin(std::future::ready(Ok(36_500))) };
    let visits = History::new(&dir, Arc::new(days))
        .list(VisitQuery::default())
        .await
        .unwrap();
    let line = serde_json::to_string(&visits[0]).unwrap() + "\n";
    assert_eq!(line, text(&written, "history"));
}

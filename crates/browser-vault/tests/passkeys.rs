//! Passkeys, checked as a site checks them.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::hash::sha256;
use fl_base::testing::temp_dir;
use fl_browser_vault::{
    INVALID_STATE_ERROR, NOT_ALLOWED_ERROR, NOT_SUPPORTED_ERROR, SECURITY_ERROR,
};
use fl_proto_services::browser::ProfileDraft;
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use serde_json::{Value, json};

use crate::common::library;

const ORIGIN: &str = "https://login.example.com";

fn options(changes: Value) -> Value {
    let mut options = json!({
        "rp": {"id": "example.com", "name": "Example"},
        "user": {"id": "dXNlci0x", "name": "ada", "displayName": "Ada"},
        "challenge": "Y2hhbGxlbmdl",
        "pubKeyCredParams": [{"type": "public-key", "alg": -7}],
    });
    for (name, value) in changes.as_object().unwrap() {
        options[name] = value.clone();
    }
    options
}

fn bytes(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn a_site_can_verify_what_the_vault_signs() {
    let dir = temp_dir();
    let vault = library(&dir);
    let create =
        async |options, origin: &str| vault.create_passkey(options, origin.to_owned(), None).await;
    let sign =
        async |options, origin: &str| vault.sign_passkey(options, origin.to_owned(), None).await;
    let created = create(options(json!({})), ORIGIN).await.unwrap();
    let response = &created["response"];
    let client: Value = serde_json::from_slice(&bytes(&response["clientDataJSON"])).unwrap();
    let expected = json!({"type": "webauthn.create", "challenge": "Y2hhbGxlbmdl", "origin": ORIGIN,
        "crossOrigin": false});
    assert_eq!(client, expected);

    let data = bytes(&response["authenticatorData"]);
    assert_eq!(data[..32], sha256(b"example.com"));
    assert_eq!(data[32..37], [0x5d, 0, 0, 0, 0]);
    assert_eq!(data[53..55], [0, 32]);
    assert_eq!(data[55..87], bytes(&created["id"]));
    // kty 2, alg -7, crv 1, then both coordinates.
    let public = bytes(&response["publicKey"]);
    let (x, y) = public[27..].split_at(32);
    let head = [0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32];
    assert_eq!(data[87..], [&head[..], x, &[0x22, 0x58, 32], y].concat());
    let attestation = [
        b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58\xa4",
        &data[..],
    ]
    .concat();
    assert_eq!(bytes(&response["attestationObject"]), attestation);

    // Without a list any passkey of the site may answer.
    for request in [
        json!({"rpId": "example.com", "challenge": "bmV4dA"}),
        json!({"rpId": "example.com", "challenge": "bmV4dA", "allowCredentials": [{"id": created["id"]}]}),
    ] {
        let assertion = sign(request, ORIGIN).await.unwrap();
        let signed = &assertion["response"];
        let data = bytes(&signed["authenticatorData"]);
        assert_eq!(data[32], 0x1d);
        assert_eq!(signed["userHandle"], "dXNlci0x");
        let payload = [data, sha256(&bytes(&signed["clientDataJSON"])).to_vec()].concat();
        let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, &public[26..]);
        key.verify(&payload, &bytes(&signed["signature"])).unwrap();
    }

    let usable = vault
        .use_logins("example.com".to_owned(), None)
        .await
        .unwrap();
    let [key] = &usable[0].passkeys[..] else {
        panic!("one passkey")
    };
    assert_eq!((&*key.rp_id, &*key.user_name), ("example.com", "ada"));
    let again = options(json!({"excludeCredentials": [{"id": created["id"]}]}));
    assert_eq!(
        create(again, ORIGIN).await.unwrap_err().code,
        INVALID_STATE_ERROR
    );
    let other = json!({"challenge": "bmV4dA", "allowCredentials": [{"id": "b3RoZXI"}]});
    assert_eq!(
        sign(other, ORIGIN).await.unwrap_err().code,
        NOT_ALLOWED_ERROR
    );
    let rsa = options(json!({"pubKeyCredParams": [{"type": "public-key", "alg": -257}]}));
    assert_eq!(
        create(rsa, ORIGIN).await.unwrap_err().code,
        NOT_SUPPORTED_ERROR
    );
    for (rp_id, origin) in [
        ("example.com", "https://example.com.evil.net"),
        ("example.com", "http://example.com"),
        ("com", "https://example.com"),
        ("other.org", "https://example.com"),
        ("sub.example.com", "https://example.com"),
        ("127.0.0.1", "https://127.0.0.1"),
        ("[::1]", "https://[::1]"),
    ] {
        let refused = sign(json!({"rpId": rp_id, "challenge": "eA"}), origin)
            .await
            .unwrap_err();
        assert_eq!(refused.code, SECURITY_ERROR, "{rp_id} on {origin}");
    }
    create(
        options(json!({"rp": {"name": "Local"}})),
        "http://localhost:3000",
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn a_new_passkey_stays_in_the_profile_it_was_made_in() {
    let dir = temp_dir();
    let vault = library(&dir);
    let work = vault
        .save_profile(ProfileDraft {
            id: None,
            name: "Work".to_owned(),
        })
        .await
        .unwrap();
    for (user, profile) in [("d29yaw", Some(work.id.clone())), ("aG9tZQ", None)] {
        let user = json!({"id": user, "name": "ann", "displayName": "ann"});
        let options = options(json!({"rp": {"name": "Shop"}, "user": user}));
        vault
            .create_passkey(options, "https://shop.example".to_owned(), profile)
            .await
            .unwrap();
    }
    let made = vault.logins(String::new()).await.unwrap();
    let mut made: Vec<_> = made
        .into_iter()
        .map(|item| (item.profile, item.passkeys))
        .collect();
    made.sort();
    assert_eq!(made, [(None, 1), (Some(work.id), 1)]);
}

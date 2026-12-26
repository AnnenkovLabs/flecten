//! Passkeys kept in the vault: the authenticator side of WebAuthn, ES256 only.

mod options;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use fl_base::hash::{random_bytes, sha256};
use fl_base::time::now_ms;
use fl_base::{Code, Error, Result};
use fl_proto_services::browser::MAIN_PROFILE;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::{Value, json};
use url::Url;

use crate::cbor::Cbor;
use crate::data::{Passkey, VaultData};
use crate::items::new_item;
use crate::sites::host_of;

use options::{CreateOptions, GetOptions};

/// The code of an error is the name of the `DOMException` that the page gets.
pub const SECURITY_ERROR: Code = Code::new("SecurityError");
pub const NOT_SUPPORTED_ERROR: Code = Code::new("NotSupportedError");
pub const INVALID_STATE_ERROR: Code = Code::new("InvalidStateError");
pub const NOT_ALLOWED_ERROR: Code = Code::new("NotAllowedError");

const ES256: i64 = -7;
/// The person is present and verified; the key may be backed up and is.
const FLAGS: u8 = 0x01 | 0x04 | 0x08 | 0x10;
const HAS_CREDENTIAL: u8 = 0x40;
/// The DER header of a P-256 public key.
const SPKI_HEAD: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

/// A site may ask for its own host or a parent of it, never for another site.
fn relying_party(requested: Option<String>, origin: &str) -> Result<String> {
    let refused = || {
        Error::new(
            SECURITY_ERROR,
            "This page may not use a passkey of that site.",
        )
    };
    let url = Url::parse(origin).map_err(|_| refused())?;
    let Some(url::Host::Domain(host)) = url.host() else {
        return Err(refused());
    };
    let is_local = host == "localhost" || host.ends_with(".localhost");
    let rp_id = requested.unwrap_or_else(|| host.to_owned());
    // shortcut: "at least two labels" stands in for the public suffix list, so `co.uk` passes.
    let is_parent = host.ends_with(&format!(".{rp_id}")) && rp_id.contains('.');
    let is_allowed = url.origin().ascii_serialization() == origin
        && (url.scheme() == "https" || is_local)
        && (rp_id == host || is_parent);
    if is_allowed {
        Ok(rp_id)
    } else {
        Err(refused())
    }
}

fn client_data(kind: &str, challenge: &str, origin: &str) -> Vec<u8> {
    let data =
        json!({"type": kind, "challenge": challenge, "origin": origin, "crossOrigin": false});
    fl_base::json::stringify(&data).into_bytes()
}

/// Counter 0, as passkeys that sync between devices report.
fn authenticator_data(rp_id: &str, flags: u8) -> Vec<u8> {
    [&sha256(rp_id.as_bytes())[..], &[flags, 0, 0, 0, 0]].concat()
}

fn public_key_credential(id: &str, response: Value) -> Value {
    json!({
        "id": id, "rawId": id, "type": "public-key", "authenticatorAttachment": "platform",
        "response": response, "clientExtensionResults": {},
    })
}

/// The place of the login that a new passkey belongs to; made when there is none.
fn item_for(data: &mut VaultData, rp_id: &str, title: &str, user: &str, profile: &str) -> usize {
    let site = host_of(rp_id);
    let wanted = user.to_lowercase();
    let found = data.items.iter().position(|item| {
        item.sites.contains(&site)
            && item.username.to_lowercase() == wanted
            && item.profile.as_deref().is_none_or(|own| own == profile)
    });
    found.unwrap_or_else(|| {
        let title = if title.is_empty() {
            site.clone()
        } else {
            title.to_owned()
        };
        data.items
            .push(new_item(&title, vec![site], user, Some(profile)));
        data.items.len() - 1
    })
}

fn failed<E>(_: E) -> Error {
    Error::internal("The passkey could not be used.")
}

/// Makes a passkey and gives the answer for `navigator.credentials.create` in its JSON form.
pub(crate) fn create_passkey(
    data: &mut VaultData,
    options: Value,
    origin: &str,
    profile: Option<&str>,
) -> Result<Value> {
    let options = CreateOptions::read(options)?;
    let offered = &options.pub_key_cred_params;
    let rp_id = relying_party(options.rp.id, origin)?;
    if !offered.is_empty() && !offered.iter().any(|offer| offer.alg == ES256 as f64) {
        return Err(Error::new(
            NOT_SUPPORTED_ERROR,
            "Only ES256 passkeys can be made.",
        ));
    }
    let excluded = options.exclude_credentials.unwrap_or_default();
    let mut keys = data.items.iter().flat_map(|item| &item.passkeys);
    if keys
        .any(|key| key.rp_id == rp_id && excluded.iter().any(|other| other.id == key.credential_id))
    {
        return Err(Error::new(
            INVALID_STATE_ERROR,
            "A passkey for this account exists.",
        ));
    }

    let random = SystemRandom::new();
    let private =
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &random).map_err(failed)?;
    let pair = key_pair(private.as_ref())?;
    // 4, then 32 bytes for each coordinate.
    let point = pair.public_key().as_ref();
    let id: [u8; 32] = random_bytes();
    let credential_id = URL_SAFE_NO_PAD.encode(id);
    let user = options.user;
    let profile = profile.unwrap_or(MAIN_PROFILE);
    let at = item_for(data, &rp_id, &options.rp.name, &user.name, profile);
    // One passkey per account, as other authenticators keep it.
    for other in &mut data.items {
        other
            .passkeys
            .retain(|key| key.rp_id != rp_id || key.user_handle != user.id);
    }
    let item = &mut data.items[at];
    item.changed_at = now_ms();
    item.passkeys.push(Passkey {
        credential_id: credential_id.clone(),
        rp_id: rp_id.clone(),
        user_handle: user.id,
        user_name: user.name,
        private_key: STANDARD.encode(private.as_ref()),
        created_at: now_ms(),
    });

    let cose_key = Cbor::Map(vec![
        (Cbor::Number(1), Cbor::Number(2)),
        (Cbor::Number(3), Cbor::Number(ES256)),
        (Cbor::Number(-1), Cbor::Number(1)),
        (Cbor::Number(-2), Cbor::Bytes(point[1..33].to_vec())),
        (Cbor::Number(-3), Cbor::Bytes(point[33..].to_vec())),
    ]);
    let mut auth_data = authenticator_data(&rp_id, FLAGS | HAS_CREDENTIAL);
    auth_data.extend([0; 16]);
    auth_data.extend((id.len() as u16).to_be_bytes());
    auth_data.extend(id);
    auth_data.extend(cose_key.encode());
    let attestation = Cbor::Map(vec![
        (Cbor::Text("fmt"), Cbor::Text("none")),
        (Cbor::Text("attStmt"), Cbor::Map(Vec::new())),
        (Cbor::Text("authData"), Cbor::Bytes(auth_data.clone())),
    ]);
    let client = client_data("webauthn.create", &options.challenge, origin);
    Ok(public_key_credential(
        &credential_id,
        json!({
            "clientDataJSON": URL_SAFE_NO_PAD.encode(client),
            "attestationObject": URL_SAFE_NO_PAD.encode(attestation.encode()),
            "authenticatorData": URL_SAFE_NO_PAD.encode(auth_data),
            "publicKey": URL_SAFE_NO_PAD.encode([&SPKI_HEAD, point].concat()),
            "publicKeyAlgorithm": ES256,
            "transports": ["internal", "hybrid"],
        }),
    ))
}

fn key_pair(private: &[u8]) -> Result<EcdsaKeyPair> {
    EcdsaKeyPair::from_pkcs8(
        &ECDSA_P256_SHA256_ASN1_SIGNING,
        private,
        &SystemRandom::new(),
    )
    .map_err(failed)
}

/// Signs with a passkey and gives the answer for `navigator.credentials.get`. `item_id` narrows the
/// choice to one login; without it the one used last signs.
pub(crate) fn sign_passkey(
    data: &mut VaultData,
    options: Value,
    origin: &str,
    item_id: Option<&str>,
) -> Result<Value> {
    let options = GetOptions::read(options)?;
    let rp_id = relying_party(options.rp_id, origin)?;
    let allowed = options.allow_credentials.unwrap_or_default();
    let fits = |key: &&Passkey| {
        // An empty list asks for any passkey of the site, a "discoverable" one.
        let is_allowed =
            allowed.is_empty() || allowed.iter().any(|other| other.id == key.credential_id);
        key.rp_id == rp_id && is_allowed
    };
    let mut items: Vec<_> = data
        .items
        .iter_mut()
        .filter(|item| item_id.is_none_or(|id| item.id == id))
        .collect();
    items.sort_by_key(|item| std::cmp::Reverse(item.used_at.unwrap_or(0)));
    let found = items.into_iter().find_map(|item| {
        let key = item.passkeys.iter().find(fits)?.clone();
        item.used_at = Some(now_ms());
        Some(key)
    });
    let key =
        found.ok_or_else(|| Error::new(NOT_ALLOWED_ERROR, "No passkey is saved for this site."))?;
    let client = client_data("webauthn.get", &options.challenge, origin);
    let auth_data = authenticator_data(&rp_id, FLAGS);
    let pair = key_pair(&STANDARD.decode(&key.private_key).map_err(failed)?)?;
    let signed = [&auth_data[..], &sha256(&client)].concat();
    let signature = pair.sign(&SystemRandom::new(), &signed).map_err(failed)?;
    Ok(public_key_credential(
        &key.credential_id,
        json!({
            "clientDataJSON": URL_SAFE_NO_PAD.encode(client),
            "authenticatorData": URL_SAFE_NO_PAD.encode(auth_data),
            "signature": URL_SAFE_NO_PAD.encode(signature),
            "userHandle": key.user_handle,
        }),
    ))
}

//! Web Push: the VAPID keys, the encryption of RFC 8291 and the request to the push service.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use fl_base::redact::register_secret;
use fl_base::{Abort, Error, Result, abortable, hash, time};
use fl_proto_services::remote::{RemotePushPayload, RemotePushSubscription};
use ring::rand::SystemRandom;
use ring::{aead, agreement, hkdf, signature};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::http::client;

const TIMEOUT: Duration = Duration::from_secs(10);

/// The keys this computer signs its pushes with: the public point and the PKCS#8 PEM.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Vapid {
    pub public_key: String,
    pub private_key: String,
}

fn failed() -> Error {
    Error::internal("web push keys cannot be used")
}

fn decode(text: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(text.trim_end_matches('='))
        .map_err(|_| failed())
}

fn key_pair(der: &[u8]) -> Result<signature::EcdsaKeyPair> {
    let algorithm = &signature::ECDSA_P256_SHA256_FIXED_SIGNING;
    signature::EcdsaKeyPair::from_pkcs8(algorithm, der, &SystemRandom::new()).map_err(|_| failed())
}

pub(crate) fn generate_vapid() -> Result<Vapid> {
    use ring::signature::KeyPair;
    let algorithm = &signature::ECDSA_P256_SHA256_FIXED_SIGNING;
    let der = signature::EcdsaKeyPair::generate_pkcs8(algorithm, &SystemRandom::new())
        .map_err(|_| failed())?;
    let public = key_pair(der.as_ref())?.public_key().as_ref().to_vec();
    let body = STANDARD.encode(der.as_ref());
    let lines: Vec<&str> = (0..body.len())
        .step_by(64)
        .map(|at| &body[at..body.len().min(at + 64)])
        .collect();
    let lines = lines.join("\n");
    Ok(Vapid {
        public_key: URL_SAFE_NO_PAD.encode(public),
        private_key: format!("-----BEGIN PRIVATE KEY-----\n{lines}\n-----END PRIVATE KEY-----\n"),
    })
}

fn pem_body(pem: &str) -> Result<Vec<u8>> {
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .map(str::trim)
        .collect();
    STANDARD.decode(body).map_err(|_| failed())
}

struct Length(usize);

impl hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

fn derive(secret: &[u8], salt: &[u8], info: &[u8], length: usize) -> Result<Vec<u8>> {
    let mut out = vec![0; length];
    hkdf::Salt::new(hkdf::HKDF_SHA256, salt)
        .extract(secret)
        .expand(&[info], Length(length))
        .and_then(|okm| okm.fill(&mut out))
        .map_err(|_| failed())?;
    Ok(out)
}

/// The `aes128gcm` body of one record, from the shared secret of the two key pairs.
pub(crate) fn seal(
    plaintext: &[u8],
    shared: &[u8],
    client: &[u8],
    sender: &[u8],
    auth: &[u8],
    salt: &[u8; 16],
) -> Result<Vec<u8>> {
    let info = [b"WebPush: info\0".as_slice(), client, sender].concat();
    let ikm = derive(shared, auth, &info, 32)?;
    let key = derive(&ikm, salt, b"Content-Encoding: aes128gcm\0", 16)?;
    let nonce = derive(&ikm, salt, b"Content-Encoding: nonce\0", 12)?;
    let key = aead::UnboundKey::new(&aead::AES_128_GCM, &key).map_err(|_| failed())?;
    let nonce = aead::Nonce::try_assume_unique_for_key(&nonce).map_err(|_| failed())?;
    let mut record = [plaintext, &[2]].concat();
    aead::LessSafeKey::new(key)
        .seal_in_place_append_tag(nonce, aead::Aad::empty(), &mut record)
        .map_err(|_| failed())?;
    let length = u8::try_from(sender.len()).map_err(|_| failed())?;
    Ok([
        salt.as_slice(),
        &4096u32.to_be_bytes(),
        &[length],
        sender,
        &record,
    ]
    .concat())
}

fn encrypt(plaintext: &[u8], subscription: &RemotePushSubscription) -> Result<Vec<u8>> {
    let rng = SystemRandom::new();
    let client = decode(&subscription.keys.p256dh)?;
    let auth = decode(&subscription.keys.auth)?;
    let private = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
        .map_err(|_| failed())?;
    let public = private.compute_public_key().map_err(|_| failed())?;
    let peer = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &client);
    let salt = hash::random_bytes::<16>();
    agreement::agree_ephemeral(private, &peer, |shared| {
        seal(plaintext, shared, &client, public.as_ref(), &auth, &salt)
    })
    .map_err(|_| failed())?
}

fn jwt(endpoint: &str, vapid: &Vapid) -> Result<String> {
    let audience = url::Url::parse(endpoint)
        .map_err(|_| failed())?
        .origin()
        .ascii_serialization();
    let part = |value: serde_json::Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let data = format!(
        "{}.{}",
        part(json!({ "typ": "JWT", "alg": "ES256" })),
        part(json!({
            "aud": audience,
            "exp": time::now_ms() / 1000 + 43_200,
            "sub": "mailto:noreply@flecten.dev",
        }))
    );
    let signature = key_pair(&pem_body(&vapid.private_key)?)?
        .sign(&SystemRandom::new(), data.as_bytes())
        .map_err(|_| failed())?;
    Ok(format!(
        "{data}.{}",
        URL_SAFE_NO_PAD.encode(signature.as_ref())
    ))
}

/// Sends one notification and gives the status of the push service.
pub(crate) async fn send_push(
    subscription: &RemotePushSubscription,
    payload: &RemotePushPayload,
    vapid: &Vapid,
    signal: &Abort,
) -> Result<u16> {
    let token = jwt(&subscription.endpoint, vapid)?;
    let _masked = register_secret(&token);
    let text = serde_json::to_string(payload).map_err(|_| failed())?;
    let request = client()?
        .post(&subscription.endpoint)
        .header(
            "authorization",
            format!("vapid t={token}, k={}", vapid.public_key),
        )
        .header("content-type", "application/octet-stream")
        .header("content-encoding", "aes128gcm")
        .header("ttl", "86400")
        .header("urgency", "high")
        .body(encrypt(text.as_bytes(), subscription)?);
    let send = async move {
        request
            .send()
            .await
            .map(|response| response.status().as_u16())
            .map_err(|_| Error::internal("the push service cannot be reached"))
    };
    abortable(Box::pin(send), &signal.with_timeout(TIMEOUT)).await
}

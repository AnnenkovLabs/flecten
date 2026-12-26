//! The encrypted envelope of the vault file.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::hash::random_bytes;
use fl_base::{Error, Result};
use fl_proto_services::browser::VaultKey;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};

pub(crate) type Key = [u8; 32];

const VERSION: u32 = 2;
/// Bytes of the tag after the encrypted text.
const TAG: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Sealed {
    nonce: String,
    data: String,
    tag: String,
}

/// The key of the vault, wrapped with the person's password.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Wrap {
    salt: String,
    #[serde(flatten)]
    sealed: Sealed,
}

/// What stands in the clear before the encrypted data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Header {
    /// Where the key is.
    pub key: VaultKey,
    pub key_id: String,
    pub lock_after_minutes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<Wrap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Envelope {
    version: u32,
    #[serde(flatten)]
    pub header: Header,
    #[serde(flatten)]
    sealed: Sealed,
}

impl Envelope {
    pub fn is_valid(&self) -> bool {
        self.version == VERSION && self.header.lock_after_minutes <= 1_440
    }
}

fn cipher(key: &Key) -> Result<LessSafeKey> {
    let key =
        UnboundKey::new(&AES_256_GCM, key).map_err(|_| Error::internal("The key does not fit."))?;
    Ok(LessSafeKey::new(key))
}

fn encrypt(key: &Key, plain: &[u8], bound: &str) -> Result<Sealed> {
    let nonce: [u8; 12] = random_bytes();
    let mut data = plain.to_vec();
    let tag = cipher(key)?
        .seal_in_place_separate_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(bound),
            &mut data,
        )
        .map_err(|_| Error::internal("The saved logins could not be encrypted."))?;
    Ok(Sealed {
        nonce: STANDARD.encode(nonce),
        data: STANDARD.encode(data),
        tag: STANDARD.encode(tag),
    })
}

/// Nothing when the key is wrong or anything was changed.
fn decrypt(key: &Key, sealed: &Sealed, bound: &str) -> Option<Vec<u8>> {
    let nonce = Nonce::try_assume_unique_for_key(&STANDARD.decode(&sealed.nonce).ok()?).ok()?;
    let mut data = STANDARD.decode(&sealed.data).ok()?;
    let tag = STANDARD
        .decode(&sealed.tag)
        .ok()
        .filter(|tag| tag.len() == TAG)?;
    data.extend(tag);
    let length = cipher(key)
        .ok()?
        .open_in_place(nonce, Aad::from(bound), &mut data)
        .ok()?
        .len();
    data.truncate(length);
    Some(data)
}

/// The header travels in the clear, so it is authenticated together with the data.
fn bound(header: &Header) -> String {
    serde_json::json!([header.key, header.key_id, header.lock_after_minutes]).to_string()
}

pub(crate) fn seal(header: Header, key: &Key, plain: &str) -> Result<Envelope> {
    let sealed = encrypt(key, plain.as_bytes(), &bound(&header))?;
    Ok(Envelope {
        version: VERSION,
        header,
        sealed,
    })
}

pub(crate) fn unseal(envelope: &Envelope, key: &Key) -> Option<String> {
    decrypt(key, &envelope.sealed, &bound(&envelope.header)).map(fl_base::strings::lossy)
}

/// Slow on purpose: a guess costs as much as the right password.
fn stretch(password: &str, salt: &[u8]) -> Result<Key> {
    let mut key = [0; 32];
    let params =
        scrypt::Params::new(17, 8, 1).map_err(|error| Error::internal(error.to_string()))?;
    scrypt::scrypt(password.as_bytes(), salt, &params, &mut key)
        .map_err(|error| Error::internal(error.to_string()))?;
    Ok(key)
}

pub(crate) fn wrap_key(key: &Key, password: &str) -> Result<Wrap> {
    let salt: [u8; 16] = random_bytes();
    let sealed = encrypt(&stretch(password, &salt)?, key, "wrap")?;
    Ok(Wrap {
        salt: STANDARD.encode(salt),
        sealed,
    })
}

/// Nothing for a wrong password.
pub(crate) fn unwrap_key(wrap: &Wrap, password: &str) -> Result<Option<Key>> {
    let Ok(salt) = STANDARD.decode(&wrap.salt) else {
        return Ok(None);
    };
    let plain = decrypt(&stretch(password, &salt)?, &wrap.sealed, "wrap");
    Ok(plain.and_then(|plain| plain.try_into().ok()))
}

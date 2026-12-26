//! The encryption of Firefox (NSS): DER structures around AES-256 or the older triple DES.

use std::num::NonZeroU32;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::{digest, hmac, pbkdf2};

use crate::crypto::{aes256_cbc, triple_des_cbc};

const PBES2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d];
const SHA1_TRIPLE_DES: &[u8] = &[
    0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x05, 0x01, 0x03,
];
const TRIPLE_DES: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x03, 0x07];
const AES_256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2a];

const MAX_ROUNDS: u64 = 10_000_000;

#[derive(Clone, Copy)]
struct Der<'a> {
    /// Contents of the element.
    body: &'a [u8],
    /// The element with its tag and length.
    raw: &'a [u8],
}

fn number(bytes: &[u8]) -> Option<u64> {
    let fold = |value: u64, byte: &u8| (value << 8) | u64::from(*byte);
    (bytes.len() <= 6).then(|| bytes.iter().fold(0, fold))
}

fn elements(mut data: &[u8]) -> Option<Vec<Der<'_>>> {
    let mut found = Vec::new();
    while !data.is_empty() {
        let mut length = usize::from(*data.get(1)?);
        let mut start = 2;
        if length > 127 {
            let size = length - 128;
            length = usize::try_from(number(data.get(start..start + size)?)?).ok()?;
            start += size;
        }
        let end = start.checked_add(length)?;
        found.push(Der {
            body: data.get(start..end)?,
            raw: &data[..end],
        });
        data = &data[end..];
    }
    Some(found)
}

/// The first elements inside one element.
fn parts<const N: usize>(element: Der<'_>) -> Option<[Der<'_>; N]> {
    elements(element.body)?.get(..N)?.try_into().ok()
}

fn sha1(chunks: &[&[u8]]) -> digest::Digest {
    digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &chunks.concat())
}

/// Opens a password-protected value of `key4.db`.
pub(super) fn open_protected(blob: &[u8], global_salt: &[u8], password: &str) -> Option<Vec<u8>> {
    let [outer, data] = parts(*elements(blob)?.first()?)?;
    let [algorithm, params] = parts(outer)?;
    let secret = sha1(&[global_salt, password.as_bytes()]);

    if algorithm.body == PBES2 {
        let [kdf, scheme] = parts(params)?;
        let [_, settings] = parts(kdf)?;
        let [salt, rounds] = parts(settings)?;
        let rounds = number(rounds.body).filter(|rounds| *rounds <= MAX_ROUNDS)?;
        let rounds = NonZeroU32::new(u32::try_from(rounds).ok()?)?;
        let [_, iv] = parts(scheme)?;
        // NSS stores 14 bytes and uses them with their DER header as the 16-byte IV.
        let vector = if iv.body.len() == 14 { iv.raw } else { iv.body };
        let mut key = [0; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            rounds,
            salt.body,
            secret.as_ref(),
            &mut key,
        );
        return aes256_cbc(&key, vector, data.body);
    }

    if algorithm.body == SHA1_TRIPLE_DES {
        let [salt] = parts(params)?;
        let salt = salt.body;
        let mut padded = salt.to_vec();
        padded.resize(20, 0);
        let chained = sha1(&[secret.as_ref(), salt]);
        let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, chained.as_ref());
        let mac = |chunks: &[&[u8]]| hmac::sign(&key, &chunks.concat());
        let stream = [
            mac(&[&padded, salt]).as_ref(),
            mac(&[mac(&[&padded]).as_ref(), salt]).as_ref(),
        ]
        .concat();
        return triple_des_cbc(&stream[..24], &stream[stream.len() - 8..], data.body);
    }
    None
}

/// Opens one username or password of `logins.json` with every master key that fits.
pub(super) fn open_field(value: &str, keys: &[Vec<u8>]) -> Option<Vec<Vec<u8>>> {
    let value = STANDARD.decode(value).ok()?;
    let [_, algorithm, data] = parts(*elements(&value)?.first()?)?;
    let [oid, iv] = parts(algorithm)?;
    let open = |key: &Vec<u8>| match oid.body {
        AES_256 => aes256_cbc(key.get(..32)?, iv.body, data.body),
        TRIPLE_DES => triple_des_cbc(key.get(..24)?, iv.body, data.body),
        _ => None,
    };
    Some(keys.iter().filter_map(open).collect())
}

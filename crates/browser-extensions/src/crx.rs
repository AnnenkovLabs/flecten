//! A Chrome extension package (CRX3): a signed header in front of a zip.

use fl_base::{Error, Result, hash};
use ring::signature::{
    ECDSA_P256_SHA256_ASN1, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey, VerificationAlgorithm,
};

use crate::zip::{bytes, u32_at};

const SIGNED: &[u8] = b"CRX3 SignedData\0";

pub struct Crx<'a> {
    pub id: String,
    /// The developer's key (DER), which makes the unpacked copy keep the same id.
    pub public_key: &'a [u8],
    pub zip: &'a [u8],
}

fn varint(message: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..63).step_by(7) {
        let byte = *message.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

/// The length-delimited fields of a protobuf message; other kinds are skipped.
fn fields(message: &[u8]) -> Result<Vec<(u64, &[u8])>> {
    let damaged = || Error::invalid("The extension's header is damaged.");
    let mut found = Vec::new();
    let mut at = 0;
    while at < message.len() {
        let tag = varint(message, &mut at).ok_or_else(damaged)?;
        match tag % 8 {
            2 => {
                let length = varint(message, &mut at).ok_or_else(damaged)?;
                let length = usize::try_from(length).map_err(|_| damaged())?;
                found.push((tag / 8, bytes(message, at, length).ok_or_else(damaged)?));
                at += length;
            }
            0 => drop(varint(message, &mut at).ok_or_else(damaged)?),
            1 => at += 8,
            5 => at += 4,
            _ => return Err(damaged()),
        }
    }
    Ok(found)
}

fn field<'a>(list: &[(u64, &'a [u8])], number: u64) -> Option<&'a [u8]> {
    list.iter().find(|item| item.0 == number).map(|item| item.1)
}

/// One DER element with the given tag: its content and what follows it.
fn der(input: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (&first, rest) = input.split_first()?;
    let (&short, mut rest) = rest.split_first()?;
    if first != tag {
        return None;
    }
    let mut length = usize::from(short);
    if short >= 128 {
        let digits = usize::from(short & 127);
        if digits > 3 {
            return None;
        }
        length = rest
            .get(..digits)?
            .iter()
            .fold(0, |sum, &byte| sum << 8 | usize::from(byte));
        rest = rest.get(digits..)?;
    }
    Some((rest.get(..length)?, rest.get(length..)?))
}

/// The key inside a SubjectPublicKeyInfo, in the form `ring` reads.
fn subject_key(spki: &[u8]) -> Option<&[u8]> {
    let (body, _) = der(spki, 0x30)?;
    let (_, after_algorithm) = der(body, 0x30)?;
    let (bits, _) = der(after_algorithm, 0x03)?;
    bits.split_first().map(|(_, key)| key)
}

/// Chrome writes an id as the hex digits of 16 bytes, with `a` to `p` for `0` to `f`.
pub fn chrome_id(raw: &[u8]) -> String {
    raw.iter()
        .take(16)
        .flat_map(|byte| [byte >> 4, byte & 15])
        .map(|digit| char::from(b'a' + digit))
        .collect()
}

/// Reads the package and proves that the key its id comes from signed exactly these bytes.
pub fn read_crx(file: &[u8]) -> Result<Crx<'_>> {
    let other = || Error::invalid("This is not a CRX3 extension package.");
    if file.get(..4) != Some(b"Cr24") || u32_at(file, 4) != Some(3) {
        return Err(other());
    }
    let length = u32_at(file, 8).ok_or_else(other)? as usize;
    let header = fields(bytes(file, 12, length).ok_or_else(other)?)?;
    let zip = &file[12 + length..];
    let no_id = || Error::invalid("The extension's package names no id.");
    let signed = field(&header, 10_000).ok_or_else(no_id)?;
    let crx_id = field(&fields(signed)?, 1)
        .filter(|id| id.len() == 16)
        .ok_or_else(no_id)?;
    let mut message = SIGNED.to_vec();
    message.extend_from_slice(&(signed.len() as u32).to_le_bytes());
    message.extend_from_slice(signed);
    message.extend_from_slice(zip);
    // 2 is an RSA proof, 3 an ECDSA one; both are SHA-256.
    for &(number, proof) in &header {
        let algorithm: &'static dyn VerificationAlgorithm = match number {
            2 => &RSA_PKCS1_2048_8192_SHA256,
            3 => &ECDSA_P256_SHA256_ASN1,
            _ => continue,
        };
        let parts = fields(proof)?;
        let (Some(key), Some(signature)) = (field(&parts, 1), field(&parts, 2)) else {
            continue;
        };
        if hash::sha256(key)[..16] != *crx_id {
            continue;
        }
        let bad = || Error::invalid("The extension's signature does not match its contents.");
        let subject = subject_key(key).ok_or_else(bad)?;
        UnparsedPublicKey::new(algorithm, subject)
            .verify(&message, signature)
            .map_err(|_| bad())?;
        return Ok(Crx {
            id: chrome_id(crx_id),
            public_key: key,
            zip,
        });
    }
    Err(Error::invalid(
        "The package is not signed by the key its id comes from.",
    ))
}

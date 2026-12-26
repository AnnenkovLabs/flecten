//! The App's own token and the signature of its webhooks.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use fl_base::{Error, Result};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use ring::{hmac, signature};

/// Name of the App's private key in the profile secrets.
pub const KEY: &str = "lines.github.privateKey";
/// Name of the App's webhook secret in the profile secrets.
pub const HOOK: &str = "lines.github.webhookSecret";

fn key_pair(pem: &str) -> Result<RsaKeyPair> {
    let bad = || Error::invalid("The private key of the GitHub App cannot be read.");
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .flat_map(|line| line.trim().chars())
        .collect();
    let der = STANDARD.decode(body).map_err(|_| bad())?;
    // GitHub issues PKCS#1 keys.
    let pair = match pem.contains("BEGIN RSA PRIVATE KEY") {
        true => signature::RsaKeyPair::from_der(&der),
        false => signature::RsaKeyPair::from_pkcs8(&der),
    };
    pair.map_err(|_| bad())
}

/// The App's own token at `now` (epoch ms): RS256, valid 9 minutes, `iat` 30 s back for clock drift.
pub fn app_jwt(app_id: i64, pem: &str, now: i64) -> Result<String> {
    let pair = key_pair(pem)?;
    let iat = now.div_euclid(1000) - 30;
    let head = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
    let claims = format!(r#"{{"iat":{iat},"exp":{},"iss":"{app_id}"}}"#, iat + 540);
    let message = format!("{head}.{}", URL_SAFE_NO_PAD.encode(claims));
    let mut signed = vec![0; pair.public().modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message.as_bytes(),
        &mut signed,
    )
    .map_err(|_| Error::internal("Could not sign the token of the GitHub App."))?;
    Ok(format!("{message}.{}", URL_SAFE_NO_PAD.encode(signed)))
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let nibble = |b: u8| (b as char).to_digit(16);
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|[high, low]| Some((nibble(*high)? * 16 + nibble(*low)?) as u8))
        .collect()
}

/// `X-Hub-Signature-256` is `sha256=<hex>` of the raw body; checked before anything is parsed.
pub fn valid_signature(secret: &str, raw: &[u8], header: Option<&str>) -> bool {
    let Some(given) = header.and_then(|header| header.strip_prefix("sha256=")) else {
        return false;
    };
    let Some(given) = unhex(given) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    !secret.is_empty() && hmac::verify(&key, raw, &given).is_ok()
}

//! One-time codes by RFC 6238.

use fl_base::strings::trim;
use fl_base::{Error, Result};
use fl_proto_services::browser::LoginSecret;
use ring::hmac;
use serde::{Deserialize, Serialize};
use url::Url;

const BASE32: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Algorithm {
    SHA1,
    SHA256,
    SHA512,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Totp {
    pub secret: String,
    pub algorithm: Algorithm,
    pub digits: u32,
    /// Seconds.
    pub period: u32,
}

fn invalid() -> Error {
    Error::invalid(
        "That is not a one-time code key: paste the otpauth:// address or the key shown.",
    )
}

fn base32(text: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut bits = 0;
    let mut value = 0;
    for char in text.chars() {
        let digit = BASE32.find(char).ok_or_else(invalid)?;
        value = ((value << 5) | digit) & 0xfff;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((value >> bits) & 255) as u8);
        }
    }
    if bytes.is_empty() {
        Err(invalid())
    } else {
        Ok(bytes)
    }
}

/// Reads an `otpauth://` address or the plain key. Sites show the key in groups and in either case.
pub(crate) fn parse_totp(text: &str) -> Result<Totp> {
    let input = trim(text);
    let mut params = vec![("secret".to_owned(), input.to_owned())];
    if input.to_lowercase().starts_with("otpauth:") {
        let url = Url::parse(input).map_err(|_| invalid())?;
        // Counter-based codes need a counter that only the site and one device can share.
        if !url
            .host_str()
            .is_some_and(|host| host.eq_ignore_ascii_case("totp"))
        {
            return Err(invalid());
        }
        params = url.query_pairs().into_owned().collect();
    }
    let param = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let number = |name, default| {
        param(name).map_or(Ok(default), |value| {
            trim(value).parse::<u32>().map_err(|_| invalid())
        })
    };
    let algorithm = match param("algorithm").unwrap_or("SHA1").to_uppercase().as_str() {
        "SHA1" => Algorithm::SHA1,
        "SHA256" => Algorithm::SHA256,
        "SHA512" => Algorithm::SHA512,
        _ => return Err(invalid()),
    };
    let secret = param("secret")
        .unwrap_or_default()
        .to_uppercase()
        .replace([' ', '-', '='], "");
    base32(&secret)?;
    let totp = Totp {
        secret,
        algorithm,
        digits: number("digits", 6)?,
        period: number("period", 30)?,
    };
    if !(6..=8).contains(&totp.digits) || totp.period == 0 {
        return Err(invalid());
    }
    Ok(totp)
}

/// The code of the moment `at`, in epoch milliseconds.
pub(crate) fn totp_code(totp: &Totp, at: i64) -> Result<LoginSecret> {
    let algorithm = match totp.algorithm {
        Algorithm::SHA1 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        Algorithm::SHA256 => hmac::HMAC_SHA256,
        Algorithm::SHA512 => hmac::HMAC_SHA512,
    };
    let length = i64::from(totp.period.max(1)) * 1000;
    let step = at / length;
    let key = hmac::Key::new(algorithm, &base32(&totp.secret)?);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let mac = tag.as_ref();
    let offset = usize::from(mac[mac.len() - 1] & 15);
    let word = [
        mac[offset],
        mac[offset + 1],
        mac[offset + 2],
        mac[offset + 3],
    ];
    let number = (u32::from_be_bytes(word) & 0x7fff_ffff) % 10u32.pow(totp.digits.min(8));
    Ok(LoginSecret {
        value: format!("{number:0width$}", width = totp.digits as usize),
        until: Some((step + 1) * length),
        period: Some(totp.period),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_vectors_of_rfc_6238() {
        // "1234567890" repeated to 20, 32 and 64 bytes, in base32.
        let ten = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let vectors = [
            (
                "SHA1",
                ten.to_owned(),
                "94287082 07081804 14050471 89005924 69279037 65353130",
            ),
            (
                "SHA256",
                format!("{ten}GEZDGNBVGY3TQOJQGEZA"),
                "46119246 68084774 67062674 91819424 90698825 77737706",
            ),
            (
                "SHA512",
                format!("{ten}{ten}{ten}GEZDGNA"),
                "90693936 25091201 99943326 93441116 38618901 47863826",
            ),
        ];
        for (algorithm, secret, codes) in vectors {
            let address =
                format!("otpauth://totp/x?secret={secret}&algorithm={algorithm}&digits=8");
            let totp = parse_totp(&address).unwrap();
            let times = [
                59,
                1_111_111_109,
                1_111_111_111,
                1_234_567_890,
                2_000_000_000,
                20_000_000_000_i64,
            ];
            let found = times.map(|time| totp_code(&totp, time * 1000).unwrap().value);
            assert_eq!(found.join(" "), codes, "{algorithm}");
        }
        let plain = parse_totp("gezd gnbv gy3t qojq").unwrap();
        let secret = "GEZDGNBVGY3TQOJQ".to_owned();
        assert_eq!(
            plain,
            Totp {
                secret,
                algorithm: Algorithm::SHA1,
                digits: 6,
                period: 30
            }
        );
        assert_eq!(totp_code(&plain, 59_000).unwrap().until, Some(60_000));
        for bad in ["not a key!", "otpauth://hotp/x?secret=GEZDGNBV", ""] {
            assert!(
                parse_totp(bad)
                    .unwrap_err()
                    .message
                    .contains("one-time code key")
            );
        }
    }
}

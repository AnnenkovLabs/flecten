//! The keys of Chromium browsers.

use std::num::NonZeroU32;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Abort, Result};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2;

use super::Keys;
use super::sources::{Profile, local_state};
use crate::crypto::aes128_cbc;
use crate::host::{Dpapi, HelperCall, Host, System};

/// A keychain prompt waits for the person.
const PROMPT: Duration = Duration::from_secs(120);

fn derive(password: &str, rounds: u32) -> Vec<u8> {
    let rounds = NonZeroU32::new(rounds).unwrap_or(NonZeroU32::MIN);
    let mut key = vec![0; 16];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA1,
        rounds,
        b"saltysalt",
        password.as_bytes(),
        &mut key,
    );
    key
}

async fn secret(
    host: &Host,
    abort: &Abort,
    program: &'static str,
    args: &[&str],
) -> Result<Option<String>> {
    let args = args.iter().map(|arg| (*arg).to_owned()).collect();
    let call = HelperCall {
        program,
        args,
        input: None,
        timeout: PROMPT,
    };
    let output = (host.run)(call, abort.clone()).await?;
    let line = output.map(|output| {
        output
            .strip_suffix('\n')
            .map(str::to_owned)
            .unwrap_or(output)
    });
    Ok(line.filter(|line| !line.is_empty()))
}

/// The keys this browser may have used.
pub(super) async fn system_keys(profile: &Profile, host: &Host, abort: &Abort) -> Result<Keys> {
    let (application, name) = profile.browser.secret.unwrap_or(("chromium", "Chromium"));
    match host.system {
        System::Linux => {
            let args = ["lookup", "application", application];
            let mut found = secret(host, abort, "secret-tool", &args).await?;
            if found.is_none() {
                // KWallet names the entry after the same keyring owner: Edge and Opera use Chromium's.
                let owner = application[..1].to_uppercase() + &application[1..];
                let (entry, folder) = (format!("{owner} Safe Storage"), format!("{owner} Keys"));
                // shortcut: only the wallet with the default name is asked; read it over D-Bus if renamed.
                let args = ["--read-password", &entry, "--folder", &folder, "kdewallet"];
                found = secret(host, abort, "kwallet-query", &args).await?;
            }
            // Chromium writes under an empty password when the keyring failed it.
            let found = found.map(|secret| derive(&secret, 1));
            Ok(found.into_iter().chain([derive("", 1)]).collect())
        }
        System::MacOs => {
            let args = [
                "find-generic-password",
                "-w",
                "-s",
                &format!("{name} Safe Storage"),
            ];
            let found = secret(host, abort, "security", &args).await?;
            Ok(found
                .map(|secret| derive(&secret, 1003))
                .into_iter()
                .collect())
        }
        System::Windows => {
            let state = local_state(&profile.root);
            let wrapped = state["os_crypt"]["encrypted_key"]
                .as_str()
                .unwrap_or_default();
            let wrapped = STANDARD.decode(wrapped).unwrap_or_default();
            // The stored key starts with the five letters `DPAPI`.
            let Some(wrapped) = wrapped.get(5..).filter(|wrapped| !wrapped.is_empty()) else {
                return Ok(Keys::new());
            };
            Ok(host
                .dpapi(Dpapi::Unprotect, wrapped, abort)
                .await?
                .into_iter()
                .collect())
        }
    }
}

fn gcm(key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let (nonce, sealed) = data.split_at_checked(12)?;
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?);
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let mut data = sealed.to_vec();
    let length = key
        .open_in_place(nonce, Aad::empty(), &mut data)
        .ok()?
        .len();
    data.truncate(length);
    Some(data)
}

/// How one stored value is encrypted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scheme {
    /// A key that every Linux browser has.
    Fixed,
    /// A key of the system.
    System,
    /// Such as `v20`, which is bound to Chrome itself and stays unread on purpose.
    Unknown,
}

pub(super) fn scheme(value: &[u8], system: System) -> Scheme {
    match (value.get(..3), system) {
        (Some(b"v10"), System::Linux) => Scheme::Fixed,
        (Some(b"v11"), System::Linux) => Scheme::System,
        (Some(b"v10"), System::MacOs | System::Windows) => Scheme::System,
        _ => Scheme::Unknown,
    }
}

/// Tries the keys; `accept` says whether a plain text makes sense.
pub(super) fn decrypt(
    value: &[u8],
    system: System,
    keys: &[Vec<u8>],
    accept: &dyn Fn(Vec<u8>) -> Option<String>,
) -> Option<String> {
    let data = value.get(3..)?;
    let open = |key: &Vec<u8>| {
        let plain = match system {
            System::Windows => gcm(key, data),
            System::Linux | System::MacOs => aes128_cbc(key, &[b' '; 16], data),
        };
        plain.and_then(accept)
    };
    match scheme(value, system) {
        Scheme::Fixed => open(&derive("peanuts", 1)),
        Scheme::System => keys.iter().find_map(open),
        Scheme::Unknown => None,
    }
}

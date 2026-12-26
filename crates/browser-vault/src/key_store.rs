//! Where the key of the vault file rests when no password of the person wraps it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::fs::write_atomic;
use fl_base::{Abort, Result};
use fl_proto_services::browser::VaultKey;

use crate::host::{Dpapi, HelperCall, Host, System};
use crate::seal::Key;

const SERVICE: &str = "flecten-browser";
/// Unlocking a keyring may wait for the person.
const PROMPT: Duration = Duration::from_secs(60);

/// Where a new key goes if it can.
pub(crate) fn preferred_place(host: &Host) -> VaultKey {
    match fl_base::env::product_from("SECRET_BACKEND", &*host.env).as_deref() {
        Some("file") => VaultKey::File,
        _ => VaultKey::Keychain,
    }
}

/// Each vault folder and key has its own entry, so changing the key never overwrites the old one.
fn account(dir: &Path, key_id: &str) -> String {
    let dir = fl_base::paths::resolve(dir);
    let hash = fl_base::hash::sha256_hex(dir.to_string_lossy().as_bytes());
    format!("{}-{key_id}", &hash[..32])
}

fn key_file(dir: &Path, key_id: &str) -> PathBuf {
    dir.join(format!("logins.{key_id}.key"))
}

fn sealed_file(dir: &Path, key_id: &str) -> PathBuf {
    dir.join(format!("logins.{key_id}.dpapi"))
}

async fn run(
    host: &Host,
    program: &'static str,
    args: &[&str],
    input: Option<String>,
) -> Option<String> {
    let args = args.iter().map(|arg| (*arg).to_owned()).collect();
    let call = HelperCall {
        program,
        args,
        input,
        timeout: PROMPT,
    };
    (host.run)(call, Abort::new()).await.ok().flatten()
}

fn decoded(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text.trim()).ok()
}

fn read_base64(path: &Path) -> Option<Vec<u8>> {
    decoded(&std::fs::read_to_string(path).ok()?)
}

/// The stored key; nothing when it is missing, unreadable or the keychain is closed.
pub(crate) async fn load_key(
    place: VaultKey,
    dir: &Path,
    key_id: &str,
    host: &Host,
) -> Option<Key> {
    let account = account(dir, key_id);
    let bytes = match (place, host.system) {
        (VaultKey::Password, _) => None,
        (VaultKey::File, _) => read_base64(&key_file(dir, key_id)),
        (VaultKey::Keychain, System::Windows) => {
            let sealed = read_base64(&sealed_file(dir, key_id))?;
            host.dpapi(Dpapi::Unprotect, &sealed, &Abort::new())
                .await
                .ok()?
        }
        (VaultKey::Keychain, System::MacOs) => {
            let args = ["find-generic-password", "-s", SERVICE, "-a", &account, "-w"];
            decoded(&run(host, "security", &args, None).await?)
        }
        (VaultKey::Keychain, System::Linux) => {
            let args = ["lookup", "service", SERVICE, "account", &account];
            decoded(&run(host, "secret-tool", &args, None).await?)
        }
    };
    bytes?.try_into().ok()
}

async fn keep_in_keychain(dir: &Path, key_id: &str, key: &Key, host: &Host) -> Result<()> {
    let account = account(dir, key_id);
    let value = STANDARD.encode(key);
    match host.system {
        System::Windows => {
            if let Some(sealed) = host.dpapi(Dpapi::Protect, key, &Abort::new()).await? {
                write_private(&sealed_file(dir, key_id), &sealed).await?;
            }
        }
        System::MacOs => {
            // `-i` reads the command from stdin, so the key is never a process argument.
            let command = fl_config::mac_keychain_store_command(SERVICE, &account, &value)?;
            run(host, "security", &["-i"], Some(command)).await;
        }
        System::Linux => {
            let label = "--label=Flecten browser logins";
            let args = ["store", label, "service", SERVICE, "account", &account];
            run(host, "secret-tool", &args, Some(value)).await;
        }
    }
    Ok(())
}

async fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic(
        path,
        STANDARD.encode(bytes).into_bytes(),
        Some(0o600),
        &Abort::new(),
    )
    .await
}

/// Into the system keychain when it takes the key and gives it back, else into a private file.
pub(crate) async fn store_key(
    dir: &Path,
    key_id: &str,
    key: &Key,
    host: &Host,
) -> Result<VaultKey> {
    if preferred_place(host) == VaultKey::Keychain {
        keep_in_keychain(dir, key_id, key, host).await?;
        if load_key(VaultKey::Keychain, dir, key_id, host)
            .await
            .as_ref()
            == Some(key)
        {
            return Ok(VaultKey::Keychain);
        }
    }
    write_private(&key_file(dir, key_id), key).await?;
    Ok(VaultKey::File)
}

/// A key that is not there is deleted already.
pub(crate) async fn delete_key(place: VaultKey, dir: &Path, key_id: &str, host: &Host) {
    let account = account(dir, key_id);
    match (place, host.system) {
        (VaultKey::Password, _) => {}
        (VaultKey::File, _) => drop(std::fs::remove_file(key_file(dir, key_id))),
        (VaultKey::Keychain, System::Windows) => {
            drop(std::fs::remove_file(sealed_file(dir, key_id)))
        }
        (VaultKey::Keychain, System::MacOs) => {
            let args = ["delete-generic-password", "-s", SERVICE, "-a", &account];
            run(host, "security", &args, None).await;
        }
        (VaultKey::Keychain, System::Linux) => {
            let args = ["clear", "service", SERVICE, "account", &account];
            run(host, "secret-tool", &args, None).await;
        }
    }
}

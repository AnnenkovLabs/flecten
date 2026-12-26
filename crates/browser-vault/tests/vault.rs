//! The encrypted file and its key.

use std::path::Path;
use std::sync::atomic::Ordering;

use fl_base::testing::temp_dir;
use fl_browser_vault::{Library, System, VAULT_LOCKED};
use fl_proto_services::browser::{LoginSecretKind, LoginSite, VaultKey, VaultPassword, VaultState};
use serde_json::{Value, json};

use crate::common::{cookie, host, password, saved, state, with_keychain};

fn text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("logins.json")).unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

async fn passwords(vault: &Library) -> fl_base::Result<Vec<fl_browser_vault::SavedPassword>> {
    vault.passwords_for("example.com".to_owned()).await
}

async fn add_login(vault: &Library) {
    let login = password("example.com", "ada", "synthetic-secret-1");
    vault
        .add(
            vec![cookie("sid", "synthetic-cookie", ".example.com")],
            vec![login],
            None,
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn the_file_is_encrypted_and_its_key_goes_to_the_system_not_to_arguments() {
    for system in [System::Linux, System::MacOs, System::Windows] {
        let dir = temp_dir();
        let (host, keychain) = with_keychain(system);
        let vault = Library::new(&dir, host.clone());
        add_login(&vault).await;
        assert_eq!(vault.state().unwrap().key, VaultKey::Keychain);
        let file = text(&dir);
        for secret in ["synthetic", "example.com", "ada"] {
            assert!(!file.contains(secret));
        }
        if system != System::Windows {
            let entries = keychain.entries.lock().unwrap();
            let arguments = keychain.arguments.lock().unwrap();
            assert_eq!(entries.len(), 1);
            assert!(
                entries
                    .values()
                    .all(|key| arguments.iter().all(|text| !text.contains(key)))
            );
        }
        assert!(!names(&dir).iter().any(|name| name.ends_with(".key")));
        #[cfg(unix)]
        assert_eq!(crate::common::mode(&dir.join("logins.json")), 0o600);
        // Another runtime reads it, and each write uses a fresh nonce.
        let other = Library::new(&dir, host);
        let login = saved("example.com", "ada", "synthetic-secret-1");
        assert_eq!(passwords(&other).await.unwrap(), [login]);
        let nonce = |file: &str| serde_json::from_str::<Value>(file).unwrap()["nonce"].clone();
        other.mark_offered().await.unwrap();
        assert_ne!(nonce(&text(&dir)), nonce(&file));
    }
}

#[tokio::test]
async fn without_a_keychain_the_key_is_a_private_file_and_a_closed_one_loses_nothing() {
    let dir = temp_dir();
    let vault = Library::new(&dir, host(&dir, System::Linux, |_| None));
    add_login(&vault).await;
    assert_eq!(vault.state().unwrap().key, VaultKey::File);
    let key = names(&dir)
        .into_iter()
        .find(|name| name.ends_with(".key"))
        .unwrap();
    #[cfg(unix)]
    assert_eq!(crate::common::mode(&dir.join(&key)), 0o600);
    // A key cut short by a full disk is no reason to put the vault aside either.
    let before = text(&dir);
    std::fs::write(dir.join(&key), "AAAA").unwrap();
    let vault = Library::new(&dir, host(&dir, System::Linux, |_| None));
    assert!(
        vault
            .sites()
            .await
            .unwrap_err()
            .message
            .contains("keychain")
    );
    assert_eq!(text(&dir), before);

    let dir = temp_dir();
    let (host, keychain) = with_keychain(System::Linux);
    add_login(&Library::new(&dir, host.clone())).await;
    let before = text(&dir);
    keychain.entries.lock().unwrap().clear();
    let closed = Library::new(&dir, host).sites().await.unwrap_err();
    assert!(closed.message.contains("keychain"));
    assert_eq!(text(&dir), before);
}

#[tokio::test]
async fn the_plain_file_of_the_first_version_is_taken_over() {
    let dir = temp_dir();
    let plain = json!({
        "cookies": [cookie("sid", "synthetic-cookie", ".example.com")],
        "passwords": [{"site": "example.com", "username": "ada", "password": "synthetic-secret-1"}],
        "storage": [], "offered": true,
    });
    std::fs::write(dir.join("logins.json"), plain.to_string()).unwrap();
    let vault = Library::new(&dir, with_keychain(System::Linux).0);
    let items = vault.logins(String::new()).await.unwrap();
    assert_eq!((items.len(), &*items[0].username), (1, "ada"));
    let revealed = vault
        .reveal(items[0].id.clone(), LoginSecretKind::Password)
        .await
        .unwrap();
    assert_eq!(revealed.value, "synthetic-secret-1");
    assert!(!text(&dir).contains("synthetic"));
    assert!(vault.offered().await.unwrap());
    assert_eq!(vault.storage_state(None).await.unwrap().cookies.len(), 1);
}

#[tokio::test]
async fn a_broken_or_altered_file_is_moved_aside_and_the_vault_starts_empty() {
    let dir = temp_dir();
    let (host, _) = with_keychain(System::Linux);
    std::fs::write(dir.join("logins.json"), "{half").unwrap();
    let vault = Library::new(&dir, host.clone());
    assert!(vault.sites().await.unwrap().is_empty());
    let broken = names(&dir)
        .into_iter()
        .filter(|name| name.starts_with("logins.broken-"));
    assert_eq!(broken.count(), 1);

    add_login(&vault).await;
    let mut file: Value = serde_json::from_str(&text(&dir)).unwrap();
    file["lockAfterMinutes"] = 5.into();
    std::fs::write(dir.join("logins.json"), file.to_string()).unwrap();
    assert!(Library::new(&dir, host).sites().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_password_locks_the_vault_until_it_is_given_and_after_a_quiet_time() {
    let dir = temp_dir();
    let (host, keychain) = with_keychain(System::Linux);
    let vault = Library::new(&dir, host.clone());
    add_login(&vault).await;
    let change = |current: Option<&str>, next: &str, lock_after_minutes| VaultPassword {
        current: current.map(str::to_owned),
        next: next.to_owned(),
        lock_after_minutes,
    };
    vault
        .change_password(change(None, "open sesame", 10))
        .await
        .unwrap();
    // The old key left the keychain with the old file.
    assert!(keychain.entries.lock().unwrap().is_empty());
    let expected = VaultState {
        key: VaultKey::Password,
        locked: false,
        lock_after_minutes: 10,
    };
    assert_eq!(vault.state().unwrap(), expected);

    let other = Library::new(&dir, host.clone());
    assert!(other.state().unwrap().locked);
    assert_eq!(passwords(&other).await.unwrap_err().code, VAULT_LOCKED);
    assert_eq!(
        other.storage_state(None).await.unwrap_err().code,
        VAULT_LOCKED
    );
    let absorbed = other
        .absorb(state(&[("a", "1")], &[]), state(&[], &[]), None)
        .await;
    assert_eq!(absorbed.unwrap_err().code, VAULT_LOCKED);
    assert!(other.offered().await.unwrap());
    assert_eq!(
        other.unlock("wrong".to_owned()).await.unwrap_err().message,
        "Wrong password."
    );
    other.unlock("open sesame".to_owned()).await.unwrap();
    assert_eq!(passwords(&other).await.unwrap().len(), 1);

    keychain.ahead.store(11 * 60_000, Ordering::Relaxed);
    assert!(other.state().unwrap().locked);
    assert_eq!(passwords(&other).await.unwrap_err().code, VAULT_LOCKED);
    keychain.ahead.store(0, Ordering::Relaxed);

    let wrong = vault
        .change_password(change(Some("wrong"), "", 0))
        .await
        .unwrap_err();
    assert_eq!(wrong.message, "Wrong password.");
    vault
        .change_password(change(Some("open sesame"), "", 0))
        .await
        .unwrap();
    assert_eq!(passwords(&Library::new(&dir, host)).await.unwrap().len(), 1);
    assert_eq!(keychain.entries.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn absorbing_keeps_what_changed_drops_sign_outs_and_leaves_newer_logins_alone() {
    let dir = temp_dir();
    let vault = Library::new(&dir, with_keychain(System::Linux).0);
    let cookies = [
        ("kept", "1"),
        ("renewed", "1"),
        ("out", "1"),
        ("elsewhere", "1"),
    ];
    let seeded = state(&cookies, &[("token", "1"), ("gone", "1")]);
    vault
        .absorb(seeded.clone(), state(&[], &[]), None)
        .await
        .unwrap();
    // Another chat's browser meanwhile signed in again on one of them.
    let newer = ["elsewhere", "kept"].map(|name| cookie(name, "2", ".example.com"));
    vault.add(newer.to_vec(), Vec::new(), None).await.unwrap();
    let now = state(
        &[("kept", "1"), ("renewed", "2"), ("new", "1")],
        &[("token", "2")],
    );
    vault.absorb(now, seeded, None).await.unwrap();
    let expected = [
        ("kept", "2"),
        ("renewed", "2"),
        ("elsewhere", "2"),
        ("new", "1"),
    ];
    assert_eq!(
        vault.storage_state(None).await.unwrap(),
        state(&expected, &[("token", "2")])
    );
}

#[tokio::test]
async fn two_vaults_on_one_folder_keep_each_others_writes_and_removing_a_site_forgets_it() {
    let dir = temp_dir();
    let (host, _) = with_keychain(System::Linux);
    let (first, second) = (Library::new(&dir, host.clone()), Library::new(&dir, host));
    add_login(&first).await;
    let other = second.add(vec![cookie("b", "1", "www.other.org")], Vec::new(), None);
    let (marked, added) = tokio::join!(first.mark_offered(), other);
    marked.and(added).unwrap();
    let site = |site: &str, passwords| LoginSite {
        site: site.to_owned(),
        cookies: 1,
        passwords,
    };
    assert_eq!(
        first.sites().await.unwrap(),
        [site("example.com", 1), site("other.org", 0)]
    );
    assert!(second.offered().await.unwrap());
    first.remove(vec!["example.com".to_owned()]).await.unwrap();
    let cookies = second.storage_state(None).await.unwrap().cookies;
    assert_eq!((cookies.len(), &*cookies[0].name), (1, "b"));
    assert!(second.logins(String::new()).await.unwrap().is_empty());
}

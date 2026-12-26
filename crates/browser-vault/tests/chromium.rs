//! Logins of Chromium browsers.

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeEncrypt, KeyIvInit};
use fl_base::Abort;
use fl_base::hash::sha256;
use fl_base::testing::temp_dir;
use fl_base::time::now_ms;
use fl_browser_vault::{Host, ImportRequest, System, import_logins, login_sites, login_sources};
use fl_proto_services::browser::{LoginAccess, LoginImportResult, LoginKind, LoginSite};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2;
use rusqlite::{Connection, params};
use serde_json::json;

use crate::common::{database, host, library, put, saved};

fn cbc(version: &str, secret: &str, rounds: u32, plain: &[u8]) -> Vec<u8> {
    let mut key = [0; 16];
    let rounds = NonZeroU32::new(rounds).unwrap();
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA1,
        rounds,
        b"saltysalt",
        secret.as_bytes(),
        &mut key,
    );
    let cipher = cbc::Encryptor::<aes::Aes128>::new_from_slices(&key, &[b' '; 16]).unwrap();
    [
        version.as_bytes(),
        &cipher.encrypt_padded_vec::<Pkcs7>(plain),
    ]
    .concat()
}

fn gcm(version: &str, key: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut data = plain.to_vec();
    let nonce = Nonce::assume_unique_for_key([7; 12]);
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).unwrap());
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut data)
        .unwrap();
    [version.as_bytes(), &[7; 12], &data].concat()
}

fn hashed(host: &str, value: &str) -> Vec<u8> {
    [&sha256(host.as_bytes())[..], value.as_bytes()].concat()
}

fn future() -> i64 {
    now_ms() / 1000 + 86_400
}

struct Cookie {
    host: &'static str,
    name: &'static str,
    value: Vec<u8>,
    /// Epoch seconds, -1 for a session cookie.
    expires: i64,
    partition: &'static str,
}

fn cookie(host: &'static str, name: &'static str, value: Vec<u8>) -> Cookie {
    Cookie {
        host,
        name,
        value,
        expires: future(),
        partition: "",
    }
}

fn profile(root: &Path, cookies: &[Cookie], os_crypt: serde_json::Value) -> [Connection; 2] {
    let state =
        json!({"profile": {"info_cache": {"Default": {"name": "Work"}}}, "os_crypt": os_crypt});
    put(&root.join("Local State"), &state.to_string());
    let jar = database(
        &root.join("Default/Network/Cookies"),
        "CREATE TABLE meta (key TEXT, value TEXT); INSERT INTO meta VALUES ('version', '24');
         CREATE TABLE cookies (host_key TEXT, top_frame_site_key TEXT, name TEXT, value TEXT,
           encrypted_value BLOB, path TEXT, expires_utc INTEGER, is_secure INTEGER,
           is_httponly INTEGER, has_expires INTEGER, samesite INTEGER);",
    );
    for Cookie {
        host,
        name,
        value,
        expires,
        partition,
    } in cookies
    {
        let at = if *expires == -1 {
            0
        } else {
            (expires + 11_644_473_600) * 1_000_000
        };
        jar.execute(
            "INSERT INTO cookies VALUES (?, ?, ?, '', ?, '/', ?, 1, 1, ?, -1)",
            params![host, partition, name, value, at, *expires != -1],
        )
        .unwrap();
    }
    let logins = database(
        &root.join("Default/Login Data"),
        "CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB,
           blacklisted_by_user INTEGER);",
    );
    [jar, logins]
}

async fn import(host: &Host, site: &str, kinds: &[LoginKind]) -> LoginImportResult {
    let request = ImportRequest {
        source: "chrome:0:Default".to_owned(),
        sites: vec![site.to_owned()],
        kinds: kinds.to_vec(),
        profile: None,
    };
    let vault = library(&host.home.join("vault"));
    import_logins(vault, request, Abort::new(), host.clone())
        .await
        .unwrap()
}

#[tokio::test]
async fn chrome_on_linux_lists_profiles_counts_without_keys_and_imports_chosen_sites() {
    let home = temp_dir();
    let started = Arc::new(Mutex::new(Vec::new()));
    let seen = started.clone();
    let host = host(&home, System::Linux, move |call| {
        seen.lock().unwrap().push(call.program);
        (call.program == "secret-tool").then(|| "keyring-secret\n".to_owned())
    });
    let v10 = |domain: &str, value: &str| cbc("v10", "peanuts", 1, &hashed(domain, value));
    let token = cbc(
        "v11",
        "keyring-secret",
        1,
        &hashed("app.example.com", "two"),
    );
    let (old, part) = (v10(".example.com", "x"), v10(".example.com", "x"));
    let cookies = [
        cookie(".example.com", "sid", v10(".example.com", "one")),
        Cookie {
            expires: -1,
            ..cookie("app.example.com", "token", token)
        },
        Cookie {
            expires: 1000,
            ..cookie(".example.com", "old", old)
        },
        Cookie {
            partition: "https://a.b",
            ..cookie(".example.com", "part", part)
        },
        // Carries the hash of another host.
        cookie(".example.com", "moved", v10("other.example", "x")),
        cookie(".other.org", "sid", v10(".other.org", "three")),
    ];
    let open = profile(&home.join(".config/google-chrome"), &cookies, json!({}));
    let sealed = cbc("v10", "peanuts", 1, b"pw");
    let login = params!["https://www.example.com/login", "ada", sealed];
    open[1]
        .execute("INSERT INTO logins VALUES (?, ?, ?, 0)", login)
        .unwrap();

    let sources = login_sources(host.clone()).await.unwrap();
    assert!(sources[0].used_at.is_some_and(|at| at > 0));
    let source = json!({"id": "chrome:0:Default", "browser": "Google Chrome", "profile": "Work",
        "usedAt": sources[0].used_at, "cookies": "ready", "passwords": "ready"});
    assert_eq!(serde_json::to_value(&sources).unwrap(), json!([source]));
    let sites = login_sites("chrome:0:Default".to_owned(), Abort::new(), host.clone())
        .await
        .unwrap();
    let site = |site: &str, cookies, passwords| LoginSite {
        site: site.to_owned(),
        cookies,
        passwords,
    };
    assert_eq!(sites, [site("example.com", 3, 1), site("other.org", 1, 0)]);
    assert!(started.lock().unwrap().is_empty());

    let result = import(
        &host,
        "example.com",
        &[LoginKind::Cookies, LoginKind::Passwords],
    )
    .await;
    assert_eq!(
        result,
        LoginImportResult {
            sites: 1,
            cookies: 2,
            passwords: 1,
            unreadable: 1
        }
    );
    let vault = library(&home.join("vault"));
    let cookies = vault.storage_state(None).await.unwrap().cookies;
    let found: Vec<_> = cookies
        .iter()
        .map(|cookie| (&*cookie.domain, &*cookie.value))
        .collect();
    assert_eq!(found, [(".example.com", "one"), ("app.example.com", "two")]);
    assert!((cookies[0].expires - future() as f64).abs() < 60.0);
    assert_eq!(cookies[1].expires, -1.0);
    let passwords = vault
        .passwords_for("www.app.example.com".to_owned())
        .await
        .unwrap();
    assert_eq!(passwords, [saved("example.com", "ada", "pw")]);
    assert_eq!(*started.lock().unwrap(), ["secret-tool"]);
}

#[tokio::test]
async fn chrome_on_macos_takes_the_key_from_the_keychain() {
    let home = temp_dir();
    let host = host(&home, System::MacOs, |call| {
        let is_asked =
            call.program == "security" && call.args.iter().any(|arg| arg == "Chrome Safe Storage");
        is_asked.then(|| "mac-secret\n".to_owned())
    });
    let value = cbc("v10", "mac-secret", 1003, &hashed("site.test", "v"));
    let root = home.join("Library/Application Support/Google/Chrome");
    let _open = profile(&root, &[cookie("site.test", "a", value)], json!({}));
    std::fs::create_dir_all(home.join("Library/Safari")).unwrap();
    assert_eq!(
        import(&host, "site.test", &[LoginKind::Cookies])
            .await
            .cookies,
        1
    );
    let state = library(&home.join("vault"))
        .storage_state(None)
        .await
        .unwrap();
    assert_eq!(state.cookies[0].value, "v");

    let sources = login_sources(host.clone()).await.unwrap();
    assert_eq!(
        (&*sources[1].id, sources[1].cookies),
        ("safari", LoginAccess::Blocked)
    );
    let refused = login_sites("safari".to_owned(), Abort::new(), host)
        .await
        .unwrap_err();
    assert!(refused.message.contains("Export the passwords"));
}

#[tokio::test]
async fn chrome_on_windows_opens_dpapi_entries_and_leaves_app_bound_ones_unread() {
    let home = temp_dir();
    let inputs = Arc::new(Mutex::new(Vec::new()));
    let seen = inputs.clone();
    let host = host(&home, System::Windows, move |call| {
        seen.lock()
            .unwrap()
            .push(call.input.clone().unwrap_or_default());
        Some(STANDARD.encode([3; 32]) + "\r\n")
    });
    let value = |version, text| gcm(version, &[3; 32], &hashed("site.test", text));
    let cookies = [
        cookie("site.test", "a", value("v10", "v")),
        cookie("site.test", "b", value("v20", "w")),
    ];
    let keys = json!({"encrypted_key": STANDARD.encode("DPAPIwrapped"), "app_bound_encrypted_key": "APPB"});
    let _open = profile(
        &home.join("AppData/Local/Google/Chrome/User Data"),
        &cookies,
        keys,
    );
    assert_eq!(
        login_sources(host.clone()).await.unwrap()[0].cookies,
        LoginAccess::Blocked
    );
    let result = import(&host, "site.test", &[LoginKind::Cookies]).await;
    assert_eq!(
        result,
        LoginImportResult {
            sites: 1,
            cookies: 1,
            passwords: 0,
            unreadable: 1
        }
    );
    assert_eq!(*inputs.lock().unwrap(), [STANDARD.encode("wrapped") + "\n"]);
}

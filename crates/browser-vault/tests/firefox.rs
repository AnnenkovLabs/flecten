//! Logins of Firefox, with the encrypting side of its NSS.

use std::num::NonZeroU32;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeEncrypt, KeyIvInit};
use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_browser_vault::{ImportRequest, SameSite, System, import_logins, login_sources};
use fl_proto_services::browser::{LoginImportResult, LoginKind};
use ring::{digest, hmac, pbkdf2};
use rusqlite::{Connection, params};
use serde_json::json;

use crate::common::{database, host, library, put, saved};

const SALT: [u8; 20] = [1; 20];
const FUTURE: i64 = 4_102_444_800;

fn der(tag: u8, contents: &[&[u8]]) -> Vec<u8> {
    let body = contents.concat();
    let mut out = vec![tag];
    match u8::try_from(body.len()) {
        Ok(length) if length < 128 => out.push(length),
        _ => {
            out.push(0x82);
            out.extend((body.len() as u16).to_be_bytes());
        }
    }
    out.extend(body);
    out
}

fn seq(contents: &[&[u8]]) -> Vec<u8> {
    der(0x30, contents)
}

fn octets(value: &[u8]) -> Vec<u8> {
    der(0x04, &[value])
}

fn oid(value: &[u8]) -> Vec<u8> {
    der(0x06, &[value])
}

const AES_256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2a];
const TRIPLE_DES: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x03, 0x07];
const ONE: &[u8] = &[2, 1, 1];

fn encrypt<C: KeyIvInit + BlockModeEncrypt>(key: &[u8], iv: &[u8], plain: &[u8]) -> Vec<u8> {
    C::new_from_slices(key, iv)
        .unwrap()
        .encrypt_padded_vec::<Pkcs7>(plain)
}

type Aes = cbc::Encryptor<aes::Aes256>;
type TripleDes = cbc::Encryptor<des::TdesEde3>;

fn sha1(data: &[u8]) -> Vec<u8> {
    digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, data)
        .as_ref()
        .to_vec()
}

fn pbes2(plain: &[u8], password: &str) -> Vec<u8> {
    let secret = sha1(&[&SALT, password.as_bytes()].concat());
    let mut key = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::MIN,
        &[2; 32],
        &secret,
        &mut key,
    );
    let iv = octets(&[3; 14]);
    let settings = seq(&[&octets(&[2; 32]), ONE]);
    let kdf = seq(&[
        &oid(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0c]),
        &settings,
    ]);
    let params = seq(&[&kdf, &seq(&[&oid(AES_256), &iv])]);
    let algorithm = seq(&[
        &oid(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d]),
        &params,
    ]);
    seq(&[&algorithm, &octets(&encrypt::<Aes>(&key, &iv, plain))])
}

fn triple_des(plain: &[u8]) -> Vec<u8> {
    let entry = [4; 20];
    let key = hmac::Key::new(
        hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        &sha1(&[&sha1(&SALT)[..], &entry].concat()),
    );
    let mac = |data: &[u8]| hmac::sign(&key, data).as_ref().to_vec();
    let second = mac(&[&mac(&entry)[..], &entry].concat());
    let stream = [mac(&[entry, entry].concat()), second].concat();
    let data = encrypt::<TripleDes>(&stream[..24], &stream[32..], plain);
    let kind = oid(&[
        0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x05, 0x01, 0x03,
    ]);
    seq(&[
        &seq(&[&kind, &seq(&[&octets(&entry), ONE])]),
        &octets(&data),
    ])
}

fn field(is_aes: bool, text: &str) -> String {
    let (kind, iv, data) = if is_aes {
        (
            AES_256,
            vec![5; 16],
            encrypt::<Aes>(&[9; 32], &[5; 16], text.as_bytes()),
        )
    } else {
        (
            TRIPLE_DES,
            vec![5; 8],
            encrypt::<TripleDes>(&[9; 24], &[5; 8], text.as_bytes()),
        )
    };
    let algorithm = seq(&[&oid(kind), &octets(&iv)]);
    STANDARD.encode(seq(&[&octets(&[0; 16]), &algorithm, &octets(&data)]))
}

fn profile(home: &Path, protect: &dyn Fn(&[u8]) -> Vec<u8>, is_aes: bool) -> [Connection; 2] {
    let root = home.join(".mozilla/firefox");
    let dir = root.join("abc.default");
    let ini = "[Install1]\nDefault=abc.default\n\n[Profile0]\nName=default\nIsRelative=1\nPath=abc.default\n";
    put(&root.join("profiles.ini"), ini);
    let keys = database(
        &dir.join("key4.db"),
        "CREATE TABLE metaData (id TEXT, item1 BLOB, item2 BLOB);
         CREATE TABLE nssPrivate (a11 BLOB, a102 BLOB);",
    );
    let check = params![SALT, protect(b"password-check\x02\x02")];
    keys.execute("INSERT INTO metaData VALUES ('password', ?, ?)", check)
        .unwrap();
    let master = vec![9; if is_aes { 32 } else { 24 }];
    let mut id = [0u8; 16];
    (id[0], id[15]) = (0xf8, 1);
    keys.execute(
        "INSERT INTO nssPrivate VALUES (?, ?)",
        params![protect(&master), id],
    )
    .unwrap();
    let login = json!({"hostname": "https://fox.example",
        "encryptedUsername": field(is_aes, "ada"), "encryptedPassword": field(is_aes, "pw")});
    put(
        &dir.join("logins.json"),
        &json!({"logins": [login]}).to_string(),
    );
    let jar = database(
        &dir.join("cookies.sqlite"),
        "PRAGMA user_version = 16;
         CREATE TABLE moz_cookies (originAttributes TEXT, name TEXT, value TEXT, host TEXT,
           path TEXT, expiry INTEGER, isSecure INTEGER, isHttpOnly INTEGER, sameSite INTEGER);",
    );
    for (origin, name, value) in [
        ("", "sid", "own"),
        ("^userContextId=2", "sid", "container"),
        ("^partitionKey=%28https%2Ca.b%29", "part", "x"),
    ] {
        let row = params![origin, name, value, FUTURE * 1000];
        jar.execute(
            "INSERT INTO moz_cookies VALUES (?, ?, ?, '.fox.example', '/', ?, 0, 0, 0)",
            row,
        )
        .unwrap();
    }
    [keys, jar]
}

async fn import(home: &Path, kinds: Vec<LoginKind>) -> LoginImportResult {
    let host = host(home, System::Linux, |_| None);
    let sources = login_sources(host.clone()).await.unwrap();
    assert_eq!(sources[0].id, "firefox:0:abc.default");
    let request = ImportRequest {
        source: sources[0].id.clone(),
        sites: vec!["fox.example".to_owned()],
        kinds,
        profile: None,
    };
    import_logins(library(&home.join("vault")), request, Abort::new(), host)
        .await
        .unwrap()
}

#[tokio::test]
async fn cookies_and_passwords_of_both_ciphers_are_imported() {
    for is_aes in [true, false] {
        let home = temp_dir();
        let protect = |plain: &[u8]| {
            if is_aes {
                pbes2(plain, "")
            } else {
                triple_des(plain)
            }
        };
        let _open = profile(&home, &protect, is_aes);
        let result = import(&home, vec![LoginKind::Cookies, LoginKind::Passwords]).await;
        assert_eq!(
            result,
            LoginImportResult {
                sites: 1,
                cookies: 2,
                passwords: 1,
                unreadable: 0
            }
        );
        let vault = library(&home.join("vault"));
        // The default container wins; insecure `None` would make a browser refuse every cookie.
        let cookies = vault.storage_state(None).await.unwrap().cookies;
        assert_eq!(cookies.len(), 1);
        assert_eq!(
            (&*cookies[0].value, cookies[0].expires),
            ("own", FUTURE as f64)
        );
        assert_eq!(cookies[0].same_site, SameSite::Lax);
        let passwords = vault.passwords_for("fox.example".to_owned()).await.unwrap();
        assert_eq!(passwords, [saved("fox.example", "ada", "pw")]);
    }
}

#[tokio::test]
async fn passwords_under_a_primary_password_count_as_unreadable() {
    let home = temp_dir();
    let _open = profile(&home, &|plain| pbes2(plain, "primary"), true);
    let result = import(&home, vec![LoginKind::Passwords]).await;
    assert_eq!(
        result,
        LoginImportResult {
            sites: 0,
            cookies: 0,
            passwords: 0,
            unreadable: 1
        }
    );
}

//! Keys in the system keychain, played by a script named `secret-tool` in a process of its own.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use fl_base::testing::temp_dir;
use fl_config::{
    LoadEnv, SaveOptions, SecretBackend, load_config_with, mac_keychain_password,
    mac_keychain_store_command, save_config_with, set_secret_backend,
};

use crate::{read, write};

/// Keeps each value in a file named after its service and key.
const SECRET_TOOL: &str = r#"#!/bin/sh
cd "$VAULT" || exit 1
action=$1; shift
while [ $# -gt 0 ]; do
  case $1 in service) service=$2;; key) key=$2;; esac
  shift
done
file="$service~$key"
case $action in
  lookup) [ -f "$file" ] && cat "$file" || exit 1 ;;
  store) cat > "$file" ;;
  clear) rm -f "$file" ;;
  search) for found in "$service~"*; do
    [ -f "$found" ] && printf 'attribute.key = %s\nattribute.service = %s\n' "${found#*~}" "$service" >&2
  done; exit 0 ;;
esac
"#;

#[test]
fn a_key_belongs_to_one_project_and_one_address() {
    let directory = temp_dir();
    for name in ["vault", "bin", "first", "second"] {
        std::fs::create_dir(directory.join(name)).unwrap();
    }
    let tool = directory.join("bin/secret-tool");
    std::fs::write(&tool, SECRET_TOOL).unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(directory.join("vault/liquid-harness~openai"), "unbound-key").unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "keychain::process", "--ignored", "--nocapture"])
        .env(
            "PATH",
            format!("{}:{path}", directory.join("bin").display()),
        )
        .env("VAULT", directory.join("vault"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn key(directory: &Path) -> Option<String> {
    let config = load_config_with(directory, None, LoadEnv::default())
        .await
        .unwrap();
    config.providers["openai"].api_key.clone()
}

/// The process under test, not a test.
#[tokio::test]
#[ignore = "started by the test with a keychain of its own"]
async fn process() {
    let Some(vault) = std::env::var_os("VAULT").map(PathBuf::from) else {
        return;
    };
    set_secret_backend(Some(SecretBackend::Keychain));
    let root = vault.parent().unwrap();
    let (first, second) = (root.join("first"), root.join("second"));
    let mut config = load_config_with(&first, None, LoadEnv::default())
        .await
        .unwrap();
    assert_eq!(
        config.providers["openai"].api_key, None,
        "a key without an address was used"
    );
    config.providers["openai"].api_key = Some("bound-key".to_owned());
    save_config_with(&first, &config, SaveOptions::default(), LoadEnv::default())
        .await
        .unwrap();
    assert!(!first.join(".flecten/secrets.json").exists());

    // An entry under the name of the former product still counts.
    let entries: Vec<_> = std::fs::read_dir(&vault)
        .unwrap()
        .map(|entry| entry.unwrap())
        .collect();
    let name = |entry: &std::fs::DirEntry| entry.file_name().into_string().unwrap();
    let entry = entries
        .iter()
        .find(|entry| name(entry).starts_with("flecten~"))
        .unwrap();
    let former = name(entry).replacen("flecten~", "liquid-harness~", 1);
    std::fs::rename(entry.path(), vault.join(former)).unwrap();
    assert_eq!(key(&first).await.as_deref(), Some("bound-key"));
    assert_eq!(key(&second).await, None, "another project got the key");

    let file = first.join("flecten.config.json");
    let original = read(&file);
    let mut moved = original.clone();
    moved["providers"]["openai"]["baseUrl"] = "https://different.invalid/v1".into();
    write(&first, &moved);
    assert_eq!(key(&first).await, None, "another address got the key");
    write(&first, &original);
    assert_eq!(key(&first).await.as_deref(), Some("bound-key"));

    let config = load_config_with(&first, None, LoadEnv::default())
        .await
        .unwrap();
    let options = SaveOptions {
        clear_secrets: vec!["openai".to_owned()],
        ..SaveOptions::default()
    };
    save_config_with(&first, &config, options, LoadEnv::default())
        .await
        .unwrap();
    assert_eq!(key(&first).await, None);
}

#[test]
fn the_mac_keychain_gets_a_value_that_cannot_end_its_line() {
    let line = mac_keychain_store_command("flecten", "abc123:openai", "sk-\"line\n").unwrap();
    let expected =
        "add-generic-password -s \"flecten\" -a \"abc123:openai\" -X \"736b2d226c696e650a\" -U\n";
    assert_eq!(line, expected);
    assert!(mac_keychain_store_command("bad\"svc", "account", "secret").is_err());
    assert!(mac_keychain_store_command("flecten", "bad\naccount", "secret").is_err());
}

#[test]
fn a_key_of_several_lines_comes_back_from_the_mac_keychain() {
    let read = |line: &str| mac_keychain_password(&format!("keychain: \"login\"\n{line}\n"));
    assert_eq!(read(r#"password: "sk-a"b""#).unwrap(), r#"sk-a"b"#);
    assert_eq!(read(r#"password: "0x4142""#).unwrap(), "0x4142");
    let lines = r#"password: 0x2D2D0A4142D1840A  "--\012AB\321\204\012""#;
    assert_eq!(read(lines).unwrap(), "--\nABф\n");
    assert_eq!(read("password: "), None);
    assert_eq!(read("password: 0x4  \"?\""), None);
}

//! The system keychain, through `secret-tool` on Linux and `security` on macOS.

use std::collections::HashSet;
use std::process::Stdio;

use fl_base::{Error, Result};
use tokio::process::Command;

fn command(program: &str, arguments: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

/// The stored value, if the keychain has one.
pub(crate) async fn get(service: &str, name: &str) -> Option<String> {
    let mut lookup = if cfg!(target_os = "linux") {
        command("secret-tool", &["lookup", "service", service, "key", name])
    } else if cfg!(target_os = "macos") {
        command(
            "security",
            &["find-generic-password", "-s", service, "-a", name, "-g"],
        )
    } else {
        return None;
    };
    let output = lookup.output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    let value = if cfg!(target_os = "macos") {
        mac_keychain_password(&String::from_utf8_lossy(&output.stderr))?
    } else {
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let value = fl_base::strings::trim(&value);
    (!value.is_empty()).then(|| value.to_owned())
}

/// The keys of one libsecret service in one process start; only Linux has it.
pub(crate) async fn index(service: &str) -> Option<HashSet<String>> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let mut search = command("secret-tool", &["search", "--all", "service", service]);
    let output = search.stdout(Stdio::null()).output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    let listing = String::from_utf8_lossy(&output.stderr);
    let key = |line| fl_base::strings::trim(line).strip_prefix("attribute.key = ");
    Some(listing.lines().filter_map(key).map(str::to_owned).collect())
}

/// The value in the report of `security find-generic-password -g`: in quotes, or as hexadecimal
/// digits once it has a line break or another letter that is not plain ASCII. With `-w` the two
/// forms look the same.
pub fn mac_keychain_password(report: &str) -> Option<String> {
    let value = report
        .lines()
        .find_map(|line| line.strip_prefix("password: "))?;
    if let Some(quoted) = value.strip_prefix('"') {
        return quoted.strip_suffix('"').map(str::to_owned);
    }
    let digits = value.strip_prefix("0x")?.split(' ').next()?;
    let (pairs, rest) = digits.as_bytes().as_chunks::<2>();
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let bytes = pairs
        .iter()
        .map(|&[high, low]| Some((digit(high)? * 16 + digit(low)?) as u8));
    let bytes = bytes
        .collect::<Option<Vec<u8>>>()
        .filter(|_| rest.is_empty())?;
    String::from_utf8(bytes).ok()
}

/// The line that `security -i` reads, so the value never shows in the process list.
pub fn mac_keychain_store_command(service: &str, name: &str, value: &str) -> Result<String> {
    for text in [service, name] {
        if text.is_empty() || text.chars().any(|c| c < ' ' || c == '"' || c == '\\') {
            return Err(Error::invalid("Invalid keychain identifier"));
        }
    }
    let hex = fl_base::hash::hex(value.as_bytes());
    Ok(format!(
        "add-generic-password -s \"{service}\" -a \"{name}\" -X \"{hex}\" -U\n"
    ))
}

/// Stores a value; false when the keychain did not take it.
pub(crate) async fn set(service: &str, name: &str, value: &str) -> bool {
    let label = format!("Flecten {name}");
    let (mut store, input) = if cfg!(target_os = "linux") {
        let arguments = ["store", "--label", &label, "service", service, "key", name];
        (command("secret-tool", &arguments), value.to_owned())
    } else if cfg!(target_os = "macos") {
        let Ok(line) = mac_keychain_store_command(service, name, value) else {
            return false;
        };
        (command("security", &["-i"]), line)
    } else {
        return false;
    };
    store
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let Ok(mut child) = store.spawn() else {
        return false;
    };
    if let Some(pipe) = child.stdin.take() {
        fl_base::process::feed(pipe, input.into_bytes()).await;
    }
    let Ok(output) = child.wait_with_output().await else {
        return false;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    output.status.success() && !(cfg!(target_os = "macos") && stderr.contains("security:"))
}

pub(crate) async fn delete(service: &str, name: &str) {
    let mut clear = if cfg!(target_os = "linux") {
        command("secret-tool", &["clear", "service", service, "key", name])
    } else if cfg!(target_os = "macos") {
        command(
            "security",
            &["delete-generic-password", "-s", service, "-a", name],
        )
    } else {
        return;
    };
    // A key that is not there is deleted already.
    let _ = clear
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
}

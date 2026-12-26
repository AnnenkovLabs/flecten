//! What of an `ssh` command is on this computer.

use super::{ShellWord, program_name};

const VALUE_OPTIONS: &str = "BbcDEeFIiJLlmOopQRSWw";
const FILE_OPTIONS: &str = "EFIiS";
const FILE_SETTINGS: [&str; 10] = [
    "certificatefile",
    "controlpath",
    "globalknownhostsfile",
    "identityagent",
    "identityfile",
    "pkcs11provider",
    "revokedhostkeys",
    "securitykeyprovider",
    "userknownhostsfile",
    "xauthlocation",
];
const COMMAND_SETTINGS: [&str; 3] = ["proxycommand", "localcommand", "knownhostscommand"];

/// Files and commands of this computer that an `ssh` command names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SshResources {
    pub destination: Option<String>,
    pub files: Vec<String>,
    pub commands: Vec<String>,
}

/// The local side of an `ssh` command, or nothing for another program. The options of OpenSSH end
/// at the destination; what follows is run there and never names a local file.
pub fn ssh_resources(argv: &[ShellWord]) -> Option<SshResources> {
    let mut words = argv.iter();
    if program_name(&words.next()?.value) != "ssh" {
        return None;
    }
    let mut found = SshResources::default();
    while let Some(word) = words.next() {
        let value = word.value.as_str();
        if value == "--" {
            let destination = words.next().filter(|word| !word.value.is_empty());
            found.destination = destination.map(|word| word.value.clone());
            break;
        }
        let Some(letters) = value
            .strip_prefix('-')
            .filter(|letters| !letters.is_empty())
        else {
            found.destination = Some(value.to_owned());
            break;
        };
        let Some((at, option)) = letters
            .char_indices()
            .find(|(_, char)| VALUE_OPTIONS.contains(*char))
        else {
            continue;
        };
        let attached = &letters[at + option.len_utf8()..];
        let (holder, text) = if attached.is_empty() {
            match words.next() {
                Some(next) => (next, next.value.as_str()),
                None => break,
            }
        } else {
            (word, attached)
        };
        if text.is_empty() || holder.glob || (holder.expands && !holder.home) {
            continue;
        }
        if FILE_OPTIONS.contains(option) {
            found.files.push(text.to_owned());
        }
        if option == 'o' {
            add_setting(text, &mut found);
        }
    }
    Some(found)
}

/// `Name=value` or `Name value` after `-o`.
fn add_setting(text: &str, found: &mut SshResources) {
    let Some((name, setting)) = text.split_once(['=', ' ']) else {
        return;
    };
    let name = name.to_lowercase();
    let setting = fl_base::strings::trim(setting).to_owned();
    if FILE_SETTINGS.contains(&name.as_str()) {
        found.files.push(setting);
    } else if COMMAND_SETTINGS.contains(&name.as_str()) {
        found.commands.push(setting);
    }
}

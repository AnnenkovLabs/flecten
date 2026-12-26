//! What the browser section of the settings asks of the runtime. No tool of the agent reaches it.

use fl_proto::check::{count, len, opt_len, range, strings};
use fl_proto::{Issue, Validate, parsed};
use serde::Deserialize;

use crate::browser::{
    BrowserPrivacy, Contact, LoginDraft, LoginSecretKind, PasswordOptions, ProfileDraft,
    VaultPassword,
};
use crate::browser_extensions::BrowserMode;

/// Characters of an address or a folder.
const FROM: usize = 4_096;
/// Entries of one request to delete.
const IDS: usize = 5_000;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "action")]
pub enum LibraryCommand {
    #[serde(rename = "vault.state")]
    VaultState {},
    #[serde(rename = "vault.unlock")]
    Unlock { password: String },
    #[serde(rename = "vault.lock")]
    Lock {},
    #[serde(rename = "vault.password")]
    Password(VaultPassword),
    #[serde(rename = "logins.list")]
    Logins { find: Option<String> },
    #[serde(rename = "logins.save")]
    SaveLogin { login: LoginDraft },
    #[serde(rename = "logins.delete")]
    DeleteLogins { ids: Vec<String> },
    #[serde(rename = "logins.reveal")]
    Reveal { id: String, what: LoginSecretKind },
    #[serde(rename = "logins.generate")]
    Generate(PasswordOptions),
    #[serde(rename = "profiles.list")]
    Profiles {},
    #[serde(rename = "profiles.save")]
    SaveProfile(ProfileDraft),
    #[serde(rename = "profiles.delete")]
    DeleteProfile { id: String },
    #[serde(rename = "contacts.list")]
    Contacts {},
    #[serde(rename = "contacts.save")]
    SaveContact { contact: Contact },
    #[serde(rename = "contacts.delete")]
    DeleteContact { id: String },
    #[serde(rename = "privacy.get")]
    Privacy {},
    #[serde(rename = "privacy.save")]
    SavePrivacy { privacy: BrowserPrivacy },
    #[serde(rename = "extensions.list")]
    Extensions {},
    /// Shows the permissions before the person installs it.
    #[serde(rename = "extensions.inspect")]
    Inspect { from: String },
    #[serde(rename = "extensions.install")]
    Install {
        from: String,
        modes: Vec<BrowserMode>,
        /// The package of the other browser: a store address, or `adapt`.
        other: Option<String>,
    },
    /// Adds the missing browser to an installed extension.
    #[serde(rename = "extensions.pair")]
    Pair { id: String, other: String },
    #[serde(rename = "extensions.enable")]
    Enable { id: String, enabled: bool },
    #[serde(rename = "extensions.update")]
    Update { id: String },
    #[serde(rename = "extensions.remove")]
    RemoveExtension { id: String },
    #[serde(rename = "history.list")]
    History {
        find: Option<String>,
        before: Option<i64>,
        limit: u32,
    },
    #[serde(rename = "history.delete")]
    DeleteVisits { ids: Vec<String> },
    #[serde(rename = "history.clear")]
    ClearHistory { since: i64 },
}

fn id(text: &str, path: &str) -> Result<(), Issue> {
    len(text, 1, 200, path, "id")
}

impl Validate for LibraryCommand {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::Unlock { password } => len(password, 0, 1_000, path, "password"),
            Self::Password(change) => change.validate(path),
            Self::Logins { find } => opt_len(find, 0, 200, path, "find"),
            Self::SaveLogin { login } => login.validate("login"),
            Self::DeleteLogins { ids } | Self::DeleteVisits { ids } => {
                count(ids.len(), 1, IDS, path, "ids")?;
                strings(ids, IDS, 1, 200, path, "ids")
            }
            Self::Generate(options) => options.validate(path),
            Self::SaveProfile(draft) => draft.validate(path),
            Self::SaveContact { contact } => contact.validate("contact"),
            Self::SavePrivacy { privacy } => privacy.validate("privacy"),
            Self::Inspect { from } => len(from, 1, FROM, path, "from"),
            Self::Install { from, modes, other } => {
                len(from, 1, FROM, path, "from")?;
                count(modes.len(), 1, 2, path, "modes")?;
                opt_len(other, 1, FROM, path, "other")
            }
            Self::Pair { id: pair, other } => {
                id(pair, path)?;
                len(other, 1, FROM, path, "other")
            }
            Self::History { find, limit, .. } => {
                opt_len(find, 0, 200, path, "find")?;
                range((*limit).into(), 1.0, 500.0, path, "limit")
            }
            Self::Reveal { id: known, .. }
            | Self::DeleteProfile { id: known }
            | Self::DeleteContact { id: known }
            | Self::Enable { id: known, .. }
            | Self::Update { id: known }
            | Self::RemoveExtension { id: known } => id(known, path),
            Self::VaultState {}
            | Self::Lock {}
            | Self::Profiles {}
            | Self::Contacts {}
            | Self::Privacy {}
            | Self::Extensions {}
            | Self::ClearHistory { .. } => Ok(()),
        }
    }
}

parsed!(LibraryCommand);

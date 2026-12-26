//! What the agent browser keeps for the person, as the window sees it. Only the window sends the
//! library commands; no tool of the agent reaches them.

use fl_proto::check::{join, len, opt_len, range, strings, trimmed};
use fl_proto::{Issue, Validate, parsed, str_enum};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// The profile that always exists.
pub const MAIN_PROFILE: &str = "main";

str_enum!(
    /// Whether the agent may use a login: ask in every chat, always on this site, or never.
    LoginUse { Ask = "ask", Always = "always", Never = "never" }
);

/// A login as lists show it. Secrets are fetched one by one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginItem {
    pub id: String,
    pub title: String,
    pub sites: Vec<String>,
    pub username: String,
    pub has_password: bool,
    pub has_code: bool,
    pub has_notes: bool,
    pub has_previous: bool,
    pub passkeys: usize,
    /// The only profile it is used in; absent for every profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(rename = "use")]
    pub use_: LoginUse,
    /// Easy to guess.
    pub weak: bool,
    /// Another login has the same password.
    pub reused: bool,
    pub created_at: i64,
    pub changed_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginDraft {
    /// Absent makes a new login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    pub sites: Vec<String>,
    pub username: String,
    /// Absent or empty keeps what is stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// An `otpauth://` address or the plain key a site shows; an empty text removes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(rename = "use")]
    pub use_: LoginUse,
}

impl Validate for LoginDraft {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.id, 1, 200, path, "id")?;
        len(&self.title, 0, 200, path, "title")?;
        strings(&self.sites, 50, 1, 253, path, "sites")?;
        len(&self.username, 0, 500, path, "username")?;
        opt_len(&self.password, 0, 5_000, path, "password")?;
        opt_len(&self.code, 0, 5_000, path, "code")?;
        opt_len(&self.notes, 0, 20_000, path, "notes")?;
        opt_len(&self.profile, 1, 200, path, "profile")
    }
}

str_enum!(
    /// A secret of a login that the person asks to see.
    LoginSecretKind { Password = "password", Code = "code", Notes = "notes", Previous = "previous" }
);

/// The one secret asked for. A code also says when it changes, in epoch milliseconds, and how many
/// seconds it lasts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginSecret {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<u32>,
}

/// What a generated password is made of.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PasswordOptions {
    /// Characters from 8 to 128, or with `words` the number of words from 3 to 12.
    pub length: u32,
    pub digits: bool,
    pub symbols: bool,
    pub words: bool,
}

impl Validate for PasswordOptions {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        range(self.length.into(), 3.0, 128.0, path, "length")
    }
}

/// Sign-ins kept apart, so that two accounts of one site can both stay signed in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserProfile {
    pub id: String,
    /// Empty for the main one.
    pub name: String,
    /// How many sites it has sign-ins for.
    pub sites: usize,
}

str_enum!(
    /// Fields named after the HTML autocomplete tokens they fill.
    ContactField {
        Name = "name", GivenName = "given-name", FamilyName = "family-name", Email = "email",
        Tel = "tel", Organization = "organization", StreetAddress = "street-address",
        AddressLine2 = "address-line2", AddressLevel2 = "address-level2",
        AddressLevel1 = "address-level1", PostalCode = "postal-code", Country = "country",
    }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    /// Short and unique, such as `home` or `work`; placeholders carry it.
    pub label: String,
    pub fields: IndexMap<ContactField, String>,
    /// Further addresses to be reached at. They are never used to sign in.
    pub emails: Vec<String>,
    pub phones: Vec<String>,
}

impl Validate for Contact {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 200, path, "id")?;
        len(&self.label, 1, 40, path, "label")?;
        for (field, value) in &self.fields {
            len(value, 0, 500, &join(path, "fields"), field.as_str())?;
        }
        strings(&self.emails, 20, 0, 320, path, "emails")?;
        strings(&self.phones, 20, 0, 40, path, "phones")
    }
}

/// What the model sees as a placeholder. Passwords and codes always are, so they are not here.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserPrivacy {
    pub hide_usernames: bool,
    pub hide_emails: bool,
    pub hide_contacts: bool,
    /// How long visits are kept; 0 keeps none.
    pub history_days: u32,
}

impl Default for BrowserPrivacy {
    fn default() -> Self {
        Self {
            hide_usernames: true,
            hide_emails: false,
            hide_contacts: true,
            history_days: 90,
        }
    }
}

impl Validate for BrowserPrivacy {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        range(self.history_days.into(), 0.0, 3_650.0, path, "historyDays")
    }
}

str_enum!(
    /// Where the key of the vault is: the keychain of the system, a private file when there is
    /// none, or a password of the person.
    VaultKey { Keychain = "keychain", File = "file", Password = "password" }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultState {
    pub key: VaultKey,
    pub locked: bool,
    pub lock_after_minutes: u32,
}

/// Sets, changes or removes (`next` empty) the password that locks the vault.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultPassword {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    pub next: String,
    pub lock_after_minutes: u32,
}

impl Validate for VaultPassword {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.current, 0, 1_000, path, "current")?;
        len(&self.next, 0, 1_000, path, "next")?;
        range(
            self.lock_after_minutes.into(),
            0.0,
            1_440.0,
            path,
            "lockAfterMinutes",
        )
    }
}

str_enum!(VisitBy { Agent = "agent", Person = "person" });

/// A page the agent browser visited.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    pub id: String,
    pub at: i64,
    pub url: String,
    pub title: String,
    pub session_id: String,
    pub by: VisitBy,
}

impl Validate for Visit {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 200, path, "id")?;
        len(&self.session_id, 1, 200, path, "sessionId")
    }
}

str_enum!(
    /// `blocked`: that browser lets no other program read them, so only a file works.
    LoginAccess { Ready = "ready", Blocked = "blocked" }
);

/// A profile of a browser installed on this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginSource {
    pub id: String,
    pub browser: String,
    pub profile: String,
    /// When its sign-ins last changed: two profiles can have the same name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_at: Option<i64>,
    pub cookies: LoginAccess,
    pub passwords: LoginAccess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginSite {
    pub site: String,
    pub cookies: usize,
    pub passwords: usize,
}

str_enum!(LoginKind { Cookies = "cookies", Passwords = "passwords" });

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginImportResult {
    pub sites: usize,
    pub cookies: usize,
    pub passwords: usize,
    /// Entries the other browser keeps under a key this program cannot use.
    pub unreadable: usize,
}

/// A profile to rename, or without an id a new one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
}

impl Validate for ProfileDraft {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.id, 1, 200, path, "id")?;
        trimmed(&mut self.name, 1, 40, path, "name")
    }
}

parsed!(
    LoginDraft,
    PasswordOptions,
    Contact,
    BrowserPrivacy,
    VaultPassword,
    Visit,
    ProfileDraft
);

//! What the vault file holds once it is decrypted.

use fl_proto_services::browser::{BrowserPrivacy, Contact, LoginUse};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::cookie::StoredCookie;
use crate::totp::Totp;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct StorageItem {
    pub origin: String,
    pub name: String,
    pub value: String,
}

/// The sign-ins of one profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Jar {
    pub cookies: Vec<StoredCookie>,
    pub storage: Vec<StorageItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Passkey {
    pub credential_id: String,
    pub rp_id: String,
    pub user_handle: String,
    pub user_name: String,
    /// PKCS#8 of an ES256 key, base64.
    pub private_key: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Item {
    pub id: String,
    pub title: String,
    pub sites: Vec<String>,
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub notes: String,
    #[serde(rename = "use")]
    pub use_: LoginUse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totp: Option<Totp>,
    /// The only profile it is used in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Earlier passwords, newest first.
    pub previous: Vec<String>,
    pub passkeys: Vec<Passkey>,
    pub created_at: i64,
    pub changed_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Profile {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub jar: Jar,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct VaultData {
    /// The sign-ins of the main profile.
    #[serde(flatten)]
    pub main: Jar,
    /// The person has answered the first offer to import logins.
    pub offered: bool,
    pub items: Vec<Item>,
    pub contacts: Vec<Contact>,
    pub privacy: BrowserPrivacy,
    /// Profiles besides the main one.
    #[serde(default)]
    pub profiles: Vec<Profile>,
    /// The profile each project used last; absent is the main one.
    #[serde(default)]
    pub projects: IndexMap<String, String>,
}

/// The unencrypted file of the first version.
#[derive(Deserialize)]
pub(crate) struct PlainFile {
    pub cookies: Vec<StoredCookie>,
    pub passwords: Vec<PlainPassword>,
    pub storage: Vec<StorageItem>,
    pub offered: bool,
}

#[derive(Deserialize)]
pub(crate) struct PlainPassword {
    pub site: String,
    pub username: String,
    pub password: String,
}

//! What the agent browser keeps for the person: logins, profiles, contacts and visited pages, and
//! how the person's own values stay out of what a model reads.

mod cbor;
mod cookie;
mod crypto;
mod csv;
mod data;
mod generate;
mod health;
mod history;
mod host;
mod import;
mod installed;
mod items;
mod key_store;
mod library;
mod mask;
mod passkeys;
mod password_file;
mod private;
mod profiles;
mod seal;
mod session_state;
mod sites;
mod store;
mod totp;

pub use cookie::{LocalStorageItem, OriginStorage, SameSite, StorageState, StoredCookie};
pub use generate::generate_password;
pub use history::{History, HistoryDays, VisitQuery};
pub use host::{HelperCall, Host, ReadVariable, RunHelper, System};
pub use import::{ImportRequest, import_logins, import_password_file, login_sites, login_sources};
pub use installed::{BrowserLookup, find_browser, installed_browser};
pub use items::{ImportedPassword, SavedPassword, UsableLogin, UsablePasskey};
pub use library::Library;
pub use mask::{Written, mask_written, password_forms};
pub use passkeys::{INVALID_STATE_ERROR, NOT_ALLOWED_ERROR, NOT_SUPPORTED_ERROR, SECURITY_ERROR};
pub use private::{
    Known, NamedLogin, Placeholder, PlaceholderKind, PrivateData, PrivateSource, SecretKind,
    placeholders, remember_secret,
};
pub use sites::{host_of, host_of_url, is_under};
pub use store::VAULT_LOCKED;

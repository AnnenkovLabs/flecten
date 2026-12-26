//! Cookies and local storage as a browser takes and gives them.

use fl_base::json::js_f64;
use fl_base::utf16;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The latest expiry that Playwright accepts.
const MAX_EXPIRES: f64 = 253_402_300_799.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SameSite {
    Strict,
    Lax,
    None,
}

impl SameSite {
    /// The number other browsers store.
    pub(crate) fn from_stored(value: Option<i64>) -> Self {
        match value {
            Some(0) => Self::None,
            Some(2) => Self::Strict,
            _ => Self::Lax,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// Epoch seconds, -1 for a session cookie.
    #[serde(serialize_with = "js_f64")]
    pub expires: f64,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: SameSite,
    /// Set by a browser. Such a cookie means different things to Chromium and Firefox, so the vault
    /// keeps none.
    #[serde(default, skip_serializing)]
    pub partition_key: Option<Value>,
}

impl StoredCookie {
    pub(crate) fn is_partitioned(&self) -> bool {
        match &self.partition_key {
            Some(Value::String(key)) => !key.is_empty(),
            Some(Value::Null | Value::Bool(false)) | None => false,
            Some(_) => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalStorageItem {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginStorage {
    pub origin: String,
    pub local_storage: Vec<LocalStorageItem>,
}

/// The sign-ins a browser starts with and what comes back from it: `storageState` of Playwright.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StorageState {
    pub cookies: Vec<StoredCookie>,
    pub origins: Vec<OriginStorage>,
}

pub(crate) fn is_expired(expires: f64) -> bool {
    expires != -1.0 && expires <= fl_base::time::now_ms() as f64 / 1000.0
}

/// One cookie a browser refuses fails the whole new context, so what another browser stored is
/// brought inside the rules: oversized entries are dropped, insecure `None` becomes `Lax`.
pub(crate) fn usable_cookie(mut cookie: StoredCookie) -> Option<StoredCookie> {
    let is_too_large = utf16::len(&cookie.name) + utf16::len(&cookie.value) > 4096;
    if is_too_large || cookie.domain.is_empty() || !cookie.path.starts_with('/') {
        return None;
    }
    cookie.expires = cookie.expires.min(MAX_EXPIRES);
    if cookie.same_site == SameSite::None && !cookie.secure {
        cookie.same_site = SameSite::Lax;
    }
    Some(cookie)
}

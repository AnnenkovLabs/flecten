//! Extensions of the agent browser, as the window sees them.

use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

str_enum!(
    /// `browse` is Camoufox (Firefox), `devtools` is Chrome.
    BrowserMode { Browse = "browse", Devtools = "devtools" }
);

str_enum!(ExtensionSource {
    ChromeWebStore = "chrome-web-store", FirefoxAddOns = "firefox-add-ons", Folder = "folder",
});

str_enum!(
    /// `adapted`: the other browser's package with a changed manifest, so parts of it may not work.
    ExtensionMatch { Original = "original", Store = "store", Adapted = "adapted" }
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionPermission {
    /// The manifest's name for it, or `sites` for reading and changing data on websites.
    pub id: String,
    /// For `sites`: the first of them; absent when it is every site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sites: Option<Vec<String>>,
    /// How many further sites there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<usize>,
}

/// One extension's package for one browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionBuild {
    pub mode: BrowserMode,
    pub source: ExtensionSource,
    #[serde(rename = "match")]
    pub match_: ExtensionMatch,
    pub from: String,
    pub version: String,
    /// Takes effect once that browser starts again.
    pub pending: bool,
    pub permissions: Vec<ExtensionPermission>,
    /// Added by an update; the extension stays off until the person turns it on again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_permissions: Option<Vec<ExtensionPermission>>,
    pub has_popup: bool,
    pub has_options: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserExtension {
    pub id: String,
    pub name: String,
    pub description: String,
    /// For both browsers at once.
    pub enabled: bool,
    /// At most one for each browser.
    pub builds: Vec<ExtensionBuild>,
    /// PNG or SVG as a data address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionCandidate {
    pub from: String,
    pub name: String,
    pub author: String,
    pub users: u64,
}

/// What an address would install, and what there is for the other browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionOffer {
    /// Holds both builds when the pair is certain.
    pub extension: BrowserExtension,
    /// Otherwise: similar ones from the other store, for the person to choose from.
    pub candidates: Vec<ExtensionCandidate>,
    /// The package can also be changed to run in the other browser.
    pub adaptable: bool,
}

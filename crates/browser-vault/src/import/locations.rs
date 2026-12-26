//! Where the browsers of each system keep their profiles.

use std::path::PathBuf;

use crate::host::{Host, System};

pub(super) struct Browser {
    key: &'static str,
    name: &'static str,
    /// Linux folders: the first is under the config folder (`@`) or home, the rest are Flatpak and
    /// Snap.
    linux: &'static [&'static str],
    /// Under `Library/Application Support`.
    mac: &'static str,
    windows: Windows,
    /// Chromium: `application` of the Linux keyring entry and the name of its "Safe Storage".
    pub secret: Option<(&'static str, &'static str)>,
}

/// Under the local or the roaming application data.
enum Windows {
    Local(&'static str),
    Roaming(&'static str),
}

impl Browser {
    pub fn is_firefox(&self) -> bool {
        self.secret.is_none()
    }
}

const BROWSERS: [Browser; 11] = [
    Browser {
        key: "chrome",
        name: "Google Chrome",
        linux: &[
            "@google-chrome",
            ".var/app/com.google.Chrome/config/google-chrome",
        ],
        mac: "Google/Chrome",
        windows: Windows::Local("Google/Chrome/User Data"),
        secret: Some(("chrome", "Chrome")),
    },
    Browser {
        key: "chromium",
        name: "Chromium",
        linux: &[
            "@chromium",
            ".var/app/org.chromium.Chromium/config/chromium",
            "snap/chromium/common/chromium",
        ],
        mac: "Chromium",
        windows: Windows::Local("Chromium/User Data"),
        secret: Some(("chromium", "Chromium")),
    },
    Browser {
        key: "edge",
        name: "Microsoft Edge",
        linux: &[
            "@microsoft-edge",
            ".var/app/com.microsoft.Edge/config/microsoft-edge",
        ],
        mac: "Microsoft Edge",
        windows: Windows::Local("Microsoft/Edge/User Data"),
        secret: Some(("chromium", "Microsoft Edge")),
    },
    Browser {
        key: "brave",
        name: "Brave",
        linux: &[
            "@BraveSoftware/Brave-Browser",
            ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
            "snap/brave/current/.config/BraveSoftware/Brave-Browser",
        ],
        mac: "BraveSoftware/Brave-Browser",
        windows: Windows::Local("BraveSoftware/Brave-Browser/User Data"),
        secret: Some(("brave", "Brave")),
    },
    Browser {
        key: "vivaldi",
        name: "Vivaldi",
        linux: &["@vivaldi", ".var/app/com.vivaldi.Vivaldi/config/vivaldi"],
        mac: "Vivaldi",
        windows: Windows::Local("Vivaldi/User Data"),
        secret: Some(("chrome", "Vivaldi")),
    },
    Browser {
        key: "opera",
        name: "Opera",
        linux: &[
            "@opera",
            ".var/app/com.opera.Opera/config/opera",
            "snap/opera/current/.config/opera",
        ],
        mac: "com.operasoftware.Opera",
        windows: Windows::Roaming("Opera Software/Opera Stable"),
        secret: Some(("chromium", "Opera")),
    },
    Browser {
        key: "arc",
        name: "Arc",
        linux: &[],
        mac: "Arc/User Data",
        windows: Windows::Local(
            "Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc/User Data",
        ),
        secret: Some(("chromium", "Arc")),
    },
    Browser {
        key: "firefox",
        name: "Firefox",
        linux: &[
            ".mozilla/firefox",
            "@mozilla/firefox",
            ".var/app/org.mozilla.firefox/.mozilla/firefox",
            ".var/app/org.mozilla.firefox/config/mozilla/firefox",
            "snap/firefox/common/.mozilla/firefox",
        ],
        mac: "Firefox",
        windows: Windows::Roaming("Mozilla/Firefox"),
        secret: None,
    },
    Browser {
        key: "zen",
        name: "Zen",
        linux: &[".zen", "@zen", ".var/app/app.zen_browser.zen/.zen"],
        mac: "zen",
        windows: Windows::Roaming("zen"),
        secret: None,
    },
    Browser {
        key: "librewolf",
        name: "LibreWolf",
        linux: &[
            ".librewolf",
            ".var/app/io.gitlab.librewolf-community/.librewolf",
        ],
        mac: "librewolf",
        windows: Windows::Roaming("librewolf"),
        secret: None,
    },
    Browser {
        key: "waterfox",
        name: "Waterfox",
        linux: &[".waterfox", ".var/app/net.waterfox.waterfox/.waterfox"],
        mac: "Waterfox",
        windows: Windows::Roaming("Waterfox"),
        secret: None,
    },
];

/// A folder with the profiles of one browser.
pub(super) struct Root {
    pub browser: &'static Browser,
    /// The stable part of the id of a source.
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
}

/// Every folder where one of these browsers keeps its profiles on this system.
pub(super) fn browser_roots(host: &Host) -> Vec<Root> {
    BROWSERS
        .iter()
        .flat_map(|browser| roots_of(browser, host))
        .collect()
}

fn roots_of(browser: &'static Browser, host: &Host) -> Vec<Root> {
    let root = |dir: PathBuf, index: usize, suffix: &str| Root {
        browser,
        id: format!("{}:{index}", browser.key),
        name: format!("{}{suffix}", browser.name),
        dir,
    };
    let data = |name: &str, usual: &str| {
        (host.env)(name).map_or_else(|| host.home.join(usual), PathBuf::from)
    };
    match host.system {
        System::MacOs => {
            let support = host.home.join("Library/Application Support");
            vec![root(support.join(browser.mac), 0, "")]
        }
        System::Windows => {
            let dir = match browser.windows {
                Windows::Local(path) => data("LOCALAPPDATA", "AppData/Local").join(path),
                Windows::Roaming(path) => data("APPDATA", "AppData/Roaming").join(path),
            };
            vec![root(dir, 0, "")]
        }
        System::Linux => {
            let config = host.variable("XDG_CONFIG_HOME");
            let config = config.map_or_else(|| host.home.join(".config"), PathBuf::from);
            let found = browser.linux.iter().enumerate().map(|(index, path)| {
                let suffix = match path.split('/').next() {
                    Some(".var") => " (Flatpak)",
                    Some("snap") => " (Snap)",
                    _ => "",
                };
                let dir = match path.strip_prefix('@') {
                    Some(path) => config.join(path),
                    None => host.home.join(path),
                };
                root(dir, index, suffix)
            });
            found.collect()
        }
    }
}

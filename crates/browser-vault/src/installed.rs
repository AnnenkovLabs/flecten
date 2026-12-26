//! A Chromium-based browser that this machine already has.

use std::path::{Path, PathBuf};

use crate::host::System;

const NAMES: [&str; 8] = [
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "microsoft-edge-stable",
    "microsoft-edge",
    "brave-browser",
    "brave",
];

const MAC_APPS: [&str; 4] = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
];

const WINDOWS_APPS: [&str; 4] = [
    r"Google\Chrome\Application\chrome.exe",
    r"Chromium\Application\chrome.exe",
    r"Microsoft\Edge\Application\msedge.exe",
    r"BraveSoftware\Brave-Browser\Application\brave.exe",
];
const WINDOWS_ROOTS: [&str; 3] = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"];

/// The computer to look on.
pub struct BrowserLookup<'a> {
    pub system: System,
    /// The program of this name on the search path.
    pub which: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub exists: &'a dyn Fn(&Path) -> bool,
    pub env: &'a dyn Fn(&str) -> Option<String>,
}

/// The browser of this machine. Nothing is ever downloaded.
pub fn installed_browser() -> Option<PathBuf> {
    find_browser(&BrowserLookup {
        system: System::current(),
        which: &fl_base::env::which,
        exists: &Path::exists,
        env: &fl_base::env::text,
    })
}

pub fn find_browser(lookup: &BrowserLookup) -> Option<PathBuf> {
    let apps: Vec<PathBuf> = match lookup.system {
        System::Linux => Vec::new(),
        System::MacOs => MAC_APPS.map(PathBuf::from).to_vec(),
        System::Windows => {
            let roots: Vec<String> = WINDOWS_ROOTS
                .iter()
                .filter_map(|name| (lookup.env)(name))
                .collect();
            let paths = |app| {
                roots
                    .iter()
                    .map(move |root| format!(r"{}\{app}", root.trim_end_matches('\\')).into())
            };
            WINDOWS_APPS.into_iter().flat_map(paths).collect()
        }
    };
    let app = apps.into_iter().find(|path| (lookup.exists)(path));
    app.or_else(|| NAMES.iter().find_map(|name| (lookup.which)(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(system: System, program: Option<&str>, exists: fn(&str) -> bool) -> Option<String> {
        let found = find_browser(&BrowserLookup {
            system,
            which: &|name| (Some(name) == program).then(|| format!("/usr/bin/{name}").into()),
            exists: &|path| path.to_str().is_some_and(exists),
            env: &|name| (name == "ProgramFiles").then(|| r"C:\Program Files".to_owned()),
        });
        found.map(|path| path.to_str().unwrap().to_owned())
    }

    #[test]
    fn the_browser_is_one_the_machine_already_has() {
        let linux = find(System::Linux, Some("chromium"), |_| false);
        assert_eq!(linux.as_deref(), Some("/usr/bin/chromium"));
        let mac = find(System::MacOs, None, |path| path.contains("Edge"));
        assert!(mac.unwrap().contains("Microsoft Edge"));
        let windows = find(System::Windows, None, |path| path.ends_with("chrome.exe"));
        assert_eq!(
            windows.as_deref(),
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe")
        );
        assert_eq!(find(System::Linux, None, |_| true), None);
    }
}

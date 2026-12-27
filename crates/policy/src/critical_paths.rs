//! The places of a computer that a line of Lines never touches.

use std::collections::HashSet;

/// The system whose places are meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    /// The one this program runs on.
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// Places that keep credentials or that programs of the system stand on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CriticalPaths {
    /// No read and no write, whatever any rule, mode or grant says.
    pub closed: Vec<String>,
    /// Programs must read these, nobody may change them.
    pub read_only: Vec<String>,
    /// Temporary places inside a read-only area that stay writable.
    pub writable: Vec<String>,
}

/// Whose computer it is.
pub struct CriticalPathInput<'a> {
    pub platform: Platform,
    pub home: &'a str,
    /// Reads a variable of the environment.
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// The profile of the product: its credentials and remote state are closed.
    pub profile: Option<&'a str>,
}

const HOME_CLOSED: [&str; 24] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".config/gcloud",
    ".config/flamewake.env",
    ".password-store",
    ".netrc",
    ".git-credentials",
    ".pypirc",
    ".vault-token",
    ".bitcoin",
    ".ethereum",
    ".electrum",
    ".config/solana",
    ".bash_history",
    ".zsh_history",
    ".local/share/fish/fish_history",
    ".psql_history",
    ".mysql_history",
    ".python_history",
    ".node_repl_history",
    // The vault, cookies and history of the agent browser.
    ".flecten/browser",
];
const HOME_READ_ONLY: [&str; 13] = [
    ".npmrc",
    ".docker/config.json",
    ".config/gh",
    ".cargo/credentials.toml",
    ".gitconfig",
    ".config/git",
    ".profile",
    ".bashrc",
    ".bash_profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".config/fish",
];
/// The settings hold the addresses, headers and sometimes keys of own providers.
const PROFILE_CLOSED: [&str; 7] = [
    "secrets.json",
    "flecten.config.json",
    "liquid.config.json",
    "remote",
    "link",
    "flectend.json",
    // The sites the agent browser is signed in to.
    "browser",
];

const LINUX_CLOSED: [&str; 10] = [
    "/root",
    "/etc/shadow",
    "/etc/shadow-",
    "/etc/gshadow",
    "/etc/gshadow-",
    "/etc/sudoers",
    "/etc/sudoers.d",
    "/etc/ssl/private",
    "/var/lib/sss",
    "/var/spool/cron",
];
const LINUX_HOME_CLOSED: [&str; 34] = [
    ".local/share/keyrings",
    ".local/share/kwalletd",
    ".local/share/TelegramDesktop",
    ".mozilla",
    ".zen",
    ".thunderbird",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".config/microsoft-edge",
    ".config/vivaldi",
    ".config/opera",
    ".config/1Password",
    ".config/Bitwarden",
    ".config/Signal",
    ".var/app/org.mozilla.firefox",
    ".var/app/org.mozilla.Thunderbird",
    ".var/app/com.google.Chrome",
    ".var/app/org.chromium.Chromium",
    ".var/app/com.brave.Browser",
    ".var/app/com.microsoft.Edge",
    ".var/app/com.vivaldi.Vivaldi",
    ".var/app/com.opera.Opera",
    ".var/app/com.bitwarden.desktop",
    ".var/app/org.signal.Signal",
    ".var/app/org.telegram.desktop",
    "snap/firefox",
    "snap/chromium",
    "snap/brave",
    "snap/opera",
    "snap/thunderbird",
    "snap/bitwarden",
    "snap/signal-desktop",
    "snap/telegram-desktop",
];
const LINUX_READ_ONLY: [&str; 15] = [
    "/boot", "/efi", "/etc", "/usr", "/bin", "/sbin", "/lib", "/lib64", "/opt", "/nix", "/var",
    "/sys", "/proc", "/dev", "/run",
];
const LINUX_HOME_READ_ONLY: [&str; 3] = [
    ".config/autostart",
    ".config/systemd",
    ".local/share/systemd",
];

const MAC_CLOSED: [&str; 3] = ["/private/var/root", "/private/var/db", "/Library/Keychains"];
const MAC_HOME_CLOSED: [&str; 22] = [
    "Library/Keychains",
    "Library/Safari",
    "Library/Cookies",
    "Library/Messages",
    "Library/Mail",
    "Library/Accounts",
    "Library/Mobile Documents/com~apple~Passwords",
    "Library/Containers/com.apple.Safari",
    "Library/Group Containers/2BUA8C4S2C.com.1password",
    "Library/Group Containers/6N38VWS5BX.ru.keepcoder.Telegram",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Chromium",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/Vivaldi",
    "Library/Application Support/Firefox",
    "Library/Application Support/Arc",
    "Library/Application Support/1Password",
    "Library/Application Support/Bitwarden",
    "Library/Application Support/Signal",
    "Library/Application Support/Telegram Desktop",
    "Library/Application Support/com.apple.TCC",
];
const MAC_READ_ONLY: [&str; 10] = [
    "/System",
    "/Library",
    "/Applications",
    "/usr",
    "/bin",
    "/sbin",
    "/opt",
    "/private/etc",
    "/private/var",
    "/dev",
];
const MAC_HOME_READ_ONLY: [&str; 2] = ["Library/LaunchAgents", "Library/Preferences"];

/// Keys and credentials that Windows keeps in both folders of application data.
const WINDOWS_VAULTS: [&str; 4] = [
    "Microsoft/Credentials",
    "Microsoft/Protect",
    "Microsoft/Crypto",
    "Microsoft/Vault",
];

/// The places a line never touches, and the system places it may read but not change.
pub fn critical_paths(input: &CriticalPathInput) -> CriticalPaths {
    let mut paths = match input.platform {
        Platform::Linux => linux(input),
        Platform::MacOs => macos(input),
        Platform::Windows => windows(input),
    };
    paths
        .closed
        .extend(input.under(Some(input.home), &HOME_CLOSED));
    paths
        .closed
        .extend(input.under(input.profile, &PROFILE_CLOSED));
    for list in [&mut paths.closed, &mut paths.read_only] {
        let mut seen = HashSet::new();
        list.retain(|path| seen.insert(path.clone()));
    }
    paths
}

/// Sockets that give whoever may write to them control over the computer.
const CONTROL_SOCKETS: [&str; 7] = [
    "/run/docker.sock",
    "/run/podman/podman.sock",
    "/run/containerd/containerd.sock",
    "/run/libvirt/libvirt-sock",
    "/run/incus/unix.socket",
    "/var/lib/incus/unix.socket",
    "/var/snap/lxd/common/lxd/unix.socket",
];

/// What the commands of a chat do not see until the person opens it: credentials below the home
/// folder and the profile, the session bus and the sockets that control the computer. System places
/// are left out: the person has no right to read those anyway.
pub fn chat_closed_paths(input: &CriticalPathInput) -> Vec<String> {
    let mut closed = input.home(&HOME_CLOSED);
    closed.extend(input.home(&[".config/gh"]));
    closed.extend(input.under(input.profile, &PROFILE_CLOSED));
    match input.platform {
        Platform::Linux => {
            closed.extend(input.home(&LINUX_HOME_CLOSED));
            closed.push("/run/user".to_owned());
            closed.extend(absolute(&CONTROL_SOCKETS));
        }
        Platform::MacOs => closed.extend(input.home(&MAC_HOME_CLOSED)),
        Platform::Windows => {}
    }
    closed
}

impl CriticalPathInput<'_> {
    /// `names` below a folder, or nothing without one.
    fn under(&self, root: Option<&str>, names: &[&str]) -> Vec<String> {
        let Some(root) = root.filter(|root| !root.is_empty()) else {
            return Vec::new();
        };
        let separator = if self.platform == Platform::Windows {
            "\\"
        } else {
            "/"
        };
        let root = root.trim_end_matches(separator);
        let join = |name: &&str| format!("{root}{separator}{}", name.replace('/', separator));
        names.iter().map(join).collect()
    }

    fn home(&self, names: &[&str]) -> Vec<String> {
        self.under(Some(self.home), names)
    }

    fn variable(&self, name: &str) -> Option<String> {
        (self.env)(name).filter(|value| !value.is_empty())
    }
}

fn absolute(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

fn linux(input: &CriticalPathInput) -> CriticalPaths {
    CriticalPaths {
        closed: [absolute(&LINUX_CLOSED), input.home(&LINUX_HOME_CLOSED)].concat(),
        read_only: [
            absolute(&LINUX_READ_ONLY),
            input.home(&HOME_READ_ONLY),
            input.home(&LINUX_HOME_READ_ONLY),
        ]
        .concat(),
        writable: absolute(&["/var/tmp"]),
    }
}

fn macos(input: &CriticalPathInput) -> CriticalPaths {
    let temporary = input.variable("TMPDIR").into_iter();
    CriticalPaths {
        closed: [absolute(&MAC_CLOSED), input.home(&MAC_HOME_CLOSED)].concat(),
        read_only: [
            absolute(&MAC_READ_ONLY),
            input.home(&HOME_READ_ONLY),
            input.home(&MAC_HOME_READ_ONLY),
        ]
        .concat(),
        writable: temporary.chain(absolute(&["/private/tmp"])).collect(),
    }
}

fn windows(input: &CriticalPathInput) -> CriticalPaths {
    // Names of variables ignore case there, but a copied environment may not.
    let base = |name: &str| {
        input
            .variable(name)
            .or_else(|| input.variable(&name.to_uppercase()))
    };
    let system_root = base("SystemRoot");
    let system_drive = base("SystemDrive");
    let program_data = base("ProgramData");
    let app_data = base("APPDATA");
    let local = base("LOCALAPPDATA");
    let under = |root: &Option<String>, names: &[&str]| input.under(root.as_deref(), names);
    CriticalPaths {
        closed: [
            under(&system_root, &["System32/config", "NTDS"]),
            under(&system_drive, &["System Volume Information", "Recovery"]),
            under(&program_data, &["Microsoft/Crypto"]),
            under(&app_data, &WINDOWS_VAULTS),
            under(
                &app_data,
                &[
                    "Mozilla",
                    "Opera Software",
                    "Bitwarden",
                    "Signal",
                    "Telegram Desktop",
                ],
            ),
            under(&local, &WINDOWS_VAULTS),
            under(
                &local,
                &[
                    "Google/Chrome",
                    "Chromium",
                    "BraveSoftware",
                    "Microsoft/Edge",
                    "Vivaldi",
                    "1Password",
                ],
            ),
        ]
        .concat(),
        read_only: [
            [
                &system_root,
                &base("ProgramFiles"),
                &base("ProgramFiles(x86)"),
                &program_data,
            ]
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
            under(&system_drive, &["Boot", "EFI"]),
            under(
                &app_data,
                &["Microsoft/Windows/Start Menu/Programs/Startup"],
            ),
            under(
                &program_data,
                &["Microsoft/Windows/Start Menu/Programs/StartUp"],
            ),
            input.home(&HOME_READ_ONLY),
            input.home(&["Documents/PowerShell", "Documents/WindowsPowerShell"]),
        ]
        .concat(),
        writable: ["TEMP", "TMP"].into_iter().filter_map(base).collect(),
    }
}

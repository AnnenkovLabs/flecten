import { posix, win32 } from "node:path";

export interface CriticalPaths {
  /** No read and no write, whatever any rule, mode or grant says. */
  closed: string[];
  /** Programs must read these, nobody may change them. */
  readOnly: string[];
  /** Temporary places inside a read-only area that stay writable. */
  writable: string[];
}

export interface CriticalPathInput {
  platform: NodeJS.Platform;
  home: string;
  env: Record<string, string | undefined>;
  /** The Flecten profile: its credentials and remote state are closed. */
  profile?: string | undefined;
}

const HOME_CLOSED = [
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
  // The agent browser's vault, cookies and history.
  ".flecten/browser",
];
const HOME_READ_ONLY = [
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
const PROFILE_CLOSED = ["secrets.json", "remote", "link", "flectend.json", "browser"];

const LINUX_BROWSERS = [
  "google-chrome",
  "chromium",
  "BraveSoftware",
  "microsoft-edge",
  "vivaldi",
  "opera",
];
const LINUX_VAULTS = ["1Password", "Bitwarden", "Signal"];
const FLATPAK = [
  "org.mozilla.firefox",
  "org.mozilla.Thunderbird",
  "com.google.Chrome",
  "org.chromium.Chromium",
  "com.brave.Browser",
  "com.microsoft.Edge",
  "com.vivaldi.Vivaldi",
  "com.opera.Opera",
  "com.bitwarden.desktop",
  "org.signal.Signal",
  "org.telegram.desktop",
];
const SNAP = [
  "firefox",
  "chromium",
  "brave",
  "opera",
  "thunderbird",
  "bitwarden",
  "signal-desktop",
  "telegram-desktop",
];

const MAC_LIBRARY_CLOSED = [
  "Keychains",
  "Safari",
  "Cookies",
  "Messages",
  "Mail",
  "Accounts",
  "Mobile Documents/com~apple~Passwords",
  "Containers/com.apple.Safari",
  "Group Containers/2BUA8C4S2C.com.1password",
  "Group Containers/6N38VWS5BX.ru.keepcoder.Telegram",
  ...[
    "Google/Chrome",
    "Chromium",
    "BraveSoftware",
    "Microsoft Edge",
    "Vivaldi",
    "Firefox",
    "Arc",
    "1Password",
    "Bitwarden",
    "Signal",
    "Telegram Desktop",
    "com.apple.TCC",
  ].map((name) => `Application Support/${name}`),
];

const unique = (paths: string[]) => [...new Set(paths)];

function linux({ home, profile }: CriticalPathInput): CriticalPaths {
  const { join } = posix;
  const config = (name: string) => join(home, ".config", name);
  return {
    closed: unique([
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
      ...HOME_CLOSED.map((path) => join(home, path)),
      join(home, ".local/share/keyrings"),
      join(home, ".local/share/kwalletd"),
      join(home, ".local/share/TelegramDesktop"),
      ...[".mozilla", ".zen", ".thunderbird"].map((path) => join(home, path)),
      ...[...LINUX_BROWSERS, ...LINUX_VAULTS].map(config),
      ...FLATPAK.map((id) => join(home, ".var/app", id)),
      ...SNAP.map((name) => join(home, "snap", name)),
      ...(profile ? PROFILE_CLOSED.map((path) => join(profile, path)) : []),
    ]),
    readOnly: unique([
      ...["/boot", "/efi", "/etc", "/usr", "/bin", "/sbin", "/lib", "/lib64", "/opt", "/nix"],
      ...["/var", "/sys", "/proc", "/dev", "/run"],
      ...HOME_READ_ONLY.map((path) => join(home, path)),
      join(home, ".config/autostart"),
      join(home, ".config/systemd"),
      join(home, ".local/share/systemd"),
    ]),
    writable: ["/var/tmp"],
  };
}

function macos({ home, env, profile }: CriticalPathInput): CriticalPaths {
  const { join } = posix;
  const library = (path: string) => join(home, "Library", path);
  return {
    closed: unique([
      "/private/var/root",
      "/private/var/db",
      "/Library/Keychains",
      ...HOME_CLOSED.map((path) => join(home, path)),
      ...MAC_LIBRARY_CLOSED.map(library),
      ...(profile ? PROFILE_CLOSED.map((path) => join(profile, path)) : []),
    ]),
    readOnly: unique([
      ...["/System", "/Library", "/Applications", "/usr", "/bin", "/sbin", "/opt"],
      ...["/private/etc", "/private/var", "/dev"],
      ...HOME_READ_ONLY.map((path) => join(home, path)),
      library("LaunchAgents"),
      library("Preferences"),
    ]),
    writable: [env.TMPDIR, "/private/tmp"].flatMap((path) => (path ? [path] : [])),
  };
}

function windows({ home, env, profile }: CriticalPathInput): CriticalPaths {
  const { join } = win32;
  const base = (name: string) => env[name] ?? env[name.toUpperCase()];
  const under = (root: string | undefined, paths: string[]) =>
    root ? paths.map((path) => join(root, path)) : [];
  const systemRoot = base("SystemRoot");
  const systemDrive = base("SystemDrive");
  const programData = base("ProgramData");
  const appData = base("APPDATA");
  const local = base("LOCALAPPDATA");
  const vaults = ["Credentials", "Protect", "Crypto", "Vault"].map((name) => `Microsoft\\${name}`);
  const documents = join(home, "Documents");
  return {
    closed: unique([
      ...under(systemRoot, ["System32\\config", "NTDS"]),
      ...under(systemDrive ? `${systemDrive}\\` : undefined, [
        "System Volume Information",
        "Recovery",
      ]),
      ...under(programData, ["Microsoft\\Crypto"]),
      ...under(appData, [
        ...vaults,
        "Mozilla",
        "Opera Software",
        "Bitwarden",
        "Signal",
        "Telegram Desktop",
      ]),
      ...under(local, [
        ...vaults,
        "Google\\Chrome",
        "Chromium",
        "BraveSoftware",
        "Microsoft\\Edge",
        "Vivaldi",
        "1Password",
      ]),
      ...HOME_CLOSED.map((path) => join(home, path)),
      ...(profile ? PROFILE_CLOSED.map((path) => join(profile, path)) : []),
    ]),
    readOnly: unique([
      ...[systemRoot, base("ProgramFiles"), base("ProgramFiles(x86)"), programData].flatMap(
        (path) => (path ? [path] : []),
      ),
      ...under(systemDrive ? `${systemDrive}\\` : undefined, ["Boot", "EFI"]),
      ...under(appData, ["Microsoft\\Windows\\Start Menu\\Programs\\Startup"]),
      ...under(programData, ["Microsoft\\Windows\\Start Menu\\Programs\\StartUp"]),
      join(documents, "PowerShell"),
      join(documents, "WindowsPowerShell"),
    ]),
    writable: [base("TEMP"), base("TMP")].flatMap((path) => (path ? [path] : [])),
  };
}

/** The places a line never touches, and the system places it may read but not change. */
export function criticalPaths(input: CriticalPathInput): CriticalPaths {
  if (input.platform === "darwin") return macos(input);
  if (input.platform === "win32") return windows(input);
  return linux(input);
}

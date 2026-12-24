import { t } from "../i18n.svelte";
import type { IconName } from "../icons";

export type SettingsSectionId =
  | "remote"
  | "computers"
  | "server"
  | "general"
  | "appearance"
  | "themes"
  | "models"
  | "providers"
  | "permissions"
  | "tools"
  | "history"
  | "schedule"
  | "dictionary"
  | "mcp"
  | "hooks"
  | "skills"
  | "about"
  | "modules"
  | "browser";

export interface SettingsSectionDefinition {
  id: SettingsSectionId;
  label: string;
  icon: IconName;
  fields: string[];
}

export const SETTINGS_SECTIONS: readonly SettingsSectionDefinition[] = [
  {
    id: "general",
    get label() {
      return t("General");
    },
    icon: "settings",
    get fields() {
      return [
        t("Sending"),
        "sendShortcut",
        t("Messages while working"),
        "followUpBehavior",
        t("Task recovery"),
        "autoResume",
        t("Concurrent tasks"),
        "maxConcurrent",
        t("Interface language"),
        t("English 简体中文 Português Español 日本語 Українська Русский"),
      ];
    },
  },
  {
    id: "appearance",
    get label() {
      return t("Appearance");
    },
    icon: "appearance",
    get fields() {
      return [
        t("Interface scale"),
        t("Workspace panels"),
        t("Side by side"),
        t("Task progress bar"),
        t("Tag icons"),
        t("Text scale"),
        t("HTML summary scale"),
        t("Chat width"),
        t("Code text size"),
        t("Terminal text size"),
      ];
    },
  },
  {
    id: "remote",
    get label() {
      return t("Remote access");
    },
    icon: "server",
    get fields() {
      return [
        t("Devices"),
        t("Pair a device"),
        "Cloudflare",
        "Tailscale",
        t("Notifications on this device"),
      ];
    },
  },
  {
    id: "computers",
    get label() {
      return t("Computers");
    },
    icon: "computer",
    get fields() {
      return [t("Add a computer"), t("With a link"), t("Over SSH"), t("Pairing code")];
    },
  },
  {
    id: "server",
    get label() {
      return t("Server");
    },
    icon: "server",
    get fields() {
      return [
        t("Server address"),
        t("Pairing code"),
        t("Connect"),
        t("Disconnect"),
        t("Projects the server can use"),
        t("Models on the server"),
        t("Projects on the server"),
        t("Move lines to the server"),
      ];
    },
  },
  {
    id: "themes",
    get label() {
      return t("Themes");
    },
    icon: "brush",
    get fields() {
      return [
        t("Themes"),
        t("Default"),
        t("Minimalism"),
        "Cursor",
        "Grok Build",
        "Obsidian Prism",
        t("Choose a theme"),
        t("Interface style"),
        t("Simplified"),
        t("Colors"),
        t("Accent"),
        t("Background"),
        t("Surface"),
        t("Sidebar"),
        t("Primary text"),
        t("Quick palettes"),
      ];
    },
  },
  {
    id: "models",
    get label() {
      return t("Models");
    },
    icon: "brain",
    get fields() {
      return [
        t("Main model"),
        t("Talker and Worker"),
        t("Subagent models"),
        t("Twin model"),
        "Twin",
        t("Small tasks"),
        t("Image understanding"),
        t("Image generation"),
        "reasoning",
        "smallTasks",
        "vision",
      ];
    },
  },
  {
    id: "providers",
    get label() {
      return t("Providers");
    },
    icon: "server",
    get fields() {
      return [
        t("Provider"),
        t("Model"),
        "Base URL",
        t("Key"),
        t("Protocol"),
        t("Web search"),
        t("AI search"),
        "Tavily",
        "Exa",
        "Perplexity",
        "Brave",
        "SearXNG",
        "DuckDuckGo",
      ];
    },
  },
  {
    id: "permissions",
    get label() {
      return t("Access");
    },
    icon: "key",
    get fields() {
      return [
        t("Permissions"),
        t("Access mode"),
        t("Agent"),
        t("Confirm changes"),
        t("Full access"),
        t("Saved rules"),
        t("Action permissions"),
        t("Destructive actions"),
        t("Approvals"),
        t("Sandbox"),
        t("Process isolation"),
        t("Network"),
        t("Blocked read paths"),
        t("Blocked write paths"),
        t("Environment variables"),
      ];
    },
  },
  {
    id: "tools",
    get label() {
      return t("Terminal and tools");
    },
    icon: "terminal",
    get fields() {
      return [
        "Shell",
        t("Shell"),
        t("Shell path"),
        "scrollback",
        "commandTimeoutMs",
        t("Background commands"),
        "notifyOnExit",
        t("Output limit in bytes"),
        "maxOutputBytes",
        t("Output line limit"),
        "maxOutputLines",
        t("bash timeout"),
        "bashTimeoutMs",
        t("Read limit"),
        "readLimitLines",
      ];
    },
  },
  {
    id: "schedule",
    get label() {
      return t("Schedule");
    },
    icon: "clock",
    get fields() {
      return [t("Run now"), "cron"];
    },
  },
  {
    id: "history",
    get label() {
      return t("History and rollback");
    },
    icon: "refresh",
    get fields() {
      return [
        t("File snapshots"),
        t("Command snapshots"),
        "checkpoints",
        t("Snapshot retention"),
        "maxAgeDays",
        t("Snapshot count"),
        "keep",
      ];
    },
  },
  {
    id: "dictionary",
    get label() {
      return t("Memory and dictionary");
    },
    icon: "brain",
    get fields() {
      return [
        t("Public dictionary"),
        t("Local dictionary"),
        t("Term"),
        t("Definition"),
        t("Other spellings, one per line"),
      ];
    },
  },
  {
    id: "browser",
    get label() {
      return t("Browser");
    },
    icon: "browser",
    get fields() {
      return [
        t("Passwords"),
        t("Contacts"),
        t("Extensions"),
        t("History"),
        t("Privacy"),
        t("Passkeys"),
        t("Lock with a password"),
      ];
    },
  },
  {
    id: "mcp",
    label: "MCP",
    icon: "attachment",
    get fields() {
      return [t("Servers"), t("Command"), t("Arguments"), t("Timeout"), t("Protocol")];
    },
  },
  {
    id: "hooks",
    get label() {
      return t("Hooks");
    },
    icon: "branch",
    get fields() {
      return [t("Events"), t("Command"), "Matcher", t("Timeout"), t("Block on failure")];
    },
  },
  {
    id: "skills",
    get label() {
      return t("Skills");
    },
    icon: "spark",
    get fields() {
      return [
        t("Skills"),
        t("Sources"),
        t("Shared folders"),
        t("Project folders"),
        "Claude",
        "agents",
        "Flecten",
        t("Diagnostics"),
      ];
    },
  },
  {
    id: "modules",
    get label() {
      return t("Modules");
    },
    icon: "layers",
    get fields() {
      return [
        t("Modules"),
        t("Marketplace"),
        t("Catalog sources"),
        t("Installation"),
        t("Trust"),
        t("Version"),
      ];
    },
  },
  {
    id: "about",
    get label() {
      return t("About");
    },
    icon: "mark",
    get fields() {
      return [
        t("Version"),
        t("Directory"),
        t("Secrets"),
        t("Diagnostics"),
        t("Report"),
        t("Telemetry"),
      ];
    },
  },
];

export type SettingsSearchMatch = SettingsSectionDefinition;

export function searchSettingsSections(query: string): SettingsSearchMatch[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return SETTINGS_SECTIONS.map((section) => ({
      id: section.id,
      label: section.label,
      icon: section.icon,
      fields: [],
    }));
  }
  const matches: SettingsSearchMatch[] = [];
  for (const section of SETTINGS_SECTIONS) {
    const fields = section.fields.filter((field) => field.toLowerCase().includes(needle));
    if (section.label.toLowerCase().includes(needle) || fields.length > 0) {
      matches.push({ id: section.id, label: section.label, icon: section.icon, fields });
    }
  }
  // A section named by the query comes before one that only has a matching field.
  const named = (match: SettingsSearchMatch) => match.label.toLowerCase().includes(needle);
  return matches.sort((a, b) => Number(named(b)) - Number(named(a)));
}

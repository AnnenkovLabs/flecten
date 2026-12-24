import type { ExtensionPermission } from "../../../shared/browser-library";
import type { Manifest } from "./manifest";

/**
 * What a manifest asks for, as data, and the runtime's English for it (the window has its own).
 * An empty text is not worth a line.
 */
export const WORDS: Record<string, string> = {
  activeTab: "Use the current tab when you click the extension",
  alarms: "",
  bookmarks: "Read and change your bookmarks",
  browsingData: "Delete browsing data",
  clipboardRead: "Read what you copied",
  clipboardWrite: "Change the clipboard",
  contentSettings: "Change what sites are allowed to do",
  contextMenus: "",
  menus: "",
  cookies: "Read and change cookies",
  debugger: "Debug pages, with full access to everything in them",
  declarativeNetRequest: "Block or change network requests",
  declarativeNetRequestFeedback: "See which requests it blocked",
  desktopCapture: "Record the screen",
  downloads: "Manage downloads",
  // Not a manifest name: `file:` patterns among the sites.
  files: "Read and change data on files on this computer",
  fontSettings: "Change font settings",
  geolocation: "Know your location",
  history: "Read and change your browsing history",
  identity: "Know your account identity",
  idle: "",
  management: "Manage your other extensions",
  nativeMessaging: "Talk to programs installed on this computer",
  notifications: "Show notifications",
  offscreen: "",
  pageCapture: "Save copies of pages",
  privacy: "Change privacy settings",
  proxy: "Control which proxy your traffic goes through",
  scripting: "Run scripts on the sites it can access",
  search: "",
  sidePanel: "",
  storage: "",
  tabCapture: "Record tabs",
  tabGroups: "",
  tabs: "See your open tabs and their addresses",
  theme: "Change the browser's theme",
  topSites: "See your most visited sites",
  unlimitedStorage: "Store much data in the browser",
  userScripts: "Run scripts that are added to it",
  webNavigation: "See which pages you visit",
  webRequest: "See your network requests",
  webRequestAuthProvider: "Answer sign-in requests of servers",
  webRequestFilterResponse: "Change what servers send",
};

/** Names that allow what another one already says. */
const SAME: Record<string, string> = {
  declarativeNetRequestWithHostAccess: "declarativeNetRequest",
  webRequestBlocking: "declarativeNetRequest",
};
const SHOWN_HOSTS = 8;

/** The host of a match pattern, or `*` when the pattern covers every site. */
function host(pattern: string): string | undefined {
  if (pattern === "<all_urls>") return "*";
  const at = pattern.indexOf("://");
  if (at < 0) return undefined;
  return pattern.slice(at + 3).split("/")[0] ?? "";
}

/** Site access first, then the rest in the manifest's order. */
export function permissionsOf(manifest: Manifest): ExtensionPermission[] {
  const hosts = new Set<string>();
  const ids = new Set<string>();
  let files = false;
  const patterns = [
    ...(manifest.host_permissions ?? []),
    ...(manifest.content_scripts ?? []).flatMap((script) => script.matches ?? []),
  ];
  for (const permission of manifest.permissions ?? []) {
    if (typeof permission !== "string" || !permission) continue;
    // Manifest V2 lists sites among the permissions.
    if (permission === "<all_urls>" || permission.includes("://")) patterns.push(permission);
    else {
      const id = (Object.hasOwn(SAME, permission) ? SAME[permission] : permission) as string;
      if (!Object.hasOwn(WORDS, id) || WORDS[id]) ids.add(id.slice(0, 200));
    }
  }
  for (const pattern of patterns) {
    if (pattern.startsWith("file:")) files = true;
    else {
      const name = host(pattern);
      if (name) hosts.add(name.slice(0, 253));
    }
  }
  const sites = [...hosts].sort();
  const more = sites.length - SHOWN_HOSTS;
  const access: ExtensionPermission[] = hosts.has("*")
    ? [{ id: "sites" }]
    : sites.length
      ? [{ id: "sites", sites: sites.slice(0, SHOWN_HOSTS), ...(more > 0 ? { more } : {}) }]
      : [];
  return [...access, ...(files ? [{ id: "files" }] : []), ...[...ids].map((id) => ({ id }))].slice(
    0,
    200,
  );
}

function words({ id, sites, more }: ExtensionPermission): string {
  if (id !== "sites") return (Object.hasOwn(WORDS, id) && WORDS[id]) || `Use "${id}"`;
  if (!sites) return "Read and change data on all websites";
  return `Read and change data on ${sites.join(", ")}${more ? ` and ${more} more` : ""}`;
}

/** The lines the agent and the approval question read, each once. */
export const permissionWords = (list: readonly ExtensionPermission[]): string[] => [
  ...new Set(list.map((permission) => words(permission).slice(0, 300))),
];

const total = (permission: ExtensionPermission) =>
  (permission.sites?.length ?? 0) + (permission.more ?? 0);

/** What `now` asks for that `before` did not; more sites count as something new. */
export const addedPermissions = (
  now: readonly ExtensionPermission[],
  before: readonly ExtensionPermission[],
): ExtensionPermission[] =>
  now.filter((permission) => {
    const had = before.find((other) => other.id === permission.id);
    if (!had) return true;
    // Only sites can grow, and nothing is more than every site.
    if (permission.id !== "sites" || !had.sites) return false;
    if (!permission.sites) return true;
    // shortcut: past 8 sites only the count is kept, so one hidden site swapped for another is
    // not seen; keep the whole list in the record if that matters.
    return (
      total(permission) > total(had) || permission.sites.some((site) => !had.sites?.includes(site))
    );
  });

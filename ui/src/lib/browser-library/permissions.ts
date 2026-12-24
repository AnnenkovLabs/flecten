import type { ExtensionPermission } from "../../../../shared/browser-library";
import { formatNumber } from "../format";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";

/** The window's words for what an extension may do; the runtime has its own English ones. */
export const PERMISSION_WORDS: Record<string, MessageKey> = {
  activeTab: "Use the current tab when you click the extension",
  bookmarks: "Read and change your bookmarks",
  browsingData: "Delete browsing data",
  clipboardRead: "Read what you copied",
  clipboardWrite: "Change the clipboard",
  contentSettings: "Change what sites are allowed to do",
  cookies: "Read and change cookies",
  debugger: "Debug pages, with full access to everything in them",
  declarativeNetRequest: "Block or change network requests",
  declarativeNetRequestFeedback: "See which requests it blocked",
  desktopCapture: "Record the screen",
  downloads: "Manage downloads",
  files: "Read and change data on files on this computer",
  fontSettings: "Change font settings",
  geolocation: "Know your location",
  history: "Read and change your browsing history",
  identity: "Know your account identity",
  management: "Manage your other extensions",
  nativeMessaging: "Talk to programs installed on this computer",
  notifications: "Show notifications",
  pageCapture: "Save copies of pages",
  privacy: "Change privacy settings",
  proxy: "Control which proxy your traffic goes through",
  scripting: "Run scripts on the sites it can access",
  tabCapture: "Record tabs",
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

export function permissionText({ id, sites, more }: ExtensionPermission): string {
  if (id !== "sites") {
    const key = Object.hasOwn(PERMISSION_WORDS, id) ? PERMISSION_WORDS[id] : undefined;
    return key ? t(key) : t('Use "{0}"', [id]);
  }
  if (!sites) return t("Read and change data on all websites");
  return more
    ? t("Read and change data on {0} and {1} more", [sites.join(", "), formatNumber(more)])
    : t("Read and change data on {0}", [sites.join(", ")]);
}

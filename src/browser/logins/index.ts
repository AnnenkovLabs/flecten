import type { LoginImportResult, LoginSite, LoginSource } from "../../../shared/browser";
import type { LoginVault, SavedPassword, StoredCookie } from "../types";
import { readChromium } from "./chromium";
import { readFirefox } from "./firefox";
import { type Host, thisHost } from "./host";
import { readPasswordFile } from "./password-file";
import type { Entry, ProfileData } from "./profile-data";
import { foldSites, underAny } from "./sites";
import { profiles, safariSource } from "./sources";
import type { Library } from "./vault";

export type { PasswordOptions } from "./generate";
export type { UsableLogin } from "./items";
export { VaultLockedError } from "./store";
export { type Library, openLibrary, openLibrary as openVault } from "./vault";

/** Installed browser profiles, most recently used first. */
export async function loginSources(host: Host = thisHost()): Promise<LoginSource[]> {
  const safari = await safariSource(host);
  return [...(await profiles(host)).map((profile) => profile.source), ...(safari ? [safari] : [])];
}

async function profileData(
  sourceId: string,
  host: Host,
  signal: AbortSignal,
): Promise<ProfileData> {
  signal.throwIfAborted();
  if (sourceId === "safari")
    throw new Error(
      "Safari lets no other program read its logins. Export the passwords to a file and import it.",
    );
  const profile = (await profiles(host)).find((entry) => entry.source.id === sourceId);
  if (!profile) throw new Error("That browser profile is gone. Choose again.");
  return profile.browser.engine === "chromium"
    ? readChromium(profile, host, signal)
    : readFirefox(profile.dir);
}

/** What the profile holds per site, without decrypting anything. */
export async function loginSites(
  sourceId: string,
  signal: AbortSignal,
  host: Host = thisHost(),
): Promise<LoginSite[]> {
  const data = await profileData(sourceId, host, signal);
  return foldSites(
    data.cookies.map((entry) => entry.host),
    data.passwords.map((entry) => entry.host),
  );
}

export async function importLogins(
  vault: Pick<Library, "add">,
  sourceId: string,
  sites: readonly string[],
  kinds: readonly ("cookies" | "passwords")[],
  signal: AbortSignal,
  host: Host = thisHost(),
  /** Id of the profile here that gets the sign-ins and the new logins. */
  profile?: string,
): Promise<LoginImportResult> {
  const data = await profileData(sourceId, host, signal);
  const chosen = new Set(sites);
  const imported = new Set<string>();
  let unreadable = 0;

  async function open<T>(entries: Entry<T>[]): Promise<T[]> {
    const opened: T[] = [];
    for (const entry of entries) {
      // The site itself or a parent of the host was chosen, as the list folds them.
      const site = underAny(entry.host, chosen);
      if (!site) continue;
      signal.throwIfAborted();
      const value = await entry.open();
      if (value === undefined) unreadable += 1;
      else {
        opened.push(value);
        imported.add(site);
      }
    }
    return opened;
  }

  const cookies: StoredCookie[] = kinds.includes("cookies") ? await open(data.cookies) : [];
  const passwords: SavedPassword[] = kinds.includes("passwords") ? await open(data.passwords) : [];
  signal.throwIfAborted();
  await vault.add({ cookies, passwords, profile });
  return {
    sites: imported.size,
    cookies: cookies.length,
    passwords: passwords.length,
    unreadable,
  };
}

/** The CSV that Chrome, Edge, Brave, Firefox and Safari export. */
export async function importPasswordFile(
  vault: LoginVault,
  text: string,
): Promise<LoginImportResult> {
  const { passwords, unreadable } = readPasswordFile(text);
  await vault.add({ cookies: [], passwords });
  return {
    sites: new Set(passwords.map((entry) => entry.site)).size,
    cookies: 0,
    passwords: passwords.length,
    unreadable,
  };
}

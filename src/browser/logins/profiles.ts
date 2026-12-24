import { type BrowserProfile, MAIN_PROFILE } from "../../../shared/browser-library";
import type { VaultData } from "./data";
import { foldSites, hostOf, hostOfUrl } from "./sites";

/** Profiles keep sign-ins apart. The main one is the vault's own cookies and storage. */

export type Jar = Pick<VaultData, "cookies" | "storage">;

const gone = () => new Error("That profile no longer exists.");

export function findJar(data: VaultData, id = MAIN_PROFILE): Jar | undefined {
  return id === MAIN_PROFILE ? data : data.profiles.find((profile) => profile.id === id);
}

export function jarOf(data: VaultData, id?: string): Jar {
  const jar = findJar(data, id);
  if (!jar) throw gone();
  return jar;
}

export const allJars = (data: VaultData): Jar[] => [data, ...data.profiles];

function view(id: string, name: string, { cookies, storage }: Jar): BrowserProfile {
  const sites = foldSites(
    cookies.map((cookie) => hostOf(cookie.domain)),
    [],
    storage.flatMap(({ origin }) => hostOfUrl(origin) ?? []),
  );
  return { id, name, sites: sites.length };
}

export function listProfiles(data: VaultData): BrowserProfile[] {
  return [
    view(MAIN_PROFILE, "", data),
    ...data.profiles.map((profile) => view(profile.id, profile.name, profile)),
  ];
}

export function saveProfile(
  data: VaultData,
  draft: { id?: string | undefined; name: string },
): BrowserProfile {
  const name = draft.name.trim();
  if (!name || name.length > 40) throw new Error("A profile needs a name of up to 40 characters.");
  const wanted = name.toLowerCase();
  // "main" is how the main one is named to the agent.
  const taken =
    wanted === MAIN_PROFILE ||
    data.profiles.some((other) => other.id !== draft.id && other.name.toLowerCase() === wanted);
  if (taken) throw new Error("Another profile already has that name.");
  let profile = data.profiles.find((other) => other.id === draft.id);
  if (draft.id && !profile) throw gone();
  if (profile) profile.name = name;
  else {
    profile = { id: crypto.randomUUID(), name, cookies: [], storage: [] };
    data.profiles.push(profile);
  }
  return view(profile.id, name, profile);
}

export function deleteProfile(data: VaultData, id: string): void {
  if (id === MAIN_PROFILE) throw new Error("The main profile cannot be deleted.");
  data.profiles = data.profiles.filter((profile) => profile.id !== id);
  for (const item of data.items) if (item.profile === id) delete item.profile;
  for (const [project, used] of Object.entries(data.projects))
    if (used === id) delete data.projects[project];
}

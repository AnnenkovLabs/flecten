import {
  type LoginDraft,
  type LoginItem,
  type LoginUse,
  MAIN_PROFILE,
} from "../../../shared/browser-library";
import type { SavedPassword } from "../types";
import { emptyData, type Item, type PlainFileSchema, type VaultData } from "./data";
import { isWeak } from "./health";
import { jarOf } from "./profiles";
import { hostOf, hostOfUrl, under, underAny } from "./sites";
import { parseTotp, totpCode } from "./totp";

/** A password as another program hands it over. */
export type ImportedPassword = SavedPassword & { title?: string; notes?: string; code?: string };

/** A login the engine may act with, secrets included unless the person keeps it to themselves. */
export interface UsableLogin {
  id: string;
  title: string;
  /** The saved site that covers the asked host. */
  site: string;
  username: string;
  use: LoginUse;
  /** Set when it belongs to one profile; in another it comes without its password. */
  profile?: string;
  password?: string;
  hasCode: boolean;
  passkeys: { rpId: string; userName: string }[];
}

const HISTORY = 10;

export function newItem(values: Partial<Item> & Pick<Item, "title" | "sites" | "username">): Item {
  const now = Date.now();
  return {
    id: crypto.randomUUID(),
    notes: "",
    use: "ask",
    previous: [],
    passkeys: [],
    createdAt: now,
    changedAt: now,
    ...values,
  };
}

function setPassword(item: Item, password: string): void {
  if (item.password === password) return;
  if (item.password) item.previous = [item.password, ...item.previous].slice(0, HISTORY);
  item.password = password;
  item.changedAt = Date.now();
}

/** A one-time code key another program kept in a form that cannot be read is left out. */
function importedCode(text: string) {
  try {
    return parseTotp(text);
  } catch {
    return undefined;
  }
}

/** The same site and username is the same login. A new one belongs to `profile` if not main. */
export function addPassword(data: VaultData, entry: ImportedPassword, profile?: string): void {
  const username = entry.username.toLowerCase();
  let item = data.items.find(
    (other) => other.sites.includes(entry.site) && other.username.toLowerCase() === username,
  );
  if (!item) {
    item = newItem({
      title: entry.title || entry.site,
      sites: [entry.site],
      username: entry.username,
      ...(profile && profile !== MAIN_PROFILE ? { profile } : {}),
    });
    data.items.push(item);
  }
  setPassword(item, entry.password);
  const totp = entry.code ? importedCode(entry.code) : undefined;
  if (totp) item.totp = totp;
  if (entry.notes) item.notes = entry.notes;
}

export function fromPlainFile(plain: (typeof PlainFileSchema)["_output"]): VaultData {
  const { passwords, ...rest } = plain;
  const data: VaultData = { ...emptyData(), ...rest };
  for (const entry of passwords) addPassword(data, entry);
  return data;
}

export function findItem(data: VaultData, id: string): Item {
  const item = data.items.find((other) => other.id === id);
  if (!item) throw new Error("That login no longer exists.");
  return item;
}

function view(item: Item, uses: Map<string, number>): LoginItem {
  const { password } = item;
  return {
    id: item.id,
    title: item.title.slice(0, 200),
    sites: item.sites.slice(0, 50),
    username: item.username.slice(0, 500),
    hasPassword: Boolean(password),
    hasCode: Boolean(item.totp),
    hasNotes: Boolean(item.notes),
    hasPrevious: item.previous.length > 0,
    passkeys: item.passkeys.length,
    ...(item.profile === undefined ? {} : { profile: item.profile }),
    use: item.use,
    weak: Boolean(password) && isWeak(password ?? "", item.username, item.sites),
    reused: Boolean(password) && (uses.get(password ?? "") ?? 0) > 1,
    createdAt: item.createdAt,
    changedAt: item.changedAt,
    ...(item.usedAt === undefined ? {} : { usedAt: item.usedAt }),
  };
}

function passwordUses(data: VaultData): Map<string, number> {
  const uses = new Map<string, number>();
  for (const { password } of data.items)
    if (password) uses.set(password, (uses.get(password) ?? 0) + 1);
  return uses;
}

export function listItems(data: VaultData, find = ""): LoginItem[] {
  const wanted = find.trim().toLowerCase();
  const uses = passwordUses(data);
  return data.items
    .filter(({ title, username, sites }) =>
      [title, username, ...sites].some((text) => text.toLowerCase().includes(wanted)),
    )
    .sort((a, b) => a.title.localeCompare(b.title))
    .map((item) => view(item, uses));
}

/** A typed site may be a bare host or a whole address. */
const siteOf = (text: string) =>
  hostOfUrl(text.includes("://") ? text.trim() : `https://${text.trim()}`);

export function saveItem(data: VaultData, draft: LoginDraft): LoginItem {
  const sites = [...new Set(draft.sites.flatMap((site) => siteOf(site) ?? []))];
  // Read before anything changes, so a bad key leaves the login as it was.
  const totp = draft.code ? parseTotp(draft.code) : undefined;
  if (draft.profile) jarOf(data, draft.profile);
  let item: Item;
  if (draft.id) item = findItem(data, draft.id);
  else {
    item = newItem({ title: "", sites, username: "" });
    data.items.push(item);
  }
  item.title = draft.title || sites[0] || "";
  item.sites = sites;
  item.username = draft.username;
  item.use = draft.use;
  if (draft.profile) item.profile = draft.profile;
  else delete item.profile;
  if (draft.notes !== undefined) item.notes = draft.notes;
  // An empty field of a form must not erase what is stored.
  if (draft.password) setPassword(item, draft.password);
  if (totp) item.totp = totp;
  else if (draft.code === "") delete item.totp;
  item.changedAt = Date.now();
  return view(item, passwordUses(data));
}

export function revealItem(
  item: Item,
  what: "password" | "code" | "notes" | "previous",
): { value: string; until?: number; period?: number } {
  if (what === "code" && item.totp) return totpCode(item.totp);
  if (what === "password" && item.password) return { value: item.password };
  if (what === "notes") return { value: item.notes };
  if (what === "previous") return { value: item.previous.join("\n") };
  throw new Error(`That login has no ${what}.`);
}

/** Logins saved for exactly this host or a parent domain of it, the closest first. */
export function itemsFor(data: VaultData, host: string): { item: Item; site: string }[] {
  const wanted = hostOf(host);
  return data.items
    .flatMap((item) => {
      const [site] = item.sites
        .filter((saved) => under(wanted, saved))
        .sort((a, b) => b.length - a.length);
      return site ? [{ item, site }] : [];
    })
    .sort((a, b) => b.site.length - a.site.length || (b.item.usedAt ?? 0) - (a.item.usedAt ?? 0));
}

/** The logins of `profile` first, those of other profiles last and without secrets. */
export function useItems(data: VaultData, host: string, profile = MAIN_PROFILE): UsableLogin[] {
  const rank = (item: Item) => (item.profile === profile ? 0 : item.profile ? 2 : 1);
  const found = itemsFor(data, host).sort((a, b) => rank(a.item) - rank(b.item));
  return found.map(({ item, site }) => {
    const open = item.use !== "never" && rank(item) < 2;
    if (open) item.usedAt = Date.now();
    return {
      id: item.id,
      title: item.title,
      site,
      username: item.username,
      use: item.use,
      ...(item.profile === undefined ? {} : { profile: item.profile }),
      ...(open && item.password ? { password: item.password } : {}),
      hasCode: Boolean(item.totp),
      passkeys: item.passkeys.map(({ rpId, userName }) => ({ rpId, userName })),
    };
  });
}

/** Forgetting a site takes it off every login; a login with no site left goes with it. */
export function removeSites(data: VaultData, sites: readonly string[]): void {
  data.items = data.items.filter((item) => {
    const kept = item.sites.filter((site) => !underAny(site, sites));
    const emptied = kept.length === 0 && item.sites.length > 0;
    item.sites = kept;
    return !emptied;
  });
}

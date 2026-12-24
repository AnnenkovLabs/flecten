import type { StorageState, StoredCookie } from "../types";
import { expired } from "./cookie";
import { CookiesSchema, type StorageItem } from "./data";
import type { Jar } from "./profiles";

/** Cookies and local storage: what a browser starts with and what comes back from it. */

const cookieKey = (cookie: StoredCookie) => `${cookie.name}\0${cookie.domain}\0${cookie.path}`;
const itemKey = (item: StorageItem) => `${item.origin}\0${item.name}`;
const cookieRenewed = (now: StoredCookie, before: StoredCookie) =>
  now.value !== before.value || now.expires > before.expires + 1;
const itemRenewed = (now: StorageItem, before: StorageItem) => now.value !== before.value;

function keyed<T>(entries: readonly T[], key: (entry: T) => string): Map<string, T> {
  return new Map(entries.map((entry) => [key(entry), entry]));
}

/** Three-way merge: what this browser changed wins, what it never touched stays as it is. */
function merge<T>(
  stored: readonly T[],
  current: readonly T[],
  seeded: readonly T[],
  key: (entry: T) => string,
  renewed: (now: T, before: T) => boolean,
): T[] {
  const result = keyed(stored, key);
  const before = keyed(seeded, key);
  const now = keyed(current, key);
  for (const [id, entry] of now) {
    const old = before.get(id);
    if (!old || renewed(entry, old)) result.set(id, entry);
  }
  for (const [id, old] of before) {
    const kept = result.get(id);
    // Signed out here. An entry another browser renewed meanwhile stays.
    if (!now.has(id) && kept && !renewed(kept, old)) result.delete(id);
  }
  return [...result.values()];
}

// Partitioned cookies mean different things to Chromium and Firefox, so neither is kept.
const plain = (cookies: StorageState["cookies"]) =>
  CookiesSchema.parse(
    cookies.filter((cookie) => !("partitionKey" in cookie && cookie.partitionKey)),
  );

const storageItems = (state: StorageState): StorageItem[] =>
  state.origins.flatMap(({ origin, localStorage }) =>
    localStorage.map(({ name, value }) => ({ origin, name, value })),
  );

export function toStorageState(data: Jar): StorageState {
  const origins = new Map<string, { name: string; value: string }[]>();
  for (const { origin, name, value } of data.storage) {
    const list = origins.get(origin) ?? [];
    list.push({ name, value });
    origins.set(origin, list);
  }
  return {
    cookies: data.cookies.filter((cookie) => !expired(cookie)),
    origins: [...origins].map(([origin, localStorage]) => ({ origin, localStorage })),
  };
}

export function absorbState(data: Jar, current: StorageState, seeded: StorageState): void {
  data.cookies = merge(
    data.cookies,
    plain(current.cookies),
    plain(seeded.cookies),
    cookieKey,
    cookieRenewed,
  ).filter((cookie) => !expired(cookie));
  data.storage = merge(
    data.storage,
    storageItems(current),
    storageItems(seeded),
    itemKey,
    itemRenewed,
  );
}

export function addCookies(data: Jar, cookies: StoredCookie[]): void {
  data.cookies = [...keyed([...data.cookies, ...plain(cookies)], cookieKey).values()];
}

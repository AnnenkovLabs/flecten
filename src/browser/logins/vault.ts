import {
  type BrowserPrivacy,
  type BrowserProfile,
  type Contact,
  type LoginDraft,
  type LoginItem,
  MAIN_PROFILE,
  type VaultState,
} from "../../../shared/browser-library";
import type { LoginVault, SavedPassword, StorageState, StoredCookie } from "../types";
import { expired } from "./cookie";
import { generatePassword, type PasswordOptions } from "./generate";
import { type Host, thisHost } from "./host";
import {
  addPassword,
  findItem,
  type ImportedPassword,
  itemsFor,
  listItems,
  removeSites,
  revealItem,
  saveItem,
  type UsableLogin,
  useItems,
} from "./items";
import { createPasskey, signPasskey } from "./passkeys";
import { allJars, deleteProfile, findJar, jarOf, listProfiles, saveProfile } from "./profiles";
import { absorbState, addCookies, toStorageState } from "./session-state";
import { foldSites, hostOf, hostOfUrl, underAny } from "./sites";
import { openStore, VaultLockedError } from "./store";
import { totpCode } from "./totp";

/** The password manager of one person. Every call but `state` needs the vault unlocked. */
export interface Library extends LoginVault {
  /** Without a profile, this and the next three work on the main one. */
  storageState(profile?: string): Promise<StorageState>;
  absorb(current: StorageState, seeded: StorageState, profile?: string): Promise<void>;
  add(entries: {
    cookies: StoredCookie[];
    passwords: SavedPassword[];
    profile?: string | undefined;
  }): Promise<void>;
  profiles: {
    /** The main one first, its name empty. */
    list(): Promise<BrowserProfile[]>;
    /** Without an id a new one is made. */
    save(draft: { id?: string | undefined; name: string }): Promise<BrowserProfile>;
    delete(id: string): Promise<void>;
  };
  /** The profile this project used last, else the main one. */
  profileFor(project: string): Promise<string>;
  rememberProfile(project: string, id: string): Promise<void>;
  logins: {
    list(find?: string): Promise<LoginItem[]>;
    /** Without an id a new login is made. */
    save(draft: LoginDraft): Promise<LoginItem>;
    delete(ids: readonly string[]): Promise<void>;
    reveal(
      id: string,
      what: "password" | "code" | "notes" | "previous",
    ): Promise<{ value: string; until?: number; period?: number }>;
    generate(options: PasswordOptions): string;
  };
  /** Logins for a host, secrets included unless their `use` is `never`; marks them used. */
  use(host: string, profile?: string): Promise<UsableLogin[]>;
  /** The one-time code of a login the agent may use. */
  code(id: string): Promise<{ value: string; until: number } | undefined>;
  createPasskey(
    options: unknown,
    origin: string,
    profile?: string,
  ): Promise<ReturnType<typeof createPasskey>>;
  signPasskey(
    options: unknown,
    origin: string,
    itemId?: string,
  ): Promise<ReturnType<typeof signPasskey>>;
  contacts: {
    list(): Promise<Contact[]>;
    save(contact: Contact): Promise<void>;
    delete(id: string): Promise<void>;
  };
  privacy: {
    get(): Promise<BrowserPrivacy>;
    save(privacy: BrowserPrivacy): Promise<void>;
  };
  state(): Promise<VaultState>;
  lock(): void;
  unlock(password: string): Promise<void>;
  /** Sets, changes or removes (`next` empty) the password that locks the vault. */
  password(change: {
    current?: string | undefined;
    next: string;
    lockAfterMinutes: number;
  }): Promise<void>;
}

export function openLibrary(dir: string, host: Host = thisHost()): Library {
  const store = openStore(dir, host);
  const { read, update } = store;
  return {
    async storageState(profile) {
      return toStorageState(jarOf(await read(), profile));
    },
    absorb: (current, seeded, profile) =>
      update((data) => {
        // A browser may still close after its profile was deleted; nothing of it is kept.
        const jar = findJar(data, profile);
        if (jar) absorbState(jar, current, seeded);
      }),
    add: ({ cookies, passwords, profile }) =>
      update((data) => {
        addCookies(jarOf(data, profile), cookies);
        for (const entry of passwords as ImportedPassword[]) addPassword(data, entry, profile);
      }),
    profiles: {
      async list() {
        return listProfiles(await read());
      },
      save: (draft) => update((data) => saveProfile(data, draft)),
      delete: (id) => update((data) => deleteProfile(data, id)),
    },
    async profileFor(project) {
      return (await read()).projects[project] ?? MAIN_PROFILE;
    },
    rememberProfile: (project, id) =>
      update((data) => {
        jarOf(data, id);
        if (id === MAIN_PROFILE) delete data.projects[project];
        else data.projects[project] = id;
      }),
    async passwordsFor(wanted) {
      return itemsFor(await read(), wanted).flatMap(({ item, site }) =>
        item.password && item.use !== "never"
          ? [{ site, username: item.username, password: item.password }]
          : [],
      );
    },
    async list() {
      const data = await read();
      const { items } = data;
      const jars = allJars(data);
      const cookies = jars.flatMap((jar) => jar.cookies);
      const storage = jars.flatMap((jar) => jar.storage);
      return foldSites(
        cookies.filter((cookie) => !expired(cookie)).map((cookie) => hostOf(cookie.domain)),
        items.filter((item) => item.password).flatMap((item) => item.sites),
        // A site signed in by passkey or local storage alone must be listed to be removable.
        [
          ...new Set([
            ...items.flatMap((item) => item.sites),
            ...storage.flatMap(({ origin }) => hostOfUrl(origin) ?? []),
          ]),
        ],
      );
    },
    remove: (sites) =>
      update((data) => {
        for (const jar of allJars(data)) {
          jar.cookies = jar.cookies.filter((cookie) => !underAny(hostOf(cookie.domain), sites));
          jar.storage = jar.storage.filter(
            ({ origin }) => !underAny(hostOfUrl(origin) ?? "", sites),
          );
        }
        removeSites(data, sites);
      }),
    async offered() {
      try {
        return (await read()).offered;
      } catch (error) {
        // Who locked the vault has seen it; there is nothing left to offer.
        if (error instanceof VaultLockedError) return true;
        throw error;
      }
    },
    markOffered: () =>
      update((data) => {
        data.offered = true;
      }),

    logins: {
      async list(find) {
        return listItems(await read(), find);
      },
      save: (draft) => update((data) => saveItem(data, draft)),
      delete: (ids) =>
        update((data) => {
          data.items = data.items.filter((item) => !ids.includes(item.id));
        }),
      async reveal(id, what) {
        return revealItem(findItem(await read(), id), what);
      },
      generate: generatePassword,
    },
    use: (wanted, profile) => update((data) => useItems(data, wanted, profile)),
    async code(id) {
      const { use, totp } = findItem(await read(), id);
      return totp && use !== "never" ? totpCode(totp) : undefined;
    },
    createPasskey: (options, origin, profile) =>
      update((data) => createPasskey(data, options, origin, profile)),
    signPasskey: (options, origin, itemId) =>
      update((data) => signPasskey(data, options, origin, itemId)),
    contacts: {
      async list() {
        return (await read()).contacts;
      },
      save: (contact) =>
        update((data) => {
          const others = data.contacts.filter((other) => other.id !== contact.id);
          // Placeholders name a contact by its label.
          if (others.some((other) => other.label.toLowerCase() === contact.label.toLowerCase()))
            throw new Error("Another contact already has that label.");
          const at = data.contacts.findIndex((other) => other.id === contact.id);
          data.contacts.splice(at < 0 ? data.contacts.length : at, at < 0 ? 0 : 1, contact);
        }),
      delete: (id) =>
        update((data) => {
          data.contacts = data.contacts.filter((contact) => contact.id !== id);
        }),
    },
    privacy: {
      async get() {
        return (await read()).privacy;
      },
      save: (privacy) =>
        update((data) => {
          data.privacy = privacy;
        }),
    },
    state: store.state,
    lock: store.lock,
    unlock: store.unlock,
    password: store.password,
  };
}

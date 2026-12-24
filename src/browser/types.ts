import type { BrowserContext, CDPSession, Locator, Page } from "playwright-core";
import type { BrowserLogEntry, BrowserMode, LoginSite } from "../../shared/browser";

export type StorageState = Awaited<ReturnType<BrowserContext["storageState"]>>;
export type StoredCookie = StorageState["cookies"][number];

export interface SavedPassword {
  /** Host the password belongs to, without `www.`. */
  site: string;
  username: string;
  password: string;
}

/** Logins of this person, shared by all browsers of all chats and by both modes. */
export interface LoginVault {
  storageState(): Promise<StorageState>;
  /**
   * Takes over what changed in a browser since it was seeded: new and renewed entries are kept,
   * entries that were in `seeded` and are gone now were signed out of and are dropped.
   */
  absorb(current: StorageState, seeded: StorageState): Promise<void>;
  add(entries: { cookies: StoredCookie[]; passwords: SavedPassword[] }): Promise<void>;
  /** Passwords saved for exactly this host or for a parent domain of it. */
  passwordsFor(host: string): Promise<SavedPassword[]>;
  list(): Promise<LoginSite[]>;
  remove(sites: readonly string[]): Promise<void>;
  offered(): Promise<boolean>;
  markOffered(): Promise<void>;
}

/** Console messages or requests of one tab, oldest first, with bounded history. */
export interface TabLog<Detail> {
  entries(): readonly BrowserLogEntry[];
  detail(id: number): Detail | undefined;
}

/** One open tab, as the tools see it. */
export interface BrowserTab {
  readonly id: number;
  readonly page: Page;
  readonly mode: BrowserMode;
  /** Resolves a ref from the last snapshot, such as `e12` or `f1e3`. */
  locator(ref: string): Locator;
  /** Chrome DevTools Protocol of this tab; only in `devtools` mode. */
  cdp(): Promise<CDPSession>;
}

/** What a tool step gives back: text for the model and pictures to attach. */
export interface StepReply {
  ok: boolean;
  text: string;
  images?: { bytes: Uint8Array; mimeType: "image/jpeg" | "image/png" }[];
}

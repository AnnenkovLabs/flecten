import { HostError } from "../platform/peer";
import type { StorageState } from "./types";

/** What the pages need of the saved logins. The core has the vault and gives one thing at a time. */

/** A saved login that fits a site, without its secrets. */
export interface SiteLogin {
  id: string;
  title: string;
  /** The saved site that covers the asked one. */
  site: string;
  username: string;
  use: "ask" | "always" | "never";
  /** Set when it belongs to one profile. */
  profile?: string | undefined;
  /** A password the agent may use here. */
  hasPassword: boolean;
  hasCode: boolean;
  /** The relying party of each passkey. */
  passkeys: string[];
}

export interface SiteLogins {
  logins: SiteLogin[];
  /** Names of all profiles by id, as the agent is told them. */
  profiles: Record<string, string>;
}

export interface Vault {
  signIns(profile: string): Promise<StorageState>;
  /** Takes over what changed in a browser since it was seeded. */
  keepSignIns(profile: string, seeded: StorageState, current: StorageState): Promise<void>;
  /** Names of the logins for a site, to offer them to the person. */
  known(
    site: string,
  ): Promise<{ id: string; username: string; passkeys: number; profile?: string }[]>;
  /** What the running call may use on a site. The other functions with `call` act on these. */
  logins(call: number, site: string, profile: string): Promise<SiteLogins>;
  /** Asks the person before a login of theirs is used; throws when they refuse. */
  approve(call: number, login: string): Promise<void>;
  /** The core keeps what it hands out here from every model. */
  secret(call: number, login: string, kind: "password" | "code"): Promise<string | undefined>;
  /** A strong password for a new account. */
  newPassword(call: number, site: string, username: string): Promise<string>;
  save(login: SentLogin & { profile: string }): Promise<void>;
  /** Whether what the person sent is new to the vault, and the site to save it for. */
  offer(login: SentLogin): Promise<{ site: string; update: boolean } | undefined>;
  neverOffer(site: string): Promise<void>;
  /** The credential in the JSON form of WebAuthn. A refusal is a `DOMException`. */
  createPasskey(options: unknown, origin: string, profile: string): Promise<object>;
  signPasskey(options: unknown, origin: string, login?: string): Promise<object>;
}

export interface SentLogin {
  site: string;
  username: string;
  password: string;
}

/** The code of the core's error for a vault that waits for its password. */
export const isLocked = (error: unknown): boolean =>
  error instanceof HostError && error.code === "vault_locked";

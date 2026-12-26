import { HostError, type Params, type Peer } from "../platform/peer";
import type { Loadable } from "./live-chrome";
import type { StorageState } from "./types";
import type { SentLogin, SiteLogins, Vault } from "./vault";

/** The core, as the pages ask it. `docs/RUST-JS-HOST.md` has the messages. */

/** What a browser starts with. */
export interface EngineParts {
  path: string;
  /** Folders of the add-ons for Camoufox. */
  addons: string[];
  /** Unpacked extensions for Chrome. */
  extensions: Loadable[];
  /** Why the installed extensions are missing here. */
  problem?: string;
}

export interface InstallProgress {
  name: string;
  received: number;
  total: number;
}

/** Names of a `DOMException` that a page may see. */
const REFUSALS = new Set([
  "SecurityError",
  "NotSupportedError",
  "InvalidStateError",
  "NotAllowedError",
]);

export class Core implements Vault {
  readonly #progress = new Map<number, (progress: InstallProgress) => void>();
  #over: Error | undefined;

  constructor(private readonly peer: Peer) {}

  /** The core is gone: whatever still asks it fails at once. */
  async end(reason: Error): Promise<void> {
    this.#over = reason;
    await this.peer.close(reason);
  }

  notify(method: string, params: Params): void {
    if (!this.#over) this.peer.notify(method, params);
  }

  installing({ id, ...progress }: Params): void {
    this.#progress.get(id as number)?.(progress as unknown as InstallProgress);
  }

  async #ask<T>(method: string, params: Params, signal?: AbortSignal): Promise<T> {
    if (this.#over) throw this.#over;
    return (await this.peer.request(method, params, signal)) as T;
  }

  /** The program of a browser, installed first when it is missing. */
  async engine(
    kind: "chrome" | "camoufox",
    extensions: boolean,
    onProgress: (progress: InstallProgress) => void,
    signal: AbortSignal,
  ): Promise<EngineParts> {
    if (this.#over) throw this.#over;
    const id = this.peer.nextId();
    this.#progress.set(id, onProgress);
    const ended = () => this.#progress.delete(id);
    const params = { kind, extensions };
    return (await this.peer.request("engine", params, signal, { id, ended })) as EngineParts;
  }

  signIns(profile: string): Promise<StorageState> {
    return this.#ask("signIns", { profile });
  }

  keepSignIns(profile: string, seeded: StorageState, current: StorageState): Promise<void> {
    return this.#ask("signIns.keep", { profile, seeded, current });
  }

  known(site: string) {
    return this.#ask<Awaited<ReturnType<Vault["known"]>>>("logins.known", { site });
  }

  logins(call: number, site: string, profile: string): Promise<SiteLogins> {
    return this.#ask("logins", { call, site, profile });
  }

  approve(call: number, login: string): Promise<void> {
    return this.#ask("logins.approve", { call, login });
  }

  async secret(call: number, login: string, kind: "password" | "code") {
    return (await this.#ask<string | null>("logins.secret", { call, login, kind })) ?? undefined;
  }

  newPassword(call: number, site: string, username: string): Promise<string> {
    return this.#ask("logins.newPassword", { call, site, username });
  }

  save(login: SentLogin & { profile: string }): Promise<void> {
    return this.#ask("logins.save", { ...login });
  }

  async offer(login: SentLogin) {
    type Offer = { site: string; update: boolean } | null;
    return (await this.#ask<Offer>("logins.offer", { ...login })) ?? undefined;
  }

  neverOffer(site: string): Promise<void> {
    return this.#ask("logins.neverOffer", { site });
  }

  createPasskey(options: unknown, origin: string, profile: string): Promise<object> {
    return this.#passkey("passkeys.create", { options, origin, profile });
  }

  signPasskey(options: unknown, origin: string, login?: string): Promise<object> {
    return this.#passkey("passkeys.sign", { options, origin, login });
  }

  async #passkey(method: string, params: Params): Promise<object> {
    try {
      return await this.#ask<object>(method, params);
    } catch (error) {
      if (!(error instanceof HostError) || !error.code || !REFUSALS.has(error.code)) throw error;
      throw new DOMException(error.message, error.code);
    }
  }
}

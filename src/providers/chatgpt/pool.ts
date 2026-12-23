import { isDeepStrictEqual } from "node:util";
import {
  CHATGPT_PROVIDER_ID,
  type ChatGptPriority,
  type ChatGptState,
} from "../../../shared/chatgpt";
import { HarnessError } from "../../errors";
import type { LimitKind } from "../limit-windows";
import { clearProviderRateLimits } from "../rate-limit";
import { accountView, sendAs } from "./account";
import { type AccountLimit, readUsageLimit, windowsFromHeaders } from "./limits";
import { type LoginFlow, refreshTokens, startLogin } from "./oauth";
import { readAccounts, type StoredAccount, type StoredAccounts, updateAccounts } from "./store";

/** Constants on purpose: no configuration may redirect the tokens. Only tests pass others. */
export const CHATGPT_ENDPOINTS = {
  auth: "https://auth.openai.com",
  api: "https://chatgpt.com/backend-api",
};
export const SIGN_IN_MESSAGE = "Sign in to ChatGPT in Settings.";
const EARLY_REFRESH_MS = 5 * 60_000;
const USAGE_EVERY_MS = 60_000;
const USAGE_TIMEOUT_MS = 10_000;
const UNKNOWN_RESET_MS = 3_600_000;
const REST_MS = 10 * 60_000;
const TIERS: Record<ChatGptPriority, number> = { burn_first: 0, normal: 1, preserve: 2 };
/** Answers after which a non-streaming call tries the next account. */
const NEXT_ACCOUNT = new Set([401, 402, 403, 429]);

const expiring = (account: StoredAccount) => account.expiresAt - Date.now() <= EARLY_REFRESH_MS;
const rateKey = (id: string) => `${CHATGPT_PROVIDER_ID}:${id}`;

/**
 * The signed-in accounts. Selection is sticky: the active account serves until it dies, which
 * keeps its prompt cache warm, and the next one then stays even after the first recovers.
 * Only a usable account of a higher priority takes over from a working one.
 */
class ChatGptPool {
  #directory = "";
  #endpoints = CHATGPT_ENDPOINTS;
  #stored: StoredAccounts = { accounts: [] };
  #limits = new Map<string, AccountLimit>();
  /** Accounts that refused a request without a limit: tried last until the time given. */
  #resting = new Map<string, number>();
  #refreshing = new Map<string, Promise<StoredAccount | undefined>>();
  #listeners = new Set<(state: ChatGptState) => void>();
  #login: ChatGptState["login"] = { state: "idle" };
  #flow: LoginFlow | undefined;
  #usageAt = 0;

  async open(directory: string, endpoints = CHATGPT_ENDPOINTS): Promise<void> {
    this.cancelLogin();
    this.#directory = directory;
    this.#endpoints = endpoints;
    this.#limits.clear();
    this.#resting.clear();
    this.#usageAt = 0;
    this.#stored = await readAccounts(directory);
    this.#notify();
    void this.refreshUsage().catch(() => undefined);
  }

  codexUrl(): string {
    return `${this.#endpoints.api}/codex`;
  }

  secrets(): string[] {
    return this.#stored.accounts.flatMap((entry) => [entry.accessToken, entry.refreshToken]);
  }

  signedIn(): boolean {
    return this.#stored.accounts.some((entry) => !entry.signedOut);
  }

  state(): ChatGptState {
    const accounts = this.#stored.accounts.map((a) => accountView(a, this.#limits.get(a.id)));
    const activeId = this.#stored.active;
    return { accounts, ...(activeId ? { activeId } : {}), login: this.#login };
  }

  subscribe(listener: (state: ChatGptState) => void): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** Signing in again to a known account replaces its tokens. */
  async add(account: StoredAccount): Promise<void> {
    await this.#update((stored) => {
      const at = stored.accounts.findIndex((entry) => entry.id === account.id);
      if (at < 0) stored.accounts.push(account);
      else stored.accounts[at] = { ...account, priority: stored.accounts[at]?.priority };
      stored.active ??= account.id;
    });
    this.#limits.delete(account.id);
    this.#resting.delete(account.id);
    this.#usageAt = 0;
    void this.refreshUsage().catch(() => undefined);
  }

  async remove(id: string): Promise<void> {
    await this.#update((stored) => {
      stored.accounts = stored.accounts.filter((entry) => entry.id !== id);
      if (stored.active === id) delete stored.active;
    });
    this.#limits.delete(id);
    clearProviderRateLimits(rateKey(id));
  }

  /** Takes effect at once: the account that now comes first serves the next request. */
  async prioritize(id: string, priority: ChatGptPriority): Promise<void> {
    await this.#update((stored) => {
      const account = stored.accounts.find((entry) => entry.id === id);
      if (account) account.priority = priority;
    });
    const first = this.#order().find((entry) => this.#usable(entry));
    if (first) await this.#activate(first.id);
  }

  async clear(): Promise<void> {
    this.cancelLogin();
    for (const { id } of this.#stored.accounts) clearProviderRateLimits(rateKey(id));
    await this.#update((stored) => {
      stored.accounts = [];
      delete stored.active;
    });
    this.#limits.clear();
  }

  login(complete: (account: StoredAccount, signal: AbortSignal) => Promise<void>): void {
    this.cancelLogin();
    const flow: LoginFlow = startLogin(this.#endpoints.auth, complete, (error) => {
      if (this.#flow !== flow) return;
      this.#flow = undefined;
      this.#setLogin(error ? { state: "error", error } : { state: "idle" });
    });
    this.#flow = flow;
    this.#setLogin({ state: "pending", url: flow.url });
  }

  cancelLogin(): void {
    this.#flow?.cancel();
    this.#flow = undefined;
    if (this.#login.state !== "idle") this.#setLogin({ state: "idle" });
  }

  /** The account for the next request, or nothing when none outside `skip` can serve. */
  async lease(skip: ReadonlySet<string>): Promise<StoredAccount | undefined> {
    let reloaded = false;
    for (;;) {
      const chosen = this.#order().find((entry) => this.#usable(entry) && !skip.has(entry.id));
      if (!chosen) {
        if (reloaded) return undefined;
        reloaded = true;
        await this.#reload();
        continue;
      }
      // Undefined here means it was signed out while renewing: take the next one.
      const fresh = await this.#fresh(chosen);
      if (!fresh) continue;
      await this.#activate(fresh.id);
      return fresh;
    }
  }

  /** New tokens for an account, once per account at a time; nothing once it is signed out. */
  refresh(account: StoredAccount): Promise<StoredAccount | undefined> {
    let flight = this.#refreshing.get(account.id);
    if (!flight) {
      flight = this.#rotate(account).finally(() => this.#refreshing.delete(account.id));
      this.#refreshing.set(account.id, flight);
    }
    return flight;
  }

  /** Marks an account as out of usage until `resetAt`, or for an hour without one. */
  limit(id: string, resetAt: number | undefined, kind: LimitKind): void {
    const until = resetAt ?? Date.now() + UNKNOWN_RESET_MS;
    const windows = this.#limits.get(id)?.windows ?? [];
    this.#limits.set(id, { windows, limited: { until, kind } });
    this.#notify();
  }

  /** Puts an account behind all others for a while: it refused without saying until when. */
  rest(id: string): void {
    this.#resting.set(id, Date.now() + REST_MS);
  }

  /** The limit that ends first, when every signed-in account has one. */
  soonestReset(): AccountLimit["limited"] {
    const signedIn = this.#stored.accounts.filter((entry) => !entry.signedOut);
    if (!signedIn.every((entry) => this.#limited(entry.id))) return undefined;
    return signedIn
      .flatMap((entry) => this.#limits.get(entry.id)?.limited ?? [])
      .sort((left, right) => left.until - right.until)[0];
  }

  observe(id: string, headers: Headers): void {
    const windows = windowsFromHeaders(headers);
    const known = this.#limits.get(id);
    if (windows.length === 0 || isDeepStrictEqual(known?.windows, windows)) return;
    this.#limits.set(id, { ...known, windows });
    this.#notify();
  }

  async refreshUsage(): Promise<void> {
    await this.#reload();
    const accounts = this.#stored.accounts.filter((entry) => !entry.signedOut);
    if (accounts.length === 0 || Date.now() - this.#usageAt < USAGE_EVERY_MS) return;
    this.#usageAt = Date.now();
    await Promise.allSettled(accounts.map((account) => this.#usage(account)));
  }

  /** A non-streaming call to the ChatGPT backend. `path` is relative to it. */
  async request(
    path: string,
    init: RequestInit,
    signal: AbortSignal,
    prefer?: string,
  ): Promise<Response> {
    // Limited accounts stay candidates: dictation and the model list have their own limits.
    const rank = (a: StoredAccount) => (a.id === prefer ? 0 : this.#limited(a.id) ? 2 : 1);
    const order = this.#order()
      .filter((entry) => !entry.signedOut)
      .sort((left, right) => rank(left) - rank(right));
    let last: Response | undefined;
    for (const candidate of order) {
      const account = await this.#fresh(candidate);
      if (!account) continue;
      const response = await this.#send(account, path, init, signal);
      if (!NEXT_ACCOUNT.has(response.status)) return response;
      last = response;
    }
    if (last) return last;
    throw new HarnessError("invalid_input", SIGN_IN_MESSAGE);
  }

  #send(account: StoredAccount, path: string, init: RequestInit, signal: AbortSignal) {
    const url = `${this.#endpoints.api}/${path}`;
    return sendAs(account, url, init, signal, () => this.refresh(account));
  }

  async #usage(account: StoredAccount): Promise<void> {
    const signal = AbortSignal.timeout(USAGE_TIMEOUT_MS);
    const fresh = await this.#fresh(account);
    if (!fresh) return;
    const response = await this.#send(fresh, "wham/usage", {}, signal);
    if (!response.ok) return;
    const limit = readUsageLimit(await response.json(), Date.now());
    if (!limit) return;
    this.#limits.set(account.id, limit);
    if (!limit.limited) clearProviderRateLimits(rateKey(account.id));
    this.#notify();
  }

  async #rotate(used: StoredAccount): Promise<StoredAccount | undefined> {
    let result: StoredAccount | undefined;
    await this.#update(async (stored) => {
      const current = stored.accounts.find((entry) => entry.id === used.id);
      if (!current || current.signedOut) return;
      // Another process may have renewed it while we waited for the lock.
      if (current.accessToken !== used.accessToken && !expiring(current)) {
        result = current;
        return;
      }
      const reply = await refreshTokens(this.#endpoints.auth, current.refreshToken);
      if (reply.ok) {
        result = Object.assign(current, reply.tokens);
        return;
      }
      if (reply.code === "refresh_token_reused") {
        const again = (await readAccounts(this.#directory)).accounts.find((a) => a.id === used.id);
        if (again && again.refreshToken !== current.refreshToken) {
          result = Object.assign(current, again);
          return;
        }
      }
      current.signedOut = true;
    });
    return result;
  }

  #fresh(account: StoredAccount): Promise<StoredAccount | undefined> {
    return expiring(account) ? this.refresh(account) : Promise.resolve(account);
  }

  /** By priority; within one, list order starting at the active account. */
  #order(): StoredAccount[] {
    const { accounts, active } = this.#stored;
    const at = Math.max(
      0,
      accounts.findIndex((entry) => entry.id === active),
    );
    const tier = ({ id, priority }: StoredAccount) =>
      (this.#resting.get(id) ?? 0) > Date.now() ? 3 : TIERS[priority ?? "normal"];
    return [...accounts.slice(at), ...accounts.slice(0, at)].sort((a, b) => tier(a) - tier(b));
  }

  #usable(account: StoredAccount): boolean {
    return !account.signedOut && !this.#limited(account.id);
  }

  async #activate(id: string): Promise<void> {
    if (id === this.#stored.active) return;
    await this.#update((stored) => {
      stored.active = id;
    });
  }

  #limited(id: string): boolean {
    return (this.#limits.get(id)?.limited?.until ?? 0) > Date.now();
  }

  /** Every open folder has its own process: accounts added in another one are only in storage. */
  async #reload(): Promise<void> {
    const before = this.#stored;
    const stored = await readAccounts(this.#directory);
    // A write that finished meanwhile is newer than what was read.
    if (this.#stored !== before || isDeepStrictEqual(before, stored)) return;
    this.#stored = stored;
    this.#notify();
  }

  async #update(change: (stored: StoredAccounts) => void | Promise<void>): Promise<void> {
    this.#stored = await updateAccounts(this.#directory, change);
    this.#notify();
  }

  #setLogin(login: ChatGptState["login"]): void {
    this.#login = login;
    this.#notify();
  }

  #notify(): void {
    if (this.#listeners.size === 0) return;
    const state = this.state();
    for (const listener of this.#listeners) listener(state);
  }
}

export const chatGptPool = new ChatGptPool();

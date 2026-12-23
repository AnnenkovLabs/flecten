import {
  CHATGPT_PROVIDER_ID,
  type ChatGptPriority,
  type ChatGptState,
} from "../../../shared/chatgpt";
import { onAgentEvent, openExternal, requestAgent } from "./desktop";
import { t } from "./i18n.svelte";
import { settings } from "./settings.svelte";
import { clone } from "./settings-utils";
import type { AgentEvent, HarnessSettings } from "./types";

type Response = Extract<AgentEvent, { type: "response" }>;
const POOLED_KEY = "flecten.chatgpt-pooled";

type Request = Parameters<typeof requestAgent>[0];

function readPooled(): boolean {
  try {
    return globalThis.localStorage?.getItem(POOLED_KEY) === "true";
  } catch {
    return false;
  }
}

/**
 * Takes the provider that signing in added into a settings draft and its baseline, so unsaved edits
 * elsewhere survive and nothing looks dirty.
 */
export function mergeSignIn(
  draft: HarnessSettings,
  baseline: HarnessSettings,
  fresh: HarnessSettings,
): void {
  const provider = fresh.providers[CHATGPT_PROVIDER_ID];
  if (!provider) return;
  const takeVoice = !draft.voice?.provider && fresh.voice?.provider;
  // The core makes ChatGPT current only when the old choice could not run.
  const takeModel =
    fresh.provider === CHATGPT_PROVIDER_ID &&
    draft.provider === baseline.provider &&
    draft.model === baseline.model;
  for (const target of [draft, baseline]) {
    target.providers[CHATGPT_PROVIDER_ID] = clone(provider);
    if (takeVoice && fresh.voice) {
      target.voice = { ...(target.voice ?? fresh.voice), provider: fresh.voice.provider };
    }
    if (takeModel) {
      target.provider = fresh.provider;
      target.model = fresh.model;
    }
  }
}

export class ChatGptStore {
  state = $state.raw<ChatGptState>({ accounts: [], login: { state: "idle" } });
  /** A request or the browser failed here, outside the login state the core reports. */
  issue = $state("");
  /** Settings as the core saved them after the latest sign-in. */
  signedIn = $state.raw<Response["settings"] | null>(null);
  now = $state(Date.now());
  #pooled = $state(readPooled());
  #loaded = false;
  #known = false;
  #adopt = false;

  get active() {
    const { accounts, activeId } = this.state;
    return accounts.find((account) => account.id === activeId) ?? accounts[0];
  }

  /** The sidebar shows all accounts together. With one account there is nothing to add up. */
  get pooled(): boolean {
    return this.#pooled && this.state.accounts.length > 1;
  }

  set pooled(value: boolean) {
    this.#pooled = value;
    try {
      localStorage.setItem(POOLED_KEY, String(value));
    } catch {
      // The choice still holds until the window closes.
    }
  }

  get loginIssue(): string {
    const { login } = this.state;
    return this.issue || (login.state === "error" ? login.error : "");
  }

  handle(event: AgentEvent): void {
    if (event.type === "chatgpt.changed") this.#apply(event.state);
    else if (event.type === "agent.exit") this.#loaded = false;
    else if (event.type === "status") {
      if (!this.#loaded) void this.#load();
      else if (this.#adopt) void this.#takeProvider();
    }
  }

  async login(): Promise<void> {
    this.issue = "";
    try {
      const { login } = await this.#request({ type: "chatgpt.login" });
      if (login.state === "pending") await openExternal(login.url);
    } catch (error) {
      this.#fail(error);
    }
  }

  async openAgain(url: string): Promise<void> {
    this.issue = "";
    await openExternal(url).catch((error) => this.#fail(error));
  }

  async cancel(): Promise<void> {
    this.issue = "";
    // Idle before the answer arrives, so a cancelled sign-in never reads as a finished one.
    this.state = { ...this.state, login: { state: "idle" } };
    await this.#request({ type: "chatgpt.login.cancel" }).catch((error) => this.#fail(error));
  }

  async remove(id: string): Promise<void> {
    this.issue = "";
    await this.#request({ type: "chatgpt.remove", id }).catch((error) => this.#fail(error));
  }

  async prioritize(id: string, priority: ChatGptPriority): Promise<void> {
    this.issue = "";
    await this.#request({ type: "chatgpt.priority", id, priority }).catch((error) =>
      this.#fail(error),
    );
  }

  async refresh(): Promise<void> {
    // The last known limits stay on screen when ChatGPT cannot be asked.
    await this.#request({ type: "chatgpt.status", refresh: true }).catch(() => undefined);
  }

  async #load(): Promise<void> {
    this.#loaded = true;
    try {
      await this.#request({ type: "chatgpt.status" });
    } catch {
      this.#loaded = false;
    }
  }

  async #request(command: Request): Promise<ChatGptState> {
    const response = await requestAgent<Response>(command);
    if (!response.chatgpt) throw new Error(t("ChatGPT sign-in is not available."));
    this.#apply(response.chatgpt);
    return response.chatgpt;
  }

  #fail(error: unknown): void {
    this.issue = error instanceof Error ? error.message : String(error);
  }

  #apply(next: ChatGptState): void {
    const before = this.state;
    const added =
      this.#known &&
      next.accounts.some(({ id }) => !before.accounts.some((account) => account.id === id));
    const finished = before.login.state === "pending" && next.login.state === "idle";
    this.#known = true;
    this.state = next;
    this.now = Date.now();
    if (next.login.state === "error" || next.accounts.length === 0) this.#adopt = false;
    else if (added || finished) this.#adopt = true;
    if (this.#adopt) void this.#takeProvider();
  }

  /** The account can arrive before its provider is saved: later changes try again. */
  async #takeProvider(): Promise<void> {
    try {
      const { settings: fresh } = await requestAgent<Response>({ type: "settings.get" });
      if (!this.#adopt || !fresh?.config.providers[CHATGPT_PROVIDER_ID]) return;
      this.#adopt = false;
      this.signedIn = fresh;
      if (!settings.open || !settings.settings || !settings.baseline) return;
      mergeSignIn(settings.settings, settings.baseline, fresh.config);
      settings.info = { ...settings.info, ...fresh.info };
      if (!settings.addOpen) return;
      settings.select(CHATGPT_PROVIDER_ID);
      settings.addOpen = false;
    } catch {
      // Opening the settings again loads the provider anyway.
    }
  }
}

export const chatgpt = new ChatGptStore();
if (typeof window !== "undefined") {
  onAgentEvent((event) => chatgpt.handle(event));
  // A window resets without any event from the core.
  setInterval(() => (chatgpt.now = Date.now()), 30_000);
}

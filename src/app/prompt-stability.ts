import { splitSystemParts } from "../context/prompt-budget";
import type { HooksConfig } from "../core/hooks/types";
import type { Event } from "../core/types";
import type { ToolRegistry } from "../tools/registry";
import type { SystemPrompt } from "./session-config";

/** Returns true when at least one hook rule is configured. */
export function hasConfiguredHooks(hooks: HooksConfig | undefined): boolean {
  if (!hooks) return false;
  return Object.values(hooks).some((list) => Array.isArray(list) && list.length > 0);
}

/**
 * Freezes `system` and `systemParts` on active sessions across background `beforeRun()`
 * refreshes when only dynamic git/date environment metadata changed, preserving KV-cache hits.
 */
export class PromptStability {
  readonly #sessions = new Map<string, SystemPrompt>();
  #lastStaticKey = "";

  constructor(initialPrompt?: SystemPrompt, initialTools?: ToolRegistry) {
    if (initialPrompt && initialTools)
      this.#lastStaticKey = this.#staticKey(initialPrompt, initialTools);
  }

  seed(prompt: SystemPrompt, tools: ToolRegistry): void {
    this.#lastStaticKey = this.#staticKey(prompt, tools);
  }

  #staticKey(prompt: SystemPrompt, tools: ToolRegistry): string {
    const staticText = splitSystemParts(prompt.system, prompt.systemParts).staticText;
    return `${staticText}\0${JSON.stringify(tools.specs())}`;
  }

  note(event: Event, prompt: SystemPrompt): void {
    if (event.type === "session.started" || event.type === "message.finished") {
      if (!this.#sessions.has(event.sessionId)) {
        this.#sessions.set(event.sessionId, prompt);
      }
      return;
    }
    if (event.type === "history.edited" || event.type === "history.selected") {
      this.#sessions.delete(event.sessionId);
    }
  }

  forget(sessionId: string): void {
    this.#sessions.delete(sessionId);
  }

  current(sessionId: string | undefined, fallback: SystemPrompt): SystemPrompt {
    if (!sessionId) return fallback;
    return this.#sessions.get(sessionId) ?? fallback;
  }

  /** Computes whether static prompt/tool state changed across a refresh cycle. */
  beginRefresh(nextPrompt: SystemPrompt, tools: ToolRegistry, explicit: boolean): boolean {
    const nextKey = this.#staticKey(nextPrompt, tools);
    const staticChanged = this.#lastStaticKey.length > 0 && nextKey !== this.#lastStaticKey;
    this.#lastStaticKey = nextKey;
    return explicit || staticChanged;
  }

  resolve(
    sessionId: string | undefined,
    nextPrompt: SystemPrompt,
    forceUpdate: boolean,
  ): SystemPrompt {
    if (!sessionId) return nextPrompt;
    const frozen = this.#sessions.get(sessionId);
    if (!frozen) return nextPrompt;
    if (forceUpdate) {
      this.#sessions.set(sessionId, nextPrompt);
      return nextPrompt;
    }
    return frozen;
  }

  fields(prompt: SystemPrompt) {
    return { system: prompt.system, systemParts: prompt.systemParts, promptStamp: prompt.stamp };
  }
}

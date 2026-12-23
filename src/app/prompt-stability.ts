import type { HooksConfig } from "../core/hooks/types";
import type { Event } from "../core/types";
import type { ToolRegistry } from "../tools/registry";
import { LIVE_TEXT_TOOLS } from "../tools/tool-search";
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
  readonly #roleSessions = new Map<string, { prompt: SystemPrompt; staticKey: string }>();
  #lastStaticKey = "";

  constructor(initialPrompt?: SystemPrompt, initialTools?: ToolRegistry) {
    if (initialPrompt && initialTools)
      this.#lastStaticKey = this.#staticKey(initialPrompt, initialTools);
  }

  seed(prompt: SystemPrompt, tools: ToolRegistry): void {
    this.#lastStaticKey = this.#staticKey(prompt, tools);
  }

  #staticKey(prompt: SystemPrompt, tools: ToolRegistry): string {
    const parts = prompt.systemParts;
    const staticText =
      parts && parts.length > 0
        ? parts
            .filter((part) => !part.dynamic && !part.sessionFrozen)
            .map((part) => part.text.trim())
            .filter((text) => text.length > 0)
            .join("\n\n")
        : prompt.system;
    // An open chat keeps the live descriptions it started with, so they change nothing for it.
    const specs = tools
      .staticSpecs()
      .map((spec) => (LIVE_TEXT_TOOLS.has(spec.name) ? { ...spec, description: "" } : spec));
    return `${staticText}\0${JSON.stringify(specs)}`;
  }

  note(event: Event, prompt: SystemPrompt): void {
    if (event.type === "session.started" || event.type === "message.finished") {
      if (!this.#sessions.has(event.sessionId)) {
        this.#sessions.set(event.sessionId, prompt);
      }
      return;
    }
    if (event.type === "history.edited" || event.type === "history.selected") {
      this.forget(event.sessionId);
    }
  }

  forget(sessionId: string): void {
    this.#sessions.delete(sessionId);
    this.#roleSessions.delete(`${sessionId}:talker`);
    this.#roleSessions.delete(`${sessionId}:worker`);
  }

  /**
   * Freezes Talker/Worker system prompts per session across background refreshes while static
   * prompt text and tool specs remain unchanged, preventing git/date drift from busting KV cache.
   */
  stabilizeRole(
    sessionId: string | undefined,
    role: "talker" | "worker",
    nextPrompt: SystemPrompt,
    tools: ToolRegistry,
    forceUpdate = false,
    /** The folder the role works in: a chat that moved must not keep a prompt naming the old one. */
    folder = "",
  ): SystemPrompt {
    if (!sessionId) return nextPrompt;
    const key = `${sessionId}:${role}`;
    const staticKey = `${folder}\0${this.#staticKey(nextPrompt, tools)}`;
    const existing = this.#roleSessions.get(key);
    if (existing && !forceUpdate && existing.staticKey === staticKey) {
      return existing.prompt;
    }
    this.#roleSessions.set(key, { prompt: nextPrompt, staticKey });
    return nextPrompt;
  }

  /** True when the chat keeps a frozen prompt, so the git/date block of a refresh is never read. */
  frozen(sessionId: string | undefined): boolean {
    return sessionId !== undefined && this.#sessions.has(sessionId);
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

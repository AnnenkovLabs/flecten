import notice from "../../prompts/mcp-app-context.md" with { type: "text" };
import type { ContextReference } from "../core/context-reference";

const MAX_SESSIONS = 32;
const MAX_WIDGETS = 8;
const MAX_TEXT = 8000;

/** What widgets tell the model, held until the person's next message. */
export class McpAppContexts {
  readonly #sessions = new Map<string, Map<string, { server: string; text: string }>>();

  /** Each call replaces the last text of its widget; empty text removes it. */
  set(sessionId: string, callId: string, server: string, text: string): void {
    const widgets = this.#sessions.get(sessionId) ?? new Map();
    widgets.delete(callId);
    if (text) widgets.set(callId, { server, text: text.slice(0, MAX_TEXT) });
    if (widgets.size > MAX_WIDGETS) widgets.delete(widgets.keys().next().value ?? "");
    this.#sessions.delete(sessionId);
    if (widgets.size) this.#sessions.set(sessionId, widgets);
    if (this.#sessions.size > MAX_SESSIONS)
      this.#sessions.delete(this.#sessions.keys().next().value ?? "");
  }

  take(sessionId: string): ContextReference[] {
    const widgets = this.#sessions.get(sessionId);
    this.#sessions.delete(sessionId);
    return [...(widgets?.values() ?? [])].map(({ server, text }) => ({
      kind: "mcp-app",
      source: server,
      label: `Widget of ${server}`,
      text: `${notice.trim()}\n\n${text}`,
    }));
  }
}

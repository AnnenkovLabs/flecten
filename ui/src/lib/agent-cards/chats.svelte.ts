import { onAgentEvent, requestAgent, sendAgent } from "../desktop";
import { t } from "../i18n.svelte";

const START_TIMEOUT_MS = 30_000;

/** Suggested chats by the id they get, shared so a card keeps its state while the thread scrolls. */
class SuggestedChats {
  exists = $state<Record<string, boolean>>({});
  starting = $state<Record<string, boolean>>({});
  errors = $state<Record<string, string>>({});

  /** A chat may be too old for the sidebar list, so the whole index is asked by its id. */
  async check(id: string): Promise<void> {
    try {
      const response = await requestAgent({ type: "sessions.list", query: id });
      // The query also matches titles and prompts that mention the id.
      this.exists[id] = Boolean(response.sessions?.some((session) => session.id === id));
    } catch {
      this.exists[id] = false;
    }
  }

  /** Resolves to whether the chat started. */
  async start(id: string, title: string, brief: string): Promise<boolean> {
    if (this.starting[id] || this.exists[id]) return false;
    delete this.errors[id];
    this.starting[id] = true;
    const requestId = `card_${crypto.randomUUID()}`;
    const { promise, resolve } = Promise.withResolvers<boolean>();
    const done = (error?: string) => {
      clearTimeout(timer);
      stop();
      delete this.starting[id];
      if (error) this.errors[id] = error;
      resolve(!error);
    };
    const stop = onAgentEvent((event) => {
      if (event.type === "session.started" && event.sessionId === id) {
        this.exists[id] = true;
        done();
        // The name can only be set once the chat's log holds its start.
        void requestAgent({ type: "sessions.rename", id, title }).catch(() => undefined);
      } else if (event.type === "error" && event.sessionId === id) done(event.message);
      else if (event.type === "response" && event.requestId === requestId && !event.ok)
        done(event.error ?? t("The chat did not start."));
    });
    const timer = setTimeout(() => done(t("The chat did not start.")), START_TIMEOUT_MS);
    const sent = sendAgent({
      type: "run",
      sessionId: id,
      prompt: brief,
      requestId,
      clientId: requestId,
    });
    if (!sent) done(t("The core is only available in the app. Open the Electron window."));
    return promise;
  }
}

export const suggestedChats = new SuggestedChats();

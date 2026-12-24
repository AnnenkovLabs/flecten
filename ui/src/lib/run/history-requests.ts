import type { AgentEvent } from "../agent-protocol";
import type { ContextReference } from "../composer/context-types";
import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import type { ReasoningEffort } from "../types";
import { type AgentReplay, attachedEvents } from "./attach";

export type HistoryCommand =
  | {
      type: "events.replay";
      requestId: string;
      sessionId: string;
      paged?: boolean;
      pageToken?: string;
    }
  | {
      type: "sessions.get";
      paged?: boolean;
      pageToken?: string;
      versionsOnly?: boolean;
      requestId: string;
      id: string;
    }
  | {
      type: "sessions.edit";
      acknowledgeOnly?: boolean;
      requestId: string;
      id: string;
      messageId: string;
      text: string;
      reasoning?: ReasoningEffort;
      difficulty?: import("../../../../shared/difficulty").Difficulty;
      attachments?: string[];
      contexts?: ContextReference[];
      inlineImages?: import("../../../../shared/inline-images").InlineImage[];
      retainedAttachments?: string[];
    }
  | {
      type: "sessions.branch";
      acknowledgeOnly?: boolean;
      requestId: string;
      id: string;
      messageId: string;
      variantId: string;
    };

type HistoryPage = { events?: AgentEvent[]; nextPage?: string };

async function collect<T extends HistoryPage>(
  first: T,
  read: (token: string) => Promise<T | undefined>,
  current: () => boolean,
): Promise<T> {
  if (first.nextPage === undefined) return first;
  const events = [...(first.events ?? [])];
  const seen = new Set<string>();
  let token = first.nextPage;
  while (current()) {
    if (typeof token !== "string" || !token || seen.has(token)) {
      throw new Error(t("The core returned an invalid response."));
    }
    seen.add(token);
    const page = await read(token);
    if (!current()) break;
    if (!page?.events?.length) throw new Error(t("The core returned an invalid response."));
    for (const event of page.events) events.push(event);
    if (page.nextPage === undefined) break;
    token = page.nextPage;
  }
  const { nextPage: _cursor, ...rest } = first;
  return { ...rest, events } as T;
}

async function loadHistory(id: string, current: () => boolean) {
  const read = (pageToken?: string) =>
    requestAgent({ type: "sessions.get", id, paged: true, ...(pageToken ? { pageToken } : {}) });
  return collect(await read(), read, current);
}

async function loadReplay(
  sessionId: string,
  current: () => boolean,
): Promise<AgentReplay | undefined> {
  const read = async (pageToken?: string) =>
    (
      await requestAgent({
        type: "events.replay",
        sessionId,
        paged: true,
        ...(pageToken ? { pageToken } : {}),
      })
    ).replay;
  const first = await read();
  return first && collect(first, read, current);
}

/** Everything needed to show a chat. The replay is read second, so it is never behind the log. */
export async function loadChat(id: string, current: () => boolean) {
  const stored = await loadHistory(id, current);
  const replay = current() ? await loadReplay(id, current).catch(() => undefined) : undefined;
  const events = attachedEvents(stored.events ?? [], replay);
  return { events, replay, messageVersions: stored.messageVersions };
}

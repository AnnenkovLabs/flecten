import { getContext, setContext } from "svelte";
import { z } from "zod";
import {
  type BrowserDrawing,
  type BrowserHandoff,
  HANDOFF_KINDS,
} from "../../../../shared/browser";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";
import type { BrowserStore } from "./store.svelte";

/** What a request card in the chat needs: the browser, and how to show it to the person. */
export interface BrowserRequests {
  store: BrowserStore;
  /** False where there is no browser pane, as on the phone. */
  canOpen(): boolean;
  /** A chat standing beside the main one takes its place first: the pane shows the main chat's browser. */
  open(chat: string): void;
  /** The main chat. */
  chat(): string;
  /** Keeps a drawing's picture; the returned call sends it as the person's next message. */
  keep(chat: string, drawn: BrowserDrawing, page: string): Promise<(marked: string) => void>;
}

const key = Symbol("browser-requests");
export const provideBrowserRequests = (requests: BrowserRequests): void =>
  void setContext<BrowserRequests>(key, requests);
export const browserRequests = (): BrowserRequests | undefined => getContext(key);

/** The button is named after the job; the line that stays says it was done. */
const KINDS: Record<BrowserHandoff["kind"], { action: MessageKey; done: MessageKey }> = {
  "sign-in": { action: "Sign in", done: "Signed in on {0}" },
  code: { action: "Enter the code", done: "Code entered on {0}" },
  verification: { action: "Pass the check", done: "Check passed on {0}" },
  payment: { action: "Pay", done: "Paid on {0}" },
  choice: { action: "Choose", done: "Chosen on {0}" },
  review: { action: "Review and send", done: "Reviewed on {0}" },
  other: { action: "Open", done: "Done on {0}" },
};

export const requestAction = (kind: BrowserHandoff["kind"]): string => t(KINDS[kind].action);

/** The chat has an open card, so the rest of its thread stays quiet about it. */
export const requestOpen = (requests: BrowserRequests | undefined, chat?: string): boolean =>
  Boolean(requests?.canOpen() && requests.store.states[chat ?? requests.chat()]?.handoff);

const Outcomes = z.object({
  handoffs: z.array(
    z.object({
      kind: z.enum(HANDOFF_KINDS),
      site: z.string(),
      outcome: z.enum(["done", "declined", "timeout"]),
    }),
  ),
});

/** The folded lines of a finished `browser_act` call, one per request it made. */
export function requestLines(resultData: unknown): { done: boolean; text: string }[] {
  const parsed = Outcomes.safeParse(resultData);
  if (!parsed.success) return [];
  return parsed.data.handoffs.map(({ kind, site, outcome }) => ({
    done: outcome === "done",
    text:
      outcome === "done"
        ? t(KINDS[kind].done, [site])
        : outcome === "declined"
          ? t("Skipped")
          : t("No answer"),
  }));
}

/** Whether a call's steps ask the person for something. */
export function asksPerson(input: unknown): boolean {
  const steps = (input as { steps?: unknown } | undefined)?.steps;
  return Array.isArray(steps) && steps.some((step) => step?.do === "handoff");
}

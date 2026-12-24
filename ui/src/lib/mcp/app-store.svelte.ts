import type { Grant } from "./app-host";

/** What outlives a widget that the windowed thread has removed. Kept in memory only. */
interface Kept {
  uri?: string;
  height?: number;
  state?: Record<string, unknown> | null;
}

const calls = new Map<string, Kept>();
/** Last known height of each tool's widget, so a new one starts at about the right size. */
const heights = new Map<string, number>();
const grants = new Map<string, Grant>();

export function kept(callId: string): Kept {
  let entry = calls.get(callId);
  if (!entry) {
    entry = {};
    calls.set(callId, entry);
  }
  return entry;
}

export const keptUri = (callId: string): string | undefined => calls.get(callId)?.uri;

export const toolHeight = (server: string, tool: string): number | undefined =>
  heights.get(JSON.stringify([server, tool]));

export function rememberHeight(callId: string, server: string, tool: string, height: number): void {
  kept(callId).height = height;
  heights.set(JSON.stringify([server, tool]), height);
}

export function grantFor(sessionId: string, server: string): Grant {
  const key = JSON.stringify([sessionId, server]);
  let grant = grants.get(key);
  if (!grant) {
    grant = { tools: new Set(), hosts: new Set() };
    grants.set(key, grant);
  }
  return grant;
}

export interface ContextNote {
  callId: string;
  server: string;
  serverName: string;
  /** It travels with the next message, so a newer message of the person takes it off. */
  at: number;
}

export const widgetNotes = $state<{
  context: Record<string, ContextNote[]>;
  /** Name of the service whose widget last wrote into the draft of a chat. */
  added: Record<string, string>;
}>({ context: {}, added: {} });

export function setContextNote(sessionId: string, note: ContextNote | { callId: string }): void {
  const rest = (widgetNotes.context[sessionId] ?? []).filter(
    (entry) => entry.callId !== note.callId,
  );
  widgetNotes.context[sessionId] = "server" in note ? [...rest, note] : rest;
}

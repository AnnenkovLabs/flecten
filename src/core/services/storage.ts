import type { Event, RunStopReason, SessionId } from "../types";

/** What the journal says about unfinished work, kept in the index so it is not read for this. */
export interface SessionAttention {
  /** An approval or a question is open. */
  waiting: boolean;
  acceptance?: "accepted" | "stopped" | undefined;
}
export interface SessionSummary {
  id: string;
  title: string;
  customTitle?: boolean | undefined;
  project: string;
  createdAt: string;
  updatedAt: string;
  stopReason?: RunStopReason | undefined;
  running?: boolean | undefined;
  interrupted?: boolean | undefined;
  messageCount: number;
  tokens?: number | undefined;
  lastPrompt: string;
  /** The chat that started this one. */
  startedBy?: import("../../../shared/chats").StartedBy | undefined;
  /** Absent in summaries written before the field existed. */
  attention?: SessionAttention | undefined;
  /** Read from the session folder at listing; absent for a chat that never moved. */
  moved?: Pick<import("../../../shared/moves").MoveMark, "state" | "peer"> | undefined;
}
export interface SessionListOptions {
  query?: string;
  limit?: number;
  offset?: number;
}
export interface ForkSessionOptions {
  sequence?: number;
  turn?: number;
  /** Keep the conversation through the reply to this user message, counted from 1. */
  message?: number;
  title?: string;
}
export interface EventEnvelope {
  seq: number;
  ts: string;
  schemaVersion: number;
  sessionId: SessionId;
  event: Event;
}
/** Journal and index backend. Media, checkpoints and queue files remain workspace-owned. */
export type StorageRequest =
  | { operation: "append"; event: Event }
  | { operation: "read"; sessionId: string }
  | { operation: "list"; options: SessionListOptions }
  | { operation: "rename"; sessionId: string; title: string; source?: "auto" | "user" | undefined }
  | { operation: "delete"; sessionId: string }
  | { operation: "fork"; sessionId: string; options: ForkSessionOptions };

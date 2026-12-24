import type { SessionState } from "../../../shared/session-state";
import type { HarnessService } from "../service";
import type { LeafSessionEvent, Message, SessionId } from "../types";
import type { UsagePrice } from "./budget";
import type { SessionOptions } from "./options";

/** Cheap counters for the task list: is it running and what waits in it. */
export interface SessionPeek {
  running: boolean;
  turns: number;
  queue: number;
  approvals: number;
  jobs: number;
  state?: SessionState | undefined;
}

export type AuxiliaryUsage = Extract<LeafSessionEvent, { type: "usage" | "usage.unavailable" }>;

export interface SessionHandle extends HarnessService {
  update(next: Partial<SessionOptions>): void;
  isBusy(): boolean;
  /** A run is in progress; background commands alone do not count. Absent: same as `isBusy`. */
  isRunning?(): boolean;
  peek(): SessionPeek;
  /** A tool call of this session waits for this approval. */
  waitsFor(approvalId: string): boolean;
  getSessionId(): SessionId | undefined;
  getHistory(): readonly Message[];
  accountUsage?(event: AuxiliaryUsage, price: UsagePrice): void;
  appendHistory?(...messages: Message[]): void;
  /** Writes what happened so far. It does not wait for work in progress. */
  flush(): Promise<void>;
  /** Resolves when no idle compaction is rewriting the history. */
  settled?(): Promise<void>;
  dispose(): Promise<void>;
}

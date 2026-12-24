import type { Actor } from "../../../shared/actor";
import type { Difficulty } from "../../../shared/difficulty";
import type { SessionState } from "../../../shared/session-state";
import type { TerminalManager } from "../../terminal/manager";
import type { AttachmentSnapshot } from "../attachment-reference";
import type { ContextReference } from "../context-reference";
import type { GoalState } from "../goal/state";
import type { ToolCalls } from "../loop/calls";
import type { RunQueue } from "../queue/queue";
import type { SteeringController } from "../queue/steering";
import type { SubagentTasks } from "../subagents/tasks";
import type { Event, Message, SessionId, Usage } from "../types";
import type { ApprovalWaiters } from "./approvals";
import type { RunBudget } from "./budget";
import type { SessionCompaction } from "./compaction";
import type { SessionOptions } from "./options";
import type { QuestionWaiters } from "./questions";

export interface RunExtras {
  queueId?: string;
  resumed?: boolean;
  continuation?: boolean;
  internal?: boolean;
  actor?: Actor;
  orchestrator?: string;
  startedBy?: import("../../../shared/chats").StartedBy;
  summaryWake?: true;
  /** When a queued message was written. */
  writtenAt?: number;
  voiceShare?: number;
  surface?: "vr";
  difficulty?: Difficulty;
  contexts?: ContextReference[];
  inlineImages?: import("../../../shared/inline-images").InlineImage[];
  attachmentSnapshot?: AttachmentSnapshot;
}

export interface ActiveRun {
  sessionId: SessionId;
  summaryWake?: true;
  controller: AbortController;
  stop: AbortController;
  turns: number;
  usage: Usage;
  budget: RunBudget;
}

/** What the command dispatcher may read and change inside one session handle. */
export interface SessionRuntime {
  readonly options: SessionOptions;
  readonly queue: RunQueue;
  readonly steering: SteeringController;
  readonly approvals: ApprovalWaiters;
  readonly questions: QuestionWaiters;
  readonly compaction: SessionCompaction;
  readonly calls: ToolCalls;
  readonly subagents: SubagentTasks;
  readonly terminals: TerminalManager;
  reads(): import("../../tools/util/read-tracker").ReadTracker;
  active(): ActiveRun | undefined;
  busy(): boolean;
  state(): SessionState | undefined;
  sessionId(): SessionId | undefined;
  reserveSessionId(): SessionId;
  history(): Message[];
  /** The history, read from disk first if this handle has not used it yet. */
  loadHistory(): Promise<Message[]>;
  goal(): GoalState | undefined;
  emit(event: Event): void;
  saveQueue(): Promise<void>;
}

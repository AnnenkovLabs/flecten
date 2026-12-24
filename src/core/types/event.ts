import type { Actor } from "../../../shared/actor";
import type { CompactionProgress, CompactionTrigger } from "../../../shared/compaction";
import type { Difficulty } from "../../../shared/difficulty";
import type { HistoryEdited, HistorySelected } from "../../../shared/message-branches";
import type { ModelSelected } from "../../../shared/model-choice";
import type { PendingQuestion, QuestionResolution } from "../../../shared/question";
import type { SessionState } from "../../../shared/session-state";
import type { SubagentEnvelope } from "../../../shared/subagents";
import type { TaskProgress } from "../../../shared/task-progress";
import type { TwinActivity } from "../../../shared/twin-activity";
import type { WorkerAcceptance } from "../../../shared/worker-assignment";
import type { ContextSummary } from "../../context";
import type { ProviderResponse } from "../../providers/response";
import type { ApprovalChoice, PermissionAction, PermissionRisk } from "../../security/types";
import type { JobView } from "../../tools/jobs/view";
import type { AttachmentReference, AttachmentSnapshot } from "../attachment-reference";
import type { ContextReference } from "../context-reference";
import type { HookRun } from "../hooks/types";
import type { MemoryDelivery } from "../memory/command";
import type { MessageTime } from "../message-time";
import type { PromptStamp } from "../prompt";
import type { SessionId } from "./ids";
import type { Usage } from "./message";
import type { ReasoningEffort, SentEffort } from "./reasoning";
import type { BudgetView, RunResult } from "./session";
import type { ToolCall, ToolResult } from "./tool";

export type Event =
  SessionEvent | { type: "worker.event"; sessionId: SessionId; event: SessionEvent };
export type SessionEvent = LeafSessionEvent | SubagentEnvelope<LeafSessionEvent>;
export type LeafSessionEvent =
  | {
      type: "subagent.update";
      sessionId: string;
      update: import("../../../shared/subagents").SubagentUpdate;
    }
  | { type: "task.progress"; sessionId: SessionId; progress: TaskProgress }
  | { type: "guard.stuck"; sessionId: SessionId }
  | { type: "verification.finished"; sessionId: SessionId; exitCode: number | null }
  | { type: "task.budget"; sessionId: SessionId; budget: BudgetView }
  | {
      type: "usage.unavailable";
      sessionId: SessionId;
      purpose?: "translation" | "vision" | "compaction" | "small_tasks" | "progress" | "vr_scene";
      provider?: string;
      model?: string;
    }
  | {
      type: "context.summary.failed";
      sessionId: SessionId;
      stage: "provider" | "schema" | "disabled";
      reason: string;
    }
  | { type: "provider.response"; sessionId: SessionId; response: ProviderResponse }
  | HistoryEdited
  | HistorySelected
  | ModelSelected
  | { type: "worker.acceptance"; sessionId: SessionId; acceptance: WorkerAcceptance }
  | { type: "twin.activity"; sessionId: SessionId; activity: TwinActivity }
  | {
      type: "memory.context";
      sessionId: SessionId;
      text: MemoryDelivery["text"];
      references: MemoryDelivery["references"];
    }
  | {
      type: "input.translated";
      sessionId: SessionId;
      input: string;
      language: string;
      system?: PromptStamp;
    }
  | { type: "translation.failed"; sessionId: SessionId; message: string }
  | { type: "session.state"; sessionId: SessionId; state: SessionState }
  | {
      type: "session.started";
      sessionId: SessionId;
      provider: string;
      model: string;
      role?: "talker" | "worker";
      prompt: string;
      /** Exact text the model received when it differs from the prompt (slash expansion, attachments, memory). */
      input?: string;
      attachments?: AttachmentReference[];
      attachmentSnapshot?: AttachmentSnapshot;
      contexts?: ContextReference[];
      reasoning?: ReasoningEffort;
      effort?: SentEffort;
      /** Share of the prompt that was dictated, 0 to 100. */
      voiceShare?: number;
      surface?: "vr";
      /** When the message reached the model. The model read `note` right after the message. */
      time?: MessageTime;
      /** Mode in force for this run; absent in chats that never left Standard. */
      difficulty?: Difficulty;
      variant?: string;
      /** Version, hash and budget of the system prompt this run used. */
      system?: PromptStamp;
      /** Queue item this run came from; a restored queue never sends it again. */
      queueId?: string;
      /** The run continues a task that a crash or restart interrupted. */
      resumed?: boolean;
      /** The run continues stopped or failed work silently without adding a user message. */
      continuation?: boolean;
      internal?: boolean;
      actor?: Actor;
      orchestrator?: string;
      startedBy?: import("../../../shared/chats").StartedBy;
      budget?: BudgetView;
    }
  | { type: "turn.started"; sessionId: SessionId; turn: number }
  /** Durable position of the first visible text fragment, before concurrent Worker calls. */
  | { type: "message.started"; sessionId: SessionId }
  | { type: "message.delta"; sessionId: SessionId; text: string }
  | { type: "reasoning.delta"; sessionId: SessionId; text: string }
  | {
      type: "message.finished";
      sessionId: SessionId;
      text: string;
      reasoning: string;
      toolCalls: ToolCall[];
      /** Opaque native response metadata needed to continue the same provider conversation. */
      providerData?: unknown;
      summary?: string;
      complete?: boolean;
      display?: { text: string; reasoning: string; summary?: string };
    }
  | { type: "message.reset"; sessionId: SessionId; reason: string }
  | {
      /** Failover: a fallback model answers because the configured one failed with `reason`. */
      type: "model.fallback";
      sessionId: SessionId;
      provider: string;
      model: string;
      reason: string;
    }
  | {
      /** The request failed and goes out again at `until`; transient, never written to disk. */
      type: "provider.retry";
      sessionId: SessionId;
      kind: string;
      attempt: number;
      delayMs: number;
      until: number;
      reason: string;
    }
  | {
      type: "tool_call.progress";
      sessionId: SessionId;
      index: number;
      name?: string;
      delta?: string;
    }
  | {
      type: "tool.output";
      sessionId: SessionId;
      callId: string;
      text: string;
      image?: import("../../../shared/image-generation").ImageProgress;
    }
  | { type: "tool.started"; sessionId: SessionId; call: ToolCall }
  | {
      type: "tool.explained";
      sessionId: SessionId;
      callId: string;
      explanation: string;
    }
  | {
      type: "session.titled";
      sessionId: SessionId;
      title: string;
      source: "auto" | "user";
    }
  | {
      type: "tool.finished";
      sessionId: SessionId;
      call: ToolCall;
      result: ToolResult;
    }
  | {
      type: "steer.applied";
      sessionId: SessionId;
      effort?: SentEffort;
      voiceShare?: number;
      surface?: "vr";
      text: string;
      input?: string;
      time?: MessageTime;
      actor?: Actor;
      orchestrator?: string;
      attachments?: AttachmentReference[];
      attachmentSnapshot?: AttachmentSnapshot;
      contexts?: ContextReference[];
      queueId?: string;
    }
  | {
      /** A harness notice reached the model, for example a finished background job. */
      type: "notice.applied";
      sessionId: SessionId;
      text: string;
      internal?: boolean;
      moduleReferences?: import("../../../shared/modules").ModuleReference[];
      skillReferences?: import("../../../shared/skills").SkillReference[];
      attachments?: AttachmentReference[];
      attachmentSnapshot?: AttachmentSnapshot;
    }
  | {
      /** Time, elapsed and remaining, as the model read it after the last result of a tool batch. */
      type: "clock.applied";
      sessionId: SessionId;
      text: string;
    }
  | { type: "job.started"; sessionId: SessionId; job: JobView }
  | {
      type: "job.finished";
      sessionId: SessionId;
      job: JobView;
      /** The user asked to hear about finished jobs (terminal.notifyOnExit). */
      notify: boolean;
      checkpoint?: unknown;
    }
  | { type: "budget"; sessionId: SessionId; budget: BudgetView }
  | {
      /** The sidecar stopped while this run was active; the run can be resumed. */
      type: "run.interrupted";
      sessionId: SessionId;
      at: number;
      reason: string;
    }
  | ({ type: "context.compaction"; sessionId: SessionId } & CompactionProgress)
  | {
      type: "context.compacted";
      sessionId: SessionId;
      id?: string;
      trigger?: CompactionTrigger;
      /** The model gave no summary, so the core built a simpler one itself. */
      fallback?: boolean;
      summary: string;
      displaySummary?: string;
      contextSummary?: ContextSummary;
      /** Time of the latest message inside `summary`. */
      sentAt?: number;
      /** Mode restated inside `summary`. */
      difficulty?: Difficulty;
      pruned: number;
      before?: number;
      after?: number;
      kept?: number;
      page?: number;
      path?: string;
      source?: "model" | "deterministic";
      focus?: string;
    }
  | {
      type: "context.rewound";
      sessionId: SessionId;
      summary: string;
      next: string;
      focus?: string;
    }
  | {
      type: "context.usage";
      sessionId: SessionId;
      used: number;
      window: number;
      reserve: number;
      source: "estimate" | "provider";
    }
  | {
      type: "usage";
      sessionId: SessionId;
      usage: Usage;
      purpose?: "translation" | "vision" | "compaction" | "small_tasks" | "progress" | "vr_scene";
      provider?: string;
      model?: string;
      durationMs?: number;
    }
  | { type: "hook.finished"; sessionId: SessionId; hook: HookRun }
  | {
      type: "turn.finished";
      sessionId: SessionId;
      turn: number;
      reason: string;
    }
  | { type: "session.finished"; sessionId: SessionId; result: RunResult }
  | {
      /** A tool call waits for the user's answer; it is denied at `expiresAt`. */
      type: "approval.requested";
      sessionId: SessionId;
      approval: PendingApprovalView;
    }
  | {
      type: "approval.resolved";
      sessionId: SessionId;
      id: string;
      choice: ApprovalChoice;
      by: "user" | "timeout" | "aborted" | "policy" | "persistence";
      feedback?: string;
      sessionGrant?: import("../../security/session-grant").SessionGrant;
    }
  | {
      type: "question.requested";
      sessionId: SessionId;
      question: PendingQuestion;
    }
  | {
      type: "question.resolved";
      sessionId: SessionId;
      resolution: QuestionResolution;
    }
  /** Plan mode of the chat: nothing may be changed while it is on. */
  | { type: "plan.changed"; sessionId: SessionId; active: boolean; approved?: string }
  | {
      type: "error";
      sessionId?: SessionId;
      code: string;
      message: string;
      reason?: string;
      status?: number;
      providerCode?: string;
      /** Set when a provider limit ended the run. */
      limit?: "rate" | "five_hour" | "weekly" | "billing" | "model_quota";
      resetAt?: number;
    };

export type EventType = Event["type"];

export interface PendingApprovalView {
  humanOnly?: boolean;
  id: string;
  action: PermissionAction;
  tool: string;
  target: string;
  reason: string;
  risks?: PermissionRisk[];
  callId?: string;
  createdAt: number;
  expiresAt: number;
  cwd?: string;
  paths?: string[];
  requestReason?: string;
  grantLabel?: string;
  actor?: string;
  arguments?: Array<{ name: string; value: string }>;
}

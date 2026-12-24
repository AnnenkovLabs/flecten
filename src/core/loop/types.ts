import type { Actor } from "../../../shared/actor";
import type { Difficulty } from "../../../shared/difficulty";
import type { CompactionState, ContextSummary } from "../../context";
import type { ProviderResponse } from "../../providers/response";
import type { ModelProvider } from "../../providers/types";
import type { ToolRegistry } from "../../tools/registry";
import type { ToolContext } from "../../tools/types";
import type { LanguageRun } from "../../translation/run";
import type { AttachmentReference, AttachmentSnapshot } from "../attachment-reference";
import type { ContextReference } from "../context-reference";
import type { DictionaryRuntime } from "../dictionary/runtime";
import type { RetryPolicy } from "../goal/retry";
import type { GoalState } from "../goal/state";
import type { RetryFailureKind } from "../goal/types";
import type { HookRunner } from "../hooks/runner";
import type { HookRun } from "../hooks/types";
import type { MemoryDelivery } from "../memory/command";
import type { MemoryRuntime } from "../memory/runtime";
import type { MessageTime } from "../message-time";
import type { PageWriter } from "../pages/writer";
import type { ImagePart, Message, ReasoningEffort, ToolCall, ToolResult, Usage } from "../types";
import type { SentEffort } from "../types/reasoning";
import type { ToolCalls } from "./calls";
import type { CompactionRequest } from "./context";

export type LoopEvent =
  | {
      type: "usage.unavailable";
      purpose?: "translation" | "vision" | "compaction" | "small_tasks" | "progress";
      provider?: string;
      model?: string;
    }
  | { type: "provider.response"; response: ProviderResponse }
  | ({ type: "memory.context" } & MemoryDelivery)
  | { type: "translation.failed"; message: string }
  | { type: "context.summary.failed"; stage: "provider" | "schema" | "disabled"; reason: string }
  | { type: "guard.stuck" }
  | { type: "verification.finished"; exitCode: number | null }
  | { type: "turn.started"; turn: number }
  | { type: "message.started" }
  | { type: "message.delta"; text: string }
  | { type: "reasoning.delta"; text: string }
  | {
      type: "message.finished";
      text: string;
      reasoning: string;
      toolCalls: ToolCall[];
      providerData?: unknown;
      summary?: string;
      complete?: boolean;
      display?: { text: string; reasoning: string; summary?: string };
    }
  | { type: "message.reset"; reason: string }
  | {
      /** A fallback model answers this request because the configured one failed. */
      type: "model.fallback";
      provider: string;
      model: string;
      reason: string;
    }
  | {
      type: "provider.retry";
      kind: RetryFailureKind | "model_output";
      attempt: number;
      delayMs: number;
      /** Epoch ms when the next request goes out. */
      until: number;
      reason: string;
    }
  | {
      type: "tool_call.progress";
      index: number;
      name?: string;
      delta?: string;
    }
  | {
      type: "tool.output";
      callId: string;
      text: string;
      image?: import("../../../shared/image-generation").ImageProgress;
    }
  | { type: "tool.started"; call: ToolCall }
  | { type: "tool.finished"; call: ToolCall; result: ToolResult }
  | {
      type: "steer.applied";
      text: string;
      input?: string;
      time?: MessageTime;
      effort?: SentEffort;
      voiceShare?: number;
      surface?: "vr";
      queueId?: string;
      actor?: Actor;
      orchestrator?: string;
      attachments?: AttachmentReference[];
      attachmentSnapshot?: AttachmentSnapshot;
      contexts?: ContextReference[];
    }
  | {
      type: "notice.applied";
      text: string;
      internal?: boolean;
      moduleReferences?: import("../../../shared/modules").ModuleReference[];
      skillReferences?: import("../../../shared/skills").SkillReference[];
      attachments?: AttachmentReference[];
    }
  | { type: "clock.applied"; text: string }
  | ({ type: "context.compaction" } & import("../../../shared/compaction").CompactionProgress)
  | {
      type: "context.compacted";
      id?: string;
      trigger?: import("../../../shared/compaction").CompactionTrigger;
      fallback?: boolean;
      summary: string;
      displaySummary?: string;
      contextSummary?: ContextSummary;
      sentAt?: number;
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
      summary: string;
      next: string;
      focus?: string;
    }
  | {
      type: "context.usage";
      used: number;
      window: number;
      reserve: number;
      source: "estimate" | "provider";
    }
  | {
      type: "usage";
      usage: Usage;
      purpose?: "translation" | "vision" | "compaction" | "small_tasks" | "progress";
      provider?: string;
      model?: string;
      durationMs?: number;
    }
  | { type: "hook.finished"; hook: HookRun }
  | { type: "turn.finished"; turn: number; reason: string };

export interface LoopOptions {
  progressProbe?(input: import("../progress/probe").ProbeInput): void;
  /** Logical page checkpoints apply only to the execution Worker. */
  role?: "talker" | "worker";
  loadMedia?(references: AttachmentReference[]): Promise<ImagePart[]>;
  modules?: import("../modules/types").ModuleSessionPort;
  skills?: import("../skills/types").SkillSessionPort;
  provider: ModelProvider;
  memory?: MemoryRuntime;
  dictionary?: DictionaryRuntime;
  /** Actual human input, absent for internal and delegated prompts. */
  userSource?: string;
  allowUserMemory?: boolean;
  /** True when the turn's prompt is a harness continuation rather than new user prose. */
  syntheticPrompt?: boolean;
  /** When the prompt reached the model; its text already says so. */
  sentAt?: number;
  /** Mode the prompt carries or continues; stored with the message. */
  difficulty?: Difficulty;
  language?: LanguageRun | undefined;
  tools: ToolRegistry;
  system: string;
  systemParts?: readonly import("../../context/prompt-budget").PromptTextPart[];
  responseFormat?: "summary" | "structured" | "conversation" | "plain";
  completionGuard?(): string | undefined;
  signal: AbortSignal;
  /** Finish in-flight work, close tool results, then stop before another request. */
  stopSignal?: AbortSignal;
  emit(event: LoopEvent): void;
  messages?: Message[];
  attachments?: ImagePart[];
  takeSteering?: () => Promise<SteeringMessage[]>;
  /** Running calls, so the user can cancel one of them from its card. */
  calls?: ToolCalls;
  /** A tool must not take effect before its start is recoverable from the journal. */
  persistToolStart?(): Promise<void>;
  /** Text of the limit that is used up; the loop stops before the next model request. */
  budgetExhausted?: () => string | undefined;
  compactionState?: CompactionState;
  /** Worker-written pages at compaction boundaries; deterministic pages when absent. */
  pageWriter?: PageWriter;
  /** Manual compaction from the meter or `/compact`, applied before the next request. */
  takeCompactionRequest?: () => CompactionRequest | undefined;
  retryPolicy?: RetryPolicy;
  /** Zero runs until completion, cancellation or an explicit budget. */
  maxTurns: number;
  maxTokens: number;
  contextWindow: number;
  /** Input working set for this role; independent from provider API capacity. */
  workingSetTokens?: number;
  reserveTokens: number;
  reasoning?: ReasoningEffort;
  variant?: string;
  continuations: number;
  parallelTools: boolean;
  hooks?: HookRunner;
  goal?: GoalState;
  /** Proof gate, stuck escalation, step reflection and cache-safe guards for this run. */
  clock?: import("../session/run-clock").RunClock;
  guards?: import("./run-guards").RunGuardOptions;
  /** Append compact per-turn resource meter (context/cache/elapsed/step) to tool notices. */
  turnMeter?: boolean;
  /** Detected fast verification command used for shadow verification and Stage 0 checks. */
  shadowCheckCommand?: string;
  /** Run Stage 0 auto-test and Stage 1 independent fresh-context diff critic before completion. */
  critic?: boolean;
  /** Whether this run answers to a fresh look in Persistent; false while Twin reviews it. */
  freshLook?(): Promise<boolean>;
  /** Continues a finished pass over the same `messages` instead of opening a new one. */
  resume?: Pick<LoopResult, "turns" | "usage">;
  /** Raw task requirement passed to the independent diff critic (without preflight noise). */
  originalPrompt?: string;
  /** Optional Turn-1 zero-step preflight text appended as a synthetic notice after the verbatim user message. */
  preflightText?: string;
  toolContext: Omit<ToolContext, "signal">;
}

export interface SteeringMessage {
  text: string;
  /** A harness notice (finished job) instead of a message the user typed. */
  kind?: "notice";
  actor?: Actor;
  orchestrator?: string;
  queueId?: string;
  /** When the user wrote it; a busy run takes it later. */
  writtenAt?: number;
  voiceShare?: number;
  surface?: "vr";
  /** What the user typed, shown in the thread; text may also carry attachment blocks. */
  display?: string;
  attachments?: ImagePart[];
  attachmentRefs?: AttachmentReference[];
  attachmentSnapshot?: AttachmentSnapshot;
  contexts?: ContextReference[];
}

export interface LoopResult {
  stopReason: "done" | "end" | "stopped" | "max_turns" | "budget";
  summary: string;
  turns: number;
  usage: Usage;
  done?: { summary: string; evidence: string[] };
  lastText: string;
  messages: Message[];
}

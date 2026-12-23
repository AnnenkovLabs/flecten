import { type CompactionState, createCompactionState } from "../../context";
import type { PromptTextPart } from "../../context/prompt-budget";
import type { ModelProvider } from "../../providers/types";
import type { PermissionEngine } from "../../security/permissions";
import type { SandboxPolicy } from "../../security/sandbox";
import { hasAvailableLanguageServer } from "../../tools/diagnostics/availability";
import type { ToolRegistry } from "../../tools/registry";
import type { ToolLimits } from "../../tools/types";
import { type LanguageOptions, LanguageRun } from "../../translation/run";
import { createHookRunner } from "../hooks/runner";
import type { HooksConfig } from "../hooks/types";
import {
  type CompactionRequest,
  type CompactionResult,
  compactContextIfNeeded,
  contextEstimate,
  deepKeepTokens,
  effectiveWorkingSetLimit,
} from "../loop/context";
import { compactable } from "../loop/context-cut";
import { toContextMessages } from "../loop/context-messages";
import type { LoopEvent } from "../loop/types";
import type { MemoryPort } from "../memory/types";
import { type PageMemoryCheckpoint, type PageSink, PageWriter } from "../pages/writer";
import type { Message, ReasoningEffort, SessionId } from "../types";
import { resolveRunTools, sessionDiagnosticsAvailable } from "./available-tools";
import { sessionMemory } from "./memory";
import { forgetStableTools, stableTools } from "./stable-tools";

export interface ContextReading {
  used: number;
  window: number;
  reserve: number;
  source: "estimate" | "provider";
}

/** Live session settings; the session passes its own options object, so updates apply. */
export interface SessionCompactionOptions {
  readonly role?: "talker" | "worker";
  readonly modules?: import("../modules/types").ModuleSessionPort;
  readonly cwd?: string;
  readonly hooks?: HooksConfig;
  readonly provider: ModelProvider;
  readonly providerId?: string | undefined;
  readonly model?: string | undefined;
  readonly maxOutputTokens: number;
  readonly reasoning?: ReasoningEffort | undefined;
  readonly variant?: string | undefined;
  readonly limits?: ToolLimits | undefined;
  readonly approvalTimeoutMs?: number | undefined;
  readonly diagnostics?: unknown;
  readonly context: { window: number; reserve: number; workingSetTokens?: number };
  readonly system: string;
  readonly systemParts?: readonly PromptTextPart[];
  readonly language?: LanguageOptions | undefined;
  readonly tools: ToolRegistry;
  readonly memory?: MemoryPort;
  readonly permissions?: PermissionEngine;
  readonly sandbox?: SandboxPolicy | undefined;
  secrets?(): readonly string[];
  pages?(sessionId: SessionId): PageSink;
  logDir(sessionId: string): string;
}

const newCompactionId = () => `c_${crypto.randomUUID()}`;

/**
 * Pages, manual compaction requests and the last context reading of one session handle.
 * A request made during a run is applied before the next model request, or right after the
 * run when there is none; an idle session compacts at once.
 */
export class SessionCompaction {
  readonly state: CompactionState = createCompactionState();
  readonly #options: SessionCompactionOptions;
  readonly #writers = new Map<SessionId, PageWriter>();
  #request: { value: CompactionRequest; emit: (event: LoopEvent) => void } | undefined;
  #reading: { sessionId: SessionId; value: ContextReading } | undefined;
  #idle: { controller: AbortController; done: Promise<CompactionResult> } | undefined;
  /** Called once an idle compaction is over and the session is free again. */
  onIdle: (() => void) | undefined;

  constructor(options: SessionCompactionOptions) {
    this.#options = options;
  }

  async writer(
    sessionId: SessionId,
    memoryCheckpoint?: PageMemoryCheckpoint,
    onEvent?: (event: LoopEvent) => void,
  ): Promise<PageWriter> {
    const known = this.#writers.get(sessionId);
    if (known) {
      known.memoryCheckpoint = memoryCheckpoint;
      known.onEvent = onEvent;
      return known;
    }
    const options = this.#options;
    const sink = options.pages?.(sessionId);
    const existing = (await sink?.count?.()) ?? 0;
    const writer = new PageWriter(
      {
        get provider() {
          return options.provider;
        },
        get maxOutputTokens() {
          return options.maxOutputTokens;
        },
        get contextWindow() {
          return options.context.window;
        },
        sink,
      },
      existing,
    );
    writer.memoryCheckpoint = memoryCheckpoint;
    writer.onEvent = onEvent;
    this.#writers.set(sessionId, writer);
    return writer;
  }

  /** A summary is being written while no run is active. */
  get running(): boolean {
    return this.#idle !== undefined;
  }

  /** One pending request at a time: asking again changes nothing. */
  schedule(focus: string | undefined, emit: (event: LoopEvent) => void): void {
    if (this.#request) return;
    const value: CompactionRequest = {
      id: newCompactionId(),
      trigger: "manual",
      ...(focus ? { focus } : {}),
    };
    this.#request = { value, emit };
    emit({
      type: "context.compaction",
      id: value.id as string,
      status: "scheduled",
      trigger: "manual",
      ...(focus ? { focus } : {}),
    });
  }

  readonly take = (): CompactionRequest | undefined => {
    const request = this.#request?.value;
    this.#request = undefined;
    return request;
  };

  /** Drops the pending request and stops an idle compaction. */
  cancel(): boolean {
    const pending = this.#request;
    this.#request = undefined;
    if (pending)
      pending.emit({
        type: "context.compaction",
        id: pending.value.id as string,
        status: "cancelled",
        trigger: "manual",
        reason: "aborted",
      });
    this.#idle?.controller.abort("stopped");
    return Boolean(pending || this.#idle);
  }

  /** Whether there is enough unsummarized history for a compaction to make it smaller. */
  compactable(history: Message[]): boolean {
    const { system, tools, context } = this.#options;
    const estimate = contextEstimate(system, history, tools.forSession(history));
    const limit = effectiveWorkingSetLimit(
      context.window,
      context.reserve,
      context.workingSetTokens,
    );
    return (
      estimate > context.window - context.reserve ||
      compactable(toContextMessages(history), deepKeepTokens(limit, estimate))
    );
  }

  note(sessionId: SessionId, event: LoopEvent): void {
    if (event.type !== "context.usage") return;
    const { used, window, reserve, source } = event;
    this.#reading = { sessionId, value: { used, window, reserve, source } };
  }

  reading(sessionId: SessionId | undefined, history: Message[]): ContextReading | undefined {
    if (sessionId === undefined) return undefined;
    const { system, tools, context } = this.#options;
    if (this.#reading?.sessionId === sessionId)
      return { ...this.#reading.value, window: context.window, reserve: context.reserve };
    if (history.length === 0) return undefined;
    const used = contextEstimate(system, history, tools.forSession(history));
    return { used, window: context.window, reserve: context.reserve, source: "estimate" };
  }

  /**
   * Compacts while no run is active and announces both ends. A second call while one is
   * running returns that one. Failures are reported as events, not thrown.
   */
  compactIdle(
    sessionId: SessionId,
    history: Message[],
    request: CompactionRequest,
    emit: (event: LoopEvent) => void,
  ): Promise<CompactionResult> {
    if (this.#idle) return this.#idle.done;
    const controller = new AbortController();
    const id = request.id ?? newCompactionId();
    const origin = { id, trigger: "manual" as const, focus: request.focus, started: true };
    let ended = false;
    const report = (event: LoopEvent) => {
      if (event.type === "context.compacted") ended = true;
      else if (event.type === "context.compaction") ended = event.status !== "started";
      emit(event);
    };
    const { system, tools } = this.#options;
    const before = contextEstimate(system, history, tools.forSession(history));
    const end = (reason: "aborted" | "nothing_to_compact" | "error", error?: unknown) => {
      if (ended) return;
      report({
        type: "context.compaction",
        id,
        status: reason === "aborted" ? "cancelled" : "failed",
        trigger: "manual",
        reason,
        ...(reason === "error" && error instanceof Error ? { detail: error.message } : {}),
      });
    };
    // Assigned before the start is announced, so the session already reads as busy.
    const idle = {
      controller,
      done: Promise.resolve<CompactionResult>({ compacted: false, used: before }),
    };
    this.#idle = idle;
    idle.done = Promise.resolve()
      .then(() => {
        controller.signal.throwIfAborted();
        return this.#compact(
          sessionId,
          history,
          { ...request, ...origin },
          controller.signal,
          report,
        );
      })
      .then((result) => {
        end(controller.signal.aborted ? "aborted" : "nothing_to_compact");
        return result;
      })
      .catch((error: unknown) => {
        const reason = controller.signal.aborted ? "aborted" : "error";
        end(reason, error);
        return { compacted: false, used: before, reason };
      })
      .finally(() => {
        this.#idle = undefined;
        this.onIdle?.();
      });
    report({
      type: "context.compaction",
      id,
      status: "started",
      trigger: "manual",
      before,
      ...(request.focus ? { focus: request.focus } : {}),
    });
    return idle.done;
  }

  async #compact(
    sessionId: SessionId,
    history: Message[],
    request: CompactionRequest,
    signal: AbortSignal,
    emit: (event: LoopEvent) => void,
  ): Promise<CompactionResult> {
    const options = this.#options;
    let once: CompactionRequest | undefined = request;
    await options.modules?.prepare(sessionId, history, signal);
    const selected = options.language;
    const language =
      selected &&
      new LanguageRun(
        selected,
        signal,
        ({ usage, durationMs, reported }) => {
          if (reported === false) {
            emit({
              type: "usage.unavailable",
              purpose: "translation",
              provider: selected.providerId,
              model: selected.client.provider.model,
            });
            return;
          }
          emit({
            type: "usage",
            usage,
            purpose: "translation",
            provider: selected.providerId,
            model: selected.client.provider.model,
            durationMs,
          });
        },
        () =>
          emit({
            type: "translation.failed",
            message: "Could not translate summary. Showing English original.",
          }),
      );
    if (language) await language.prepare("", "", history, true);
    const system = language
      ? await language.system(options.system, options.systemParts)
      : options.system;
    const memory = options.cwd
      ? sessionMemory({ ...options, cwd: options.cwd }, sessionId, system, history)
      : undefined;
    const listed =
      options.cwd && options.limits
        ? resolveRunTools(
            {
              tools: options.tools,
              cwd: options.cwd,
              model: options.model ?? options.provider.model,
              providerId: options.providerId,
              ...(options.permissions ? { permissions: options.permissions } : {}),
              ...(options.sandbox ? { sandbox: options.sandbox } : {}),
              context: options.context,
              limits: options.limits,
              ...(options.modules ? { modules: options.modules } : {}),
            },
            Boolean(memory),
            false,
            {
              hasQuestions: options.approvalTimeoutMs !== 0,
              hasDiagnostics: options.diagnostics
                ? sessionDiagnosticsAvailable(options.diagnostics)
                : hasAvailableLanguageServer(options.cwd, true),
            },
          )
        : options.tools;
    const model = options.model ?? options.provider.model;
    const tools = stableTools(listed, history, model).forSession(history);
    const pageWriter = await this.writer(sessionId, memory?.checkpoint(), emit);
    const result = await compactContextIfNeeded(history, {
      ...(options.role ? { role: options.role } : {}),
      language,
      ...(options.hooks ? { hooks: createHookRunner(options.hooks) } : {}),
      provider: options.provider,
      system,
      ...(options.systemParts ? { systemParts: options.systemParts } : {}),
      maxTokens: options.maxOutputTokens,
      ...(options.reasoning ? { reasoning: options.reasoning } : {}),
      ...(options.variant ? { variant: options.variant } : {}),
      tools,
      contextWindow: options.context.window,
      reserveTokens: options.context.reserve,
      ...(options.context.workingSetTokens
        ? { workingSetTokens: options.context.workingSetTokens }
        : {}),
      compactionState: this.state,
      pageWriter,
      takeCompactionRequest: () => {
        const next = once;
        once = undefined;
        return next;
      },
      signal,
      emit: (event) => {
        this.note(sessionId, event);
        emit(event);
      },
      toolContext: {
        services: options.modules?.services?.(sessionId),
        logDir: options.logDir(sessionId),
        sessionId,
        ...(options.cwd ? { cwd: options.cwd } : {}),
        ...(options.sandbox ? { sandbox: options.sandbox } : {}),
        ...(options.permissions ? { permissions: options.permissions } : {}),
        ...(options.secrets ? { secrets: options.secrets() } : {}),
      },
    });
    if (result.compacted) forgetStableTools(history);
    const notice = memory?.takeNotice();
    if (notice) {
      history.push({ role: "user", content: notice.text, memoryReferences: notice.references });
      emit({ type: "memory.context", ...notice });
    }
    return result;
  }

  /** Cancels what is pending or running and waits for it to let go of the history. */
  dispose(): Promise<void> {
    this.cancel();
    return this.settled();
  }

  /** Waits for an idle compaction so a new run never sees half-replaced history. */
  async settled(): Promise<void> {
    await this.#idle?.done;
  }
}

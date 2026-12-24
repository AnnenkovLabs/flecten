import { HarnessError } from "../../errors";
import { TerminalManager } from "../../terminal/manager";
import { DiagnosticsService } from "../../tools/diagnostics/service";
import { newId } from "../../util/ids";
import { sessionDictionary } from "../dictionary/session";
import { runUntilAgreed } from "../fresh-look/run";
import { GoalState } from "../goal/state";
import { ToolCalls } from "../loop/calls";
import { resetStablePrefix } from "../loop/context";
import { messageTime } from "../message-time";
import { RunQueue } from "../queue/queue";
import { SteeringController } from "../queue/steering";
import type { QueueItemMode } from "../queue/types";
import { inheritByChildren } from "../subagents/inheritance";
import { SubagentTasks } from "../subagents/tasks";
import type { Command, Event, Message, ReasoningEffort, RunResult, SessionId } from "../types";
import { ApprovalWaiters } from "./approvals";
import {
  resolveRunTools,
  sessionApprovalGates,
  sessionDiagnosticsAvailable,
  stateScratchOverride,
} from "./available-tools";
import { BUDGET_ABORT, RunBudget } from "./budget";
import { runCommandExtras } from "./commands";
import { compactAfterRun } from "./compact-command";
import { SessionCompaction } from "./compaction";
import { drainQueue, settleQueueAfterRun } from "./drain-queue";
import { createEventBus } from "./event-bus";
import { failureEvent, messageOf, sessionRetryPolicy } from "./failure";
import type { SessionHandle, SessionPeek } from "./handle";
import { notifyJobHook, sessionHookRunner } from "./hooks";
import { JobNotices } from "./jobs";
import { runLanguage, translatedRunInput } from "./language";
import {
  buildSessionStartedEvent,
  disposeSessionResources,
  prepareSessionPreflight,
  runNonRunCommand,
  runPrePromptHooks,
  sessionLoopExtras,
  sessionPorts,
} from "./loop-extras";
import { toolMediaOptions } from "./media";
import { sessionMemory } from "./memory";
import type { SessionOptions } from "./options";
import { SessionPermissionIntent } from "./permission-intent";
import { isPersistentEvent, SessionPersistence } from "./persistence";
import { QuestionWaiters } from "./questions";
import * as accounting from "./run-accounting";
import { RunClock } from "./run-clock";
import { prepareSessionInput, promptWithHookContext } from "./run-input";
import type { ActiveRun, RunExtras, SessionRuntime } from "./runtime";
import { SessionStatePublisher } from "./state";
import { takeSessionSteering } from "./steering";
import { sessionReadsTracker, sessionToolOptions } from "./tool-options";
import { runVision } from "./vision";

export type { SessionHandle, SessionPeek } from "./handle";
export type { SessionOptions } from "./options";
export type { SessionMemory } from "./run-input";
export const DEFAULT_APPROVAL_TIMEOUT_MS = 300_000;
const RECENT_RUNS = 64;
export function createSession(options: SessionOptions, team?: readonly Event[]): SessionHandle {
  const bus = createEventBus();
  const readsFor = sessionReadsTracker(RECENT_RUNS);
  const diagnostics = options.diagnostics ?? new DiagnosticsService(options.cwd);
  const statePublisher = new SessionStatePublisher(options.initialPhase, options.interrupted);
  let active: ActiveRun | undefined;
  let starting = false;
  let holdQueue = false;
  let queuedRun: Promise<RunResult | undefined> | undefined;
  let preparing: AbortController | undefined;
  let goalState: GoalState | undefined;
  let currentSessionId: SessionId | undefined = options.sessionId;
  let historyOf: SessionId | undefined;
  let history: Message[] = [];
  let deferred: Partial<SessionOptions> | undefined;
  const queue = options.queue ? RunQueue.restore(options.queue) : new RunQueue();
  const steering = new SteeringController();
  const permissionIntent = new SessionPermissionIntent();
  for (const item of queue.list()) {
    if (item.mode === "steer" && item.state === "pending") steering.push(item);
  }
  const compaction = new SessionCompaction(options);
  const retryPolicy = sessionRetryPolicy();
  const terminals = new TerminalManager(options.terminal);
  const calls = new ToolCalls();
  const subagents = SubagentTasks.forSession(emit, team, currentSessionId);
  const recentRuns: string[] = [];
  const approvals = new ApprovalWaiters({
    emit,
    permissions: () => options.permissions,
    timeoutMs: () => options.approvalTimeoutMs ?? DEFAULT_APPROVAL_TIMEOUT_MS,
  });
  const questions = new QuestionWaiters(emit);
  const owner = () => active?.sessionId ?? currentSessionId;
  const jobs = new JobNotices(terminals, emit, owner, options);
  const persistence = new SessionPersistence(options, (error) => {
    active?.controller.abort("persistence_failed");
    bus.emit({
      type: "error",
      ...(currentSessionId ? { sessionId: currentSessionId } : {}),
      code: "log_failed",
      message: `Could not save session: ${messageOf(error)}`,
    });
  });
  function persist(event: Event): void {
    if (!options.onEvent || !isPersistentEvent(event)) return;
    persistence.event(event);
  }
  const saveQueue = () => persistence.saveQueue(queue, currentSessionId);
  function applyOptions(next: Partial<SessionOptions>): void {
    if (next.system !== undefined && next.system !== options.system) resetStablePrefix(history);
    Object.assign(options, next);
    if (next.terminal) terminals.configure(next.terminal);
  }
  function emit(event: Event): void {
    if (event.type === "session.started" || event.type === "context.compacted")
      subagents.refreshRoster();
    const changed = statePublisher.note(event);
    bus.emit(event);
    persist(event);
    if (options.taskBudget && accounting.accountingChanged(event)) {
      const snapshot = accounting.taskBudgetEvent(
        event.sessionId ?? currentSessionId ?? "",
        options.taskBudget,
      );
      bus.emit(snapshot);
      persist(snapshot);
    }
    notifyJobHook(options.hooks, options.cwd, event, emit, options.modules);
    if ((event.type === "session.started" || event.type === "steer.applied") && event.queueId) {
      persistence.delivered(queue, currentSessionId, event.queueId);
    }
    if (changed) statePublisher.publish(runtime);
  }
  async function adoptHistory(sessionId = currentSessionId): Promise<Message[]> {
    if (sessionId === undefined || historyOf === sessionId) return history;
    const loaded = [...((await options.loadHistory?.(sessionId)) ?? [])];
    // Re-checked: a run may have adopted it while this read was in flight.
    if (historyOf !== sessionId) [history, historyOf] = [loaded, sessionId];
    return history;
  }
  async function prepareRun(
    prompt: string,
    requestedSessionId: string | undefined,
    attachmentPaths: readonly string[],
    extras: RunExtras,
  ) {
    if (extras.queueId) await persistence.flush();
    await compaction.settled();
    const selected = requestedSessionId ?? (historyOf === undefined ? currentSessionId : undefined);
    const sessionId: SessionId = selected ?? newId("s");
    if (selected) {
      await adoptHistory(sessionId);
    } else {
      historyOf = sessionId;
      history = [];
    }
    currentSessionId = sessionId;
    return prepareSessionInput(prompt, sessionId, history, attachmentPaths, extras, options);
  }
  async function run(
    prompt: string,
    reasoningOverride?: ReasoningEffort,
    requestedSessionId?: string,
    attachmentPaths?: string[],
    extras: RunExtras = {},
  ): Promise<RunResult> {
    if (active || starting) throw new HarnessError("invalid_input", "a run is already active");
    if (prompt.trim().length === 0) throw new HarnessError("invalid_input", "prompt is required");
    if (requestedSessionId && !/^[\w-]+$/.test(requestedSessionId))
      throw new HarnessError("invalid_input", "sessionId is invalid");
    const authority = permissionIntent.forRun(options, prompt, extras);
    preparing = new AbortController();
    const controller = preparing;
    starting = true;
    statePublisher.starting();
    const prepared = await prepareRun(prompt, requestedSessionId, attachmentPaths ?? [], extras)
      .catch((error: unknown) => {
        starting = false;
        statePublisher.failed();
        statePublisher.publish(runtime);
        throw error;
      })
      .finally(() => {
        starting = false;
      });
    const { sessionId, expanded, input, attached, difficulty } = prepared;
    const reasoning = reasoningOverride ?? options.reasoning;
    const goal = new GoalState({
      id: sessionId,
      objective: expanded,
      criteria: [],
      ...(options.goal ? { budget: options.goal } : {}),
    });
    goalState = goal;
    preparing = undefined;
    const assigned = options.clock?.();
    const limits = assigned?.limits(options.budgets) ?? options.budgets ?? {};
    const clock = assigned ?? new RunClock({}, limits.maxWallClockMs);
    const time = messageTime(history, { ...extras, limit: clock.brief() });
    const budget = new RunBudget(limits, options.price, Date.now, options.taskBudget);
    const state: ActiveRun = {
      sessionId,
      ...(extras.summaryWake ? { summaryWake: true } : {}),
      controller,
      stop: new AbortController(),
      turns: 0,
      usage: { input: 0, output: 0, cached: 0 },
      budget,
    };
    active = state;
    const disarm = budget.arm(() => controller.abort(BUDGET_ABORT));
    const reads = readsFor(sessionId, options.reads);
    const sessionHooks = sessionHookRunner(
      extras.summaryWake ? undefined : options.hooks,
      sessionId,
      options.cwd,
      emit,
      extras.summaryWake ? undefined : options.modules,
    );
    const hooks = sessionHooks.runner;
    const runHooks = sessionHooks.run;
    const started = { ...prepared, time };
    emit(buildSessionStartedEvent(sessionId, options, prompt, started, extras, budget, reasoning));
    const budgetStop = (): string | undefined => {
      if (controller.signal.reason !== BUDGET_ABORT) return undefined;
      return budget.reason(budget.exhausted() ?? "wall_clock");
    };
    const loopEvent = accounting.runAccounting(options, state, compaction, emit);
    let result: RunResult;
    const language = runLanguage(options, state, emit);
    try {
      controller.signal.throwIfAborted();
      await options.modules?.prepare(sessionId, history, controller.signal);
      await persistence.flush();
      const context = await runPrePromptHooks(runHooks, prompt, controller.signal);
      const hookedInput = promptWithHookContext(input, context);
      const { modelInput, system } = await translatedRunInput(
        language,
        prompt,
        hookedInput,
        time,
        history,
        options,
        sessionId,
        emit,
        extras.resumed || extras.continuation,
      );
      const pf = await prepareSessionPreflight(
        options,
        history,
        Boolean(extras.summaryWake),
        prompt,
        reads,
        diagnostics,
        clock.mode,
      );
      const memory =
        process.env.FLECTEN_NO_MEMORY === "1"
          ? undefined
          : sessionMemory(options, sessionId, system, history);
      const dictionary = sessionDictionary(options, prompt, sessionId);
      const systemParts = language?.systemParts ?? options.systemParts;
      const loopResult = await runUntilAgreed(modelInput, {
        ...(options.role ? { role: options.role } : {}),
        language,
        ...(memory ? { memory } : {}),
        ...(dictionary ? { dictionary } : {}),
        ...authority.input,
        ...(extras.continuation ? { syntheticPrompt: true } : {}),
        ...(difficulty ? { difficulty } : {}),
        provider: options.provider,
        loadMedia: toolMediaOptions(options, sessionId).loadMedia,
        ...(extras.summaryWake ? {} : sessionPorts(options)),
        tools: resolveRunTools(options, Boolean(memory), Boolean(extras.summaryWake), {
          hasQuestions: options.approvalTimeoutMs !== 0,
          hasDiagnostics: sessionDiagnosticsAvailable(diagnostics),
        }),
        system,
        ...(systemParts ? { systemParts } : {}),
        ...(extras.summaryWake
          ? { responseFormat: "conversation" as const }
          : options.responseFormat
            ? { responseFormat: options.responseFormat }
            : {}),
        ...(options.completionGuard ? { completionGuard: options.completionGuard } : {}),
        messages: history,
        ...(attached.parts.length > 0 ? { attachments: attached.parts } : {}),
        compactionState: compaction.state,
        pageWriter: await compaction.writer(sessionId, memory?.checkpoint(), loopEvent),
        takeCompactionRequest: compaction.take,
        retryPolicy,
        goal,
        ...(extras.summaryWake
          ? {}
          : { takeSteering: () => takeSessionSteering(runtime, jobs.take(sessionId)) }),
        budgetExhausted: () => options.externalBudgetExhausted?.() ?? budget.stopReason(),
        calls,
        persistToolStart: () => persistence.flush(),
        signal: controller.signal,
        stopSignal: state.stop.signal,
        emit: loopEvent,
        maxTurns: extras.summaryWake ? 1 : options.loop.maxTurns,
        maxTokens: options.maxOutputTokens,
        contextWindow: options.context.window,
        reserveTokens: options.context.reserve,
        ...sessionLoopExtras(options, Boolean(extras.summaryWake), clock.mode),
        clock,
        sentAt: time.sentAt,
        ...pf,
        originalPrompt: prompt,
        continuations: options.loop.continuations,
        parallelTools: options.loop.parallelTools,
        ...(hooks ? { hooks } : {}),
        ...(reasoning ? { reasoning } : {}),
        ...(options.variant ? { variant: options.variant } : {}),
        toolContext: {
          inspectImage: runVision(options, state, emit),
          saveMedia: toolMediaOptions(options, sessionId).saveMedia,
          subagents,
          waitSignal: state.stop.signal,
          ...(memory ? { memory } : {}),
          ...sessionToolOptions(options, sessionId, goal),
          ...inheritByChildren(options, reasoningOverride, difficulty, clock),
          ...stateScratchOverride(sessionId),
          ...sessionApprovalGates(options, sessionId, questions, approvals),
          permissionIntent: authority.read,
          reads,
          diagnostics,
          terminals,
        },
      });
      const limit = loopResult.stopReason === "stopped" ? budgetStop() : undefined;
      result = {
        sessionId,
        pass: loopResult.stopReason === "done",
        stopReason: limit ? "budget" : loopResult.stopReason,
        summary:
          limit ?? (language ? await language.display(loopResult.summary) : loopResult.summary),
        turns: loopResult.turns,
        usage: state.usage,
        budget: budget.view(),
      };
      if (result.stopReason !== "stopped" && result.stopReason !== "error") {
        await runHooks("stop", { stopReason: result.stopReason }, new AbortController().signal);
      }
    } catch (error) {
      const limit = budgetStop();
      const stopped = controller.signal.aborted || state.stop.signal.aborted;
      const message = messageOf(error);
      if (!stopped) {
        if (goal.status === "active") goal.markBlocked(message);
        emit(failureEvent(sessionId, error, message));
      }
      result = {
        sessionId,
        pass: false,
        stopReason: limit ? "budget" : stopped ? "stopped" : "error",
        summary: limit ?? (stopped ? "" : message),
        turns: state.turns,
        usage: state.usage,
        budget: budget.view(),
      };
    } finally {
      disarm();
    }
    try {
      await runHooks("sessionEnd", { stopReason: result.stopReason }, new AbortController().signal);
    } finally {
      active = undefined;
      if (deferred) {
        const next = deferred;
        deferred = undefined;
        applyOptions(next);
      }
    }
    emit({ type: "session.finished", sessionId, result });
    const aborted = controller.signal.aborted || state.stop.signal.aborted;
    compactAfterRun(runtime, sessionId, aborted, () =>
      settleQueueAfterRun(
        runtime,
        result,
        Boolean(extras.summaryWake),
        aborted,
        holdQueue,
        (m) => startQueuedRun(sessionId, m),
        () => statePublisher.publish(runtime),
      ),
    );
    return result;
  }
  function startQueuedRun(sessionId: SessionId, mode: QueueItemMode | "any", itemId?: string) {
    if (holdQueue) return;
    queuedRun =
      drainQueue(
        runtime,
        sessionId,
        mode,
        (item, extras) => run(item.text, undefined, sessionId, item.attachments, extras),
        itemId,
      ) ?? queuedRun;
  }
  const runtime: SessionRuntime = {
    options,
    queue,
    steering,
    approvals,
    questions,
    compaction,
    calls,
    subagents,
    terminals,
    reads: () => readsFor(currentSessionId ?? "", options.reads),
    active: () => active,
    busy: () => active !== undefined || starting || compaction.running,
    state: () => statePublisher.snapshot(runtime),
    sessionId: () => currentSessionId,
    reserveSessionId: () => (currentSessionId ??= newId("s")),
    history: () => history,
    loadHistory: () => adoptHistory(),
    goal: () => goalState,
    emit,
    saveQueue,
  };
  compaction.onIdle = () => statePublisher.publish(runtime);
  return {
    isBusy: (): boolean => runtime.busy(),
    getSessionId: (): SessionId | undefined => currentSessionId,
    peek: (): SessionPeek => statePublisher.peek(runtime),
    waitsFor: (id: string): boolean =>
      approvals.pendingIds().includes(id) || questions.pendingIds().includes(id),
    getHistory: (): readonly Message[] => [...history],
    accountUsage: (event, price) => accounting.charge(options.taskBudget, event, price, emit),
    appendHistory: (...messages: Message[]): void => void history.push(...messages),
    flush: () => persistence.flush(),
    settled: () => compaction.settled(),
    async dispose(): Promise<void> {
      holdQueue = true;
      await compaction.dispose();
      const mods = options.modules;
      await disposeSessionResources({
        controller: preparing ?? active?.controller,
        calls,
        approvals,
        questions,
        jobs,
        queuedRun,
        currentSessionId,
        closeModule: mods ? (id) => mods.close(id) : undefined,
        subagents,
        terminals,
        disposeDiagnostics: options.diagnostics ? undefined : () => diagnostics.dispose(),
        flushPersistence: () => persistence.flush(),
      });
    },
    update(next: Partial<SessionOptions>): void {
      if (active || starting) deferred = { ...deferred, ...next };
      else applyOptions(next);
    },
    subscribe: (listener) => bus.subscribe(listener),
    async send(command: Command): Promise<unknown> {
      permissionIntent.beforeCommand(command, options.role, queue.list());
      if (command.type === "stop" && !command.target) {
        holdQueue = true;
        preparing?.abort("stopped");
        if (command.mode !== "graceful") subagents.stopAll();
      }
      if (command.type === "queue.add" && compaction.running) holdQueue = false;
      if (command.type !== "run") {
        return runNonRunCommand(
          runtime,
          command,
          currentSessionId,
          () => {
            holdQueue = false;
          },
          startQueuedRun,
          () => statePublisher.publish(runtime),
          subagents.running,
        );
      }
      if (command.clientId !== undefined) {
        if (recentRuns.includes(command.clientId)) return { duplicate: true };
        recentRuns.push(command.clientId);
        if (recentRuns.length > RECENT_RUNS) recentRuns.shift();
      }
      if (!command.internal) holdQueue = false;
      return run(
        command.prompt,
        command.reasoning,
        command.sessionId,
        command.attachments,
        runCommandExtras(command),
      );
    },
  };
}

import { isHuman } from "../../shared/actor";
import { lastDifficulty } from "../../shared/difficulty";
import { createEventBus } from "../core/session/event-bus";
import { isPersistentEvent, SessionPersistence } from "../core/session/persistence";
import { charge } from "../core/session/run-accounting";
import { createSession, type SessionHandle, type SessionOptions } from "../core/session/session";
import type { Command, Event, RunResult, SessionEvent } from "../core/types";
import { rateLimitDelayMs } from "../providers/rate-limit";
import { restoredQueue } from "../store/queue";
import type { ToolContext } from "../tools/types";
import { ConversationAcceptance } from "./conversation-acceptance";
import { conversationBudget } from "./conversation-budget";
import {
  authorOf,
  compactConversation,
  conversationBudgetChanged,
  isWaiterCommand,
  peekConversation,
  routeSharedJobs,
  routeWaiterCommand,
} from "./conversation-helpers";
import type { ConversationOptions } from "./conversation-options";
import { restoreWorkerResult } from "./conversation-restore";
import { markDelegation } from "./line-origin";
import { RESUME_PROMPT } from "./service-commands";
import { SessionTwinDriver } from "./session-twin";
import { answerWorkerQuestion } from "./talker-question";
import { TaskProgressTracker } from "./task-progress-tracker";
import { appendAttachmentsNote, WorkerAttachmentRelay } from "./worker-attachments";
import {
  buildTalkerSessionOptions,
  buildWorkerSessionOptions,
  formatWorkerResultNotice,
  recordWorkerHaltFallback,
  steerWorker,
} from "./worker-execution";
import { WorkerNotices } from "./worker-notices";
import { WorkerRecovery } from "./worker-recovery";
import { WorkerReferences } from "./worker-references";
import { WorkerRollback } from "./worker-rollback";
import { WorkerRun } from "./worker-run";
import type { WorkerRequest } from "./worker-tool";
import { WorkerWatchdog } from "./worker-watchdog";

/** Two independently cancellable loops behind the existing session interface. */
export async function createConversation(
  options: SessionOptions,
  setup: ConversationOptions,
): Promise<SessionHandle> {
  const parentId = options.sessionId ?? `s_${crypto.randomUUID()}`;
  options.sessionId = parentId;
  const workerId = `${parentId}_worker`;
  const bus = createEventBus();
  const ledger = conversationBudget(options, setup.events);
  options.taskBudget = ledger;
  const recovery = new WorkerRecovery();
  for (const event of setup.events) {
    if (event.type === "worker.event") recovery.note(event.event);
    else if (event.type === "worker.acceptance") recovery.note(event);
  }
  recovery.interrupted();
  const references = new WorkerReferences();
  const attachmentsRelay = new WorkerAttachmentRelay(options.cwd, parentId);
  attachmentsRelay.restore(setup.events);
  const rollback = new WorkerRollback();
  let disposed = false;
  let muted = false;
  let configuring = Promise.resolve();
  let talkerRun: Promise<unknown> | undefined;
  let workerIntent: () => string | undefined = () => undefined;
  let revokeWorkerIntent = () => {};
  let talker: SessionHandle;
  let worker: SessionHandle;
  let twinDriver: SessionTwinDriver | undefined;
  const report = (error: unknown): void =>
    bus.emit({
      type: "error",
      sessionId: parentId,
      code: "conversation_failed",
      message: String(error),
    });
  const persistence = new SessionPersistence(options, report);
  const acceptance = new ConversationAcceptance((state) =>
    emit({ type: "worker.acceptance", sessionId: parentId, acceptance: state }),
  );
  acceptance.restore(setup.events);
  let delegatedMode: ReturnType<typeof markDelegation>;
  function publishEvent(event: Event): void {
    if (event.type === "session.started" && !event.internal) delegatedMode = markDelegation(event);
    if (isPersistentEvent(event)) persistence.event(event);
    bus.emit(event);
  }
  const tracker = new TaskProgressTracker("worker", setup.events, publishEvent);
  function emit(event: Event): void {
    if (event.type === "worker.acceptance") recovery.note(event);
    publishEvent(event);
    tracker.note(event);
    twinDriver?.note(event);
    if (conversationBudgetChanged(event))
      publishEvent({ type: "task.budget", sessionId: parentId, budget: ledger.view() });
  }
  const notices = new WorkerNotices(
    {
      workerId,
      parentId,
      report,
      talker: () => talker,
      active: () => run.executing && worker.peek().approvals === 0,
      allowed: () => !disposed && !muted,
      canWake: () =>
        !rateLimitDelayMs(questionOptions.providerId, Date.now(), questionOptions.model),
    },
    setup.progressIntervalMs,
  );
  let alerted = false;
  const watchdog = new WorkerWatchdog((message) => {
    notices.alert(message);
    const state = talker?.peek().state;
    // Every run ends by clearing the watchdog; only a real incident and its end are news.
    const news = alerted || message !== undefined;
    alerted = message !== undefined;
    if (state && news)
      bus.emit(
        Object.assign(
          { type: "session.state" as const, sessionId: parentId, state },
          { watchdog: watchdog.view() },
        ),
      );
  }, setup.terminalSilenceMs);
  const run = new WorkerRun({
    worker: () => worker,
    options: () => workerOptions,
    twin: () => twinDriver,
    workerId,
    acceptance,
    recovery,
    notices,
    watchdog,
    publish,
    report,
  });
  run.difficulty = lastDifficulty(setup.events);
  function note(event: SessionEvent): void {
    if (muted || disposed) {
      if (event.type === "session.finished") run.result = event.result;
      return;
    }
    rollback.observe(event);
    watchdog.observe(event);
    notices.observe(event);
  }
  function publish(result: RunResult): void {
    if (acceptance.hasOpenCriteria()) result = { ...result, pass: false };
    const isDone = ["done", "end"].includes(result.stopReason);
    const nextPhase =
      result.pass && isDone
        ? "accepted"
        : result.stopReason === "stopped"
          ? "stopped"
          : "unconfirmed";
    acceptance.phase(result.stopReason === "error" ? "error" : nextPhase);
    run.result = result;
    watchdog.clear();
    notices.clear();
    const resultNotice = formatWorkerResultNotice(result, acceptance, recovery.partial, workerId);
    if (isDone) notices.result(resultNotice);
    else {
      recordWorkerHaltFallback(talker, parentId, result, recovery.partial, resultNotice, emit);
    }
  }
  function workerStatus() {
    return {
      ...worker.peek(),
      running: run.executing || worker.isBusy(),
      result: run.result,
      acceptance: acceptance.state,
      recovery: recovery.view(),
      watchdog: watchdog.view(),
      checkpointId: rollback.checkpointId,
      time: run.executing ? run.clock?.view() : undefined,
      taskBudget: ledger.view(),
    };
  }
  async function control(request: WorkerRequest, context: ToolContext): Promise<unknown> {
    if (disposed) throw new Error("Conversation is closed");
    if (request.operation === "talker.question") {
      if (context.sessionId !== workerId)
        throw new Error("Only the execution Worker may ask Talker");
      return answerWorkerQuestion({
        ...request,
        sessionId: parentId,
        workerId,
        history: talker.getHistory(),
        options: questionOptions,
        budget: ledger,
        context,
        emit,
      });
    }
    if (request.operation === "criterion.list" || request.operation === "criterion.report") {
      if (context.sessionId !== workerId)
        throw new Error("Only the execution Worker may report acceptance evidence");
      if (request.operation === "criterion.list")
        return acceptance.state ?? { state: "no_assignment" };
      return acceptance.report(request.report);
    }
    if (context.sessionId !== parentId) throw new Error("Only Talker controls Worker");
    if (request.operation === "status") return workerStatus();
    context.signal.throwIfAborted();
    if (rollback.busy) throw new Error("Worker rollback in progress");
    if (request.operation === "kill") return watchdog.kill(request.incidentId);
    if (request.operation === "rollback") {
      if (
        run.executing ||
        worker.isBusy() ||
        worker.peek().jobs ||
        !acceptance.state ||
        acceptance.state.phase === "accepted"
      )
        throw new Error("Stop unfinished work before rollback");
      const result = await rollback.restore(request.checkpointId, workerId, workerOptions, context);
      acceptance.reopen("Checkpoint rollback attempted. Recheck the workspace before continuing.");
      acceptance.phase("stopped");
      return result;
    }
    if (request.operation === "restart") {
      const signal = context.waitSignal
        ? AbortSignal.any([context.waitSignal, context.signal])
        : context.signal;
      return run.restart(request.incidentId, request.message, signal);
    }
    if (request.operation === "stop") {
      if (!run.executing && !worker.isBusy()) return { stopped: false };
      run.stop();
      acceptance.phase("stopped");
      const stopped = await worker.send({ type: "stop", mode: "force" });
      await run.settled?.catch(() => undefined);
      return stopped;
    }
    if (request.operation === "steer") {
      if (!run.executing && !worker.isBusy())
        throw new Error("Worker is idle; start a task explicitly");
      revokeWorkerIntent();
      return steerWorker({
        worker,
        workerId,
        workerOptions,
        acceptance,
        attachmentsRelay,
        message: request.message,
        ...(request.attachments ? { attachments: request.attachments } : {}),
      });
    }
    // An idle compaction is not a running task: wait for it instead of refusing the work.
    if (!run.executing) await worker.settled?.();
    if (run.executing || worker.isBusy()) throw new Error("Worker is already running; use steer");
    if (context.signal.aborted || context.waitSignal?.aborted)
      return { workerId, state: "stopped" };
    muted = false;
    const source = context.permissionIntent;
    let valid = true;
    workerIntent = () => (valid ? source?.() : undefined);
    revokeWorkerIntent = () => (valid = false);
    worker.update({ permissionIntent: workerIntent });
    const attached =
      request.operation === "start"
        ? await attachmentsRelay.resolveForWorker(request.attachments, workerId, workerOptions)
        : undefined;
    context.signal.throwIfAborted();
    if (run.executing || worker.isBusy() || rollback.busy || disposed || muted)
      throw new Error("Worker state changed while preparing the task");
    if (request.operation === "start") rollback.checkpointId = undefined;
    const baseTask =
      request.operation === "resume"
        ? `${acceptance.resume()}\n\n${recovery.markdown()}`
        : acceptance.begin(request.task, request.assignment);
    run.start(
      appendAttachmentsNote(baseTask, attached?.noteSection),
      request.operation === "resume" ? "resumed" : undefined,
      attached,
      delegatedMode
        ? { ...request, mode: delegatedMode === "sprint" ? "sprint" : "standard" }
        : request,
    );
    return { workerId, state: "running", acceptance: acceptance.state };
  }
  const initial = await setup.configure(options, control);
  let questionOptions = initial.talker;
  let workerOptions = initial.worker;
  await options.modules?.shareSession?.(parentId, workerId);
  const childEvents = setup.events.flatMap((event, index) =>
    event.type === "worker.event" ? [{ seq: index + 1, event: event.event }] : [],
  );
  const isAccepted = !acceptance.state || acceptance.state.phase === "accepted";
  run.result = restoreWorkerResult(childEvents, notices.pending, isAccepted);
  const mapped = (event: Event): Event => ({
    type: "worker.event",
    sessionId: parentId,
    event: references.event(event),
  });
  const queue = await restoredQueue(options.cwd, workerId);
  const executionOptions = (role: SessionOptions): SessionOptions => ({
    ...buildWorkerSessionOptions({
      role: { ...role, progressProbe: tracker.probe },
      ledger,
      acceptance,
      permissionIntent: workerIntent,
      parentId,
      workerId,
      ...(queue ? { queue } : {}),
      childEvents,
      onEvent: () => persistence.flush(),
    }),
    clock: () => run.clock,
    reviewedOutside: async () => (await twinDriver?.reviews()) ?? false,
    onWorkerStuck: watchdog.stuck,
    watchTerminal: watchdog.watchTerminal,
  });
  const talkerSessionOptions = (role: SessionOptions, withNotices = false): SessionOptions =>
    buildTalkerSessionOptions({
      role,
      ledger,
      parentId,
      onEvent: () => persistence.flush(),
      completionGuard: () => acceptance.guard(run.executing || worker.isBusy()),
      ...(withNotices ? { takeNotices: notices.take } : {}),
    });
  worker = createSession(
    executionOptions(initial.worker),
    childEvents.map((item) => item.event),
  );
  talker = createSession(talkerSessionOptions(initial.talker, true));
  worker.subscribe((event) => {
    if (event.type === "session.started") run.lastTurnReason = undefined;
    else if (event.type === "turn.finished") run.lastTurnReason = event.reason;
    if (event.type !== "worker.event") recovery.note(event);
    const forwarded = mapped(event);
    if (forwarded.type === "worker.event" && event.type !== "worker.event")
      acceptance.note(event, forwarded.event);
    emit(forwarded);
    if (forwarded.type === "worker.event") note(forwarded.event);
  });
  talker.subscribe((event) => {
    if (event.type === "session.started") acceptance.humanStart(event);
    if (event.type === "steer.applied" && isHuman(event.actor)) acceptance.human(event.text);
    if (event.type !== "worker.event") attachmentsRelay.noteEvent(event);
    emit(event);
    if (event.type === "session.finished") {
      notices.onTalkerEnd();
    }
  });
  let handle: SessionHandle;
  if (setup.twin)
    twinDriver = new SessionTwinDriver(
      {
        ...setup,
        sessionId: () => parentId,
        ledger,
        emit,
        sendToChat: (c) => handle.send(c),
        sendToWorker: (c) => {
          if (c.type === "queue.add" && c.mode === "steer") acceptance.reopen(c.text);
          return worker.send(c);
        },
        isWorkerRunning: () => run.executing || worker.isBusy(),
      },
      setup.events,
    );
  handle = {
    getSessionId: () => parentId,
    getHistory: () => talker.getHistory(),
    accountUsage: (event, price) => charge(ledger, event, price, publishEvent),
    appendHistory: (...messages) => talker.appendHistory?.(...messages),
    isRunning: () =>
      run.executing || talker.isBusy() || worker.isBusy() || notices.busy || rollback.busy,
    isBusy: () => handle.isRunning?.() === true || talker.peek().jobs + worker.peek().jobs > 0,
    peek: () => peekConversation(talker, worker),
    waitsFor: (id) => talker.waitsFor(id) || worker.waitsFor(id),
    subscribe: (listener) => bus.subscribe(listener),
    update(next) {
      Object.assign(options, next);
      if (next.budgets)
        ledger.setLimits({
          maxTokens: next.budgets.maxTokens,
          maxCostUsd: next.budgets.maxCostUsd,
        });
      configuring = configuring
        .then(async () => {
          const roles = await setup.configure(options, control);
          questionOptions = roles.talker;
          workerOptions = roles.worker;
          talker.update(talkerSessionOptions(roles.talker));
          worker.update(executionOptions(roles.worker));
        })
        .catch(report);
    },
    async send(command: Command): Promise<unknown> {
      if (command.type === "status")
        return {
          ...((await talker.send(command)) as object),
          worker: workerStatus(),
          taskBudget: ledger.view(),
          twin: { running: twinDriver?.isBusy() ?? false },
        };
      if (command.type === "stop") {
        run.stop();
        if (acceptance.state?.phase !== "accepted") acceptance.phase("stopped");
        if (command.target === "worker")
          return worker.send({ type: "stop", ...(command.mode ? { mode: command.mode } : {}) });
        muted = true;
        twinDriver?.stop();
        return Promise.all([talker.send(command), worker.send(command)]);
      }
      if (isWaiterCommand(command)) {
        const onIdleWorkerAnswer =
          !run.executing && !worker.isBusy()
            ? (prompt: string) =>
                void handle
                  .send({ type: "run", sessionId: parentId, prompt, ...authorOf(command) })
                  .catch(report)
            : undefined;
        return routeWaiterCommand(worker, talker, command, onIdleWorkerAnswer);
      }
      if (command.type === "subagent.message") return worker.send(command);
      if (command.type === "tool.cancel") {
        const raw = references.raw(command.callId);
        if (raw) return worker.send({ ...command, callId: raw });
        if (command.callId.startsWith("w_")) return { cancelled: false };
      }
      if (
        command.type === "subagent.stop" ||
        command.type === "jobs.list" ||
        command.type === "jobs.stop"
      )
        return routeSharedJobs(worker, talker, command);
      const startTalker = (cmd: Extract<Command, { type: "run" }>) => {
        talkerRun = talker.send({ ...cmd, sessionId: parentId });
        return talkerRun;
      };
      if (command.type === "context.compact") return compactConversation(worker, command);
      if (command.type === "run" && command.summaryWake) return startTalker(command);
      await configuring;
      if (command.type === "run") {
        muted = false;
        if (command.attachments?.length) attachmentsRelay.noteCommandPaths(command.attachments);
        if (command.reasoning) run.pendingReasoning = command.reasoning;
        if (command.difficulty) run.difficulty = command.difficulty;
        const canResume =
          !command.internal &&
          (command.resumed || command.continuation || command.prompt.trim() === RESUME_PROMPT) &&
          !run.executing &&
          !rollback.busy &&
          !worker.isBusy() &&
          acceptance.state &&
          acceptance.state.phase !== "accepted";
        if (canResume) {
          await run.start(
            `${acceptance.resume()}\n\n${recovery.markdown()}`,
            command.resumed ? "resumed" : "continuation",
          );
          return run.result;
        }
        acceptance.humanStart(command);
        const { reasoning: _r, ...talkerCmd } = command;
        if (!talker.isBusy()) return startTalker(talkerCmd);
        // Queued text counts as the words of the person, so a wake never becomes one.
        if (command.internal) throw new Error("The chat is busy.");
        const { difficulty: _d, ...steer } = talkerCmd;
        command = {
          ...steer,
          type: "queue.add",
          text: command.prompt,
          mode: "steer",
          ...(command.clientId ? { id: command.clientId } : {}),
        };
      }
      if (command.type === "queue.send") muted = false;
      if (command.type === "queue.add") {
        if (command.attachments?.length) attachmentsRelay.noteCommandPaths(command.attachments);
        if (command.mode === "steer" && isHuman(command.actor)) acceptance.human(command.text);
      }
      return talker.send(command);
    },
    async flush() {
      await Promise.all([talker.flush(), worker.flush()]);
      await persistence.flush();
    },
    async dispose() {
      disposed = true;
      twinDriver?.dispose();
      run.stop();
      await Promise.all([talker.send({ type: "stop" }), worker.send({ type: "stop" })]);
      await Promise.allSettled([talkerRun, notices.run, run.settled, configuring]);
      await Promise.all([talker.dispose(), worker.dispose()]);
      await persistence.flush();
    },
  };
  return handle;
}

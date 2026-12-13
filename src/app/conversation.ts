import workerNotice from "../../prompts/worker-notice.md" with { type: "text" };
import { createEventBus } from "../core/session/event-bus";
import { isPersistentEvent, SessionPersistence } from "../core/session/persistence";
import { createSession, type SessionHandle, type SessionOptions } from "../core/session/session";
import type { Command, Event, ReasoningEffort, RunResult, SessionEvent } from "../core/types";
import { restoredQueue } from "../store/queue";
import type { ToolContext } from "../tools/types";
import { ConversationAcceptance } from "./conversation-acceptance";
import { conversationBudget } from "./conversation-budget";
import {
  compactConversation,
  conversationBudgetChanged,
  isWaiterCommand,
  peekConversation,
  routeSharedJobs,
  routeWaiterCommand,
} from "./conversation-helpers";
import type { ConversationOptions } from "./conversation-options";
import { restoreWorkerResult } from "./conversation-restore";
import { RESUME_PROMPT } from "./service-commands";
import { SessionTwinDriver } from "./session-twin";
import { answerWorkerQuestion } from "./talker-question";
import { TaskProgressTracker } from "./task-progress-tracker";
import {
  appendAttachmentsNote,
  type ResolvedWorkerAttachments,
  WorkerAttachmentRelay,
} from "./worker-attachments";
import {
  buildTalkerSessionOptions,
  buildWorkerSessionOptions,
  formatWorkerResultNotice,
  recordWorkerHaltFallback,
  runWorkerExecution,
  steerWorker,
} from "./worker-execution";
import { WorkerProgressScheduler } from "./worker-progress";
import { WorkerRecovery } from "./worker-recovery";
import { WorkerReferences } from "./worker-references";
import type { WorkerRequest } from "./worker-tool";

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
  const progress = new WorkerProgressScheduler(workerId, setup.progressIntervalMs);
  const notices = new Map<string, string>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let muted = false;
  let configuring = Promise.resolve();
  let workerRun: Promise<unknown> | undefined;
  let talkerRun: Promise<unknown> | undefined;
  let lastResult: RunResult | undefined;
  let lastWorkerTurnReason: string | undefined;
  let executing = false;
  let executionEpoch = 0;
  let pendingReasoning: ReasoningEffort | undefined;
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
  function publishEvent(event: Event): void {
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
  const takeNotices = () => {
    if (!notices.has("result")) {
      const update = progress.takeNotice();
      if (update) notices.set("progress", update);
    }
    const text = [...notices.values()].join("\n\n");
    notices.clear();
    return text ? [{ text: `${workerNotice.trim()}\n\n${text}`, kind: "notice" as const }] : [];
  };
  function wakeTalker(prompt: string, restoreResult?: string): void {
    talkerRun = talker.send({ type: "run", sessionId: parentId, prompt, internal: true });
    void talkerRun
      .catch((error: unknown) => {
        if (restoreResult && !notices.has("result")) notices.set("result", restoreResult);
        report(error);
      })
      .finally(schedule);
  }
  function schedule(): void {
    if (disposed || muted || timer) return;
    if (notices.has("result") && lastResult && ["done", "end"].includes(lastResult.stopReason)) {
      progress.clear();
      timer = setTimeout(() => {
        timer = undefined;
        if (talker.isBusy() || disposed || muted || !notices.size) return;
        const storedResult = notices.get("result");
        const notice = takeNotices()[0];
        if (notice) wakeTalker(notice.text, storedResult);
      }, 0);
      timer.unref?.();
      return;
    }
    const ready = () =>
      !disposed &&
      !muted &&
      executing &&
      !talker.isBusy() &&
      !notices.has("result") &&
      worker.peek().approvals === 0;
    progress.arm(ready, (update) => wakeTalker(`${workerNotice.trim()}\n\n${update}`));
  }
  function note(event: SessionEvent): void {
    if (!muted && !disposed) {
      if (progress.observe(event)) schedule();
    } else if (event.type === "session.finished") lastResult = event.result;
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
    lastResult = result;
    clearTimeout(timer);
    timer = undefined;
    progress.clear();
    notices.delete("progress");
    const resultNotice = formatWorkerResultNotice(result, acceptance, recovery.partial, workerId);
    notices.set("result", resultNotice);
    if (isDone) schedule();
    else {
      notices.delete("result");
      recordWorkerHaltFallback(talker, parentId, result, recovery.partial, resultNotice, emit);
    }
  }
  function startWorkerRun(
    task: string,
    resume?: "resumed" | "continuation",
    attached?: ResolvedWorkerAttachments,
  ): Promise<unknown> {
    lastResult = undefined;
    notices.clear();
    progress.start();
    const reasoning = pendingReasoning;
    pendingReasoning = undefined;
    executing = true;
    const epoch = ++executionEpoch;
    workerRun = runWorkerExecution(
      {
        worker,
        workerId,
        acceptance,
        ...(twinDriver ? { twinDriver } : {}),
        isActive: () => !disposed && !muted && epoch === executionEpoch,
        resetTurnReason: () => {
          lastWorkerTurnReason = undefined;
        },
        lastTurnReason: () => lastWorkerTurnReason,
        publish,
        report,
      },
      {
        task,
        ...(reasoning ? { reasoning } : {}),
        ...(resume ? { resume } : {}),
        ...(attached ? { attached } : {}),
      },
    ).finally(() => {
      if (epoch === executionEpoch) executing = false;
    });
    return workerRun;
  }
  function workerStatus() {
    return {
      ...worker.peek(),
      running: executing || worker.isBusy(),
      result: lastResult,
      acceptance: acceptance.state,
      recovery: recovery.view(),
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
    if (request.operation === "status") return workerStatus();
    if (request.operation === "stop") {
      executing = false;
      progress.clear();
      acceptance.phase("stopped");
      const stopped = await worker.send({ type: "stop", mode: "force" });
      await workerRun?.catch(() => undefined);
      return stopped;
    }
    if (request.operation === "steer") {
      if (!executing && !worker.isBusy())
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
    if (executing || worker.isBusy()) throw new Error("Worker is already running; use steer");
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
    const baseTask =
      request.operation === "resume"
        ? `${acceptance.resume()}\n\n${recovery.markdown()}`
        : acceptance.begin(request.task, request.assignment);
    startWorkerRun(
      appendAttachmentsNote(baseTask, attached?.noteSection),
      request.operation === "resume" ? "resumed" : undefined,
      attached,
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
  lastResult = restoreWorkerResult(setup.events, childEvents, notices, isAccepted);
  const mapped = (event: Event): Event => ({
    type: "worker.event",
    sessionId: parentId,
    event: references.event(event),
  });
  const queue = await restoredQueue(options.cwd, workerId);
  const executionOptions = (role: SessionOptions): SessionOptions =>
    buildWorkerSessionOptions({
      role: { ...role, progressProbe: tracker.probe },
      ledger,
      acceptance,
      permissionIntent: workerIntent,
      parentId,
      workerId,
      ...(queue ? { queue } : {}),
      childEvents,
      onEvent: () => persistence.flush(),
    });
  const talkerSessionOptions = (role: SessionOptions, withNotices = false): SessionOptions =>
    buildTalkerSessionOptions({
      role,
      ledger,
      parentId,
      onEvent: () => persistence.flush(),
      completionGuard: () => acceptance.guard(executing || worker.isBusy()),
      ...(withNotices ? { takeNotices } : {}),
    });
  worker = createSession(executionOptions(initial.worker));
  talker = createSession(talkerSessionOptions(initial.talker, true));
  worker.subscribe((event) => {
    if (event.type === "session.started") lastWorkerTurnReason = undefined;
    else if (event.type === "turn.finished") lastWorkerTurnReason = event.reason;
    if (event.type !== "worker.event") recovery.note(event);
    const forwarded = mapped(event);
    if (forwarded.type === "worker.event" && event.type !== "worker.event")
      acceptance.note(event, forwarded.event);
    emit(forwarded);
    if (forwarded.type === "worker.event") note(forwarded.event);
  });
  talker.subscribe((event) => {
    if (event.type === "session.started") acceptance.humanStart(event);
    if (event.type === "steer.applied" && event.actor !== "twin") acceptance.human(event.text);
    if (event.type !== "worker.event") attachmentsRelay.noteEvent(event);
    emit(event);
    if (event.type === "session.finished") {
      progress.markTalkerActivity();
      schedule();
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
        isWorkerRunning: () => executing || worker.isBusy(),
        managedWorkerFinal: true,
        ...(options.loadMedia ? { loadMedia: options.loadMedia } : {}),
      },
      setup.events,
    );
  handle = {
    getSessionId: () => parentId,
    getHistory: () => talker.getHistory(),
    appendHistory: (...messages) => talker.appendHistory?.(...messages),
    isBusy: () =>
      executing ||
      talker.isBusy() ||
      worker.isBusy() ||
      timer !== undefined ||
      talker.peek().jobs + worker.peek().jobs > 0,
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
        executing = false;
        progress.clear();
        acceptance.phase("stopped");
        if (command.target === "worker")
          return worker.send({ type: "stop", ...(command.mode ? { mode: command.mode } : {}) });
        executionEpoch++;
        muted = true;
        clearTimeout(timer);
        timer = undefined;
        notices.clear();
        twinDriver?.stop();
        return Promise.all([talker.send(command), worker.send(command)]);
      }
      if (isWaiterCommand(command)) {
        const onIdleWorkerAnswer =
          !executing && !worker.isBusy()
            ? (prompt: string) =>
                void handle.send({ type: "run", sessionId: parentId, prompt }).catch(report)
            : undefined;
        return routeWaiterCommand(worker, talker, command, onIdleWorkerAnswer);
      }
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
        if (command.reasoning) pendingReasoning = command.reasoning;
        const canResume =
          !command.internal &&
          (command.resumed || command.continuation || command.prompt.trim() === RESUME_PROMPT) &&
          !executing &&
          !worker.isBusy() &&
          acceptance.state &&
          acceptance.state.phase !== "accepted";
        if (canResume) {
          await startWorkerRun(
            `${acceptance.resume()}\n\n${recovery.markdown()}`,
            command.resumed ? "resumed" : "continuation",
          );
          return lastResult;
        }
        acceptance.humanStart(command);
        const { reasoning: _r, ...talkerCmd } = command;
        if (!talker.isBusy()) return startTalker(talkerCmd);
        command = {
          ...talkerCmd,
          type: "queue.add",
          text: command.prompt,
          mode: "steer",
          ...(command.clientId ? { id: command.clientId } : {}),
        };
      }
      if (command.type === "queue.send") muted = false;
      if (command.type === "queue.add") {
        if (command.attachments?.length) attachmentsRelay.noteCommandPaths(command.attachments);
        if (command.mode === "steer" && command.actor !== "twin") acceptance.human(command.text);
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
      executionEpoch++;
      clearTimeout(timer);
      progress.clear();
      await Promise.all([talker.send({ type: "stop" }), worker.send({ type: "stop" })]);
      await Promise.allSettled([talkerRun, workerRun, configuring]);
      await Promise.all([talker.dispose(), worker.dispose()]);
      await persistence.flush();
    },
  };
  return handle;
}

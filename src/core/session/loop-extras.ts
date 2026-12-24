import { HarnessError } from "../../errors";
import type { FileDiagnostics } from "../../tools/diagnostics/types";
import type { ReadTracker } from "../../tools/util/read-tracker";
import type { RunGuardOptions } from "../loop/run-guards";
import type { MessageTime } from "../message-time";
import { buildZeroStepPreflight } from "../preflight";
import type { Command, Event, Message, ReasoningEffort, SessionId } from "../types";
import { dispatch, shouldWakeFromCommand } from "./commands";
import { resolveCommandWake } from "./drain-queue";
import type { SessionOptions } from "./options";
import type { RunClock } from "./run-clock";
import type { prepareSessionInput } from "./run-input";
import type { RunExtras, SessionRuntime } from "./runtime";

export async function prepareSessionPreflight(
  options: SessionOptions,
  history: readonly Message[],
  summaryWake: boolean,
  prompt: string,
  reads: ReadTracker,
  diagnostics: FileDiagnostics,
  pace: RunClock["mode"],
): Promise<{ preflightText?: string; shadowCheckCommand?: string }> {
  const enablePreflight =
    history.length === 0 &&
    !summaryWake &&
    options.role !== "talker" &&
    (options.preflight === true || process.env.FLECTEN_BENCHMARK === "1");
  const preflight = enablePreflight
    ? await buildZeroStepPreflight(options.cwd, prompt, reads).catch(() => undefined)
    : undefined;
  if (preflight?.preloadedFiles.length) diagnostics.warmup?.(preflight.preloadedFiles);
  // A sprint skips the project check, in the background too.
  const shadowCheckCommand =
    pace !== "sprint" &&
    (options.shadowVerify === true || process.env.FLECTEN_BENCHMARK === "1") &&
    preflight?.detectedCheckCommand
      ? preflight.detectedCheckCommand
      : undefined;
  return {
    ...(preflight ? { preflightText: preflight.text } : {}),
    ...(shadowCheckCommand ? { shadowCheckCommand } : {}),
  };
}

/** Extension ports that may append context between the steps of a run. */
export function sessionPorts(options: SessionOptions) {
  return {
    ...(options.modules ? { modules: options.modules } : {}),
    ...(options.skills ? { skills: options.skills } : {}),
  };
}

/** Working set and per-run guards; summary wakes, structured roles and the talker skip guards. */
export function sessionLoopExtras(
  options: SessionOptions,
  summaryWake: boolean,
  pace: RunClock["mode"],
): {
  progressProbe?: NonNullable<SessionOptions["progressProbe"]>;
  workingSetTokens?: number;
  guards?: RunGuardOptions;
  critic?: boolean;
  turnMeter?: boolean;
  freshLook?: () => Promise<boolean>;
} {
  const workingSet = options.context.workingSetTokens
    ? { workingSetTokens: options.context.workingSetTokens }
    : {};
  if (summaryWake || options.responseFormat === "structured" || options.role === "talker") {
    return workingSet;
  }
  return {
    ...(options.progressProbe &&
    !options.taskBudget?.hasLimits() &&
    options.budgets?.maxTokens === undefined &&
    options.budgets?.maxCostUsd === undefined
      ? { progressProbe: options.progressProbe }
      : {}),
    ...workingSet,
    ...(options.critic && pace !== "sprint" ? { critic: true } : {}),
    ...(options.turnMeter ? { turnMeter: true } : {}),
    freshLook: async () => !(await options.reviewedOutside?.()),
    guards: {
      ...(options.onWorkerStuck ? { onStuck: options.onWorkerStuck } : {}),
      stepReflection: options.loop.stepReflection !== false,
      // Top-level reasoning effort stays constant across a session to preserve provider KV-cache.
      reasoningSandwich: false,
    },
  };
}

export async function runNonRunCommand(
  runtime: SessionRuntime,
  command: Exclude<Command, { type: "run" }>,
  currentSessionId: string | undefined,
  onClearHold: () => void,
  onStartQueued: (sessionId: string, mode: "any" | "steer", itemId?: string) => void,
  publishState: () => void,
  runningSubagents: number,
): Promise<unknown> {
  const preWake = shouldWakeFromCommand(runtime, command);
  const result = await dispatch(runtime, command);
  const wake = resolveCommandWake(runtime, command, preWake);
  if (wake && result && currentSessionId) {
    if (wake.clearHold) onClearHold();
    onStartQueued(currentSessionId, wake.mode, wake.itemId);
  }
  publishState();
  return command.type === "status" && result && typeof result === "object"
    ? { ...(result as Record<string, unknown>), activeSubagents: runningSubagents }
    : result;
}

export async function disposeSessionResources(resources: {
  controller?: AbortController | undefined;
  calls: { abortAll(err: Error): void };
  approvals: { dispose(): void };
  questions: { dispose(): void };
  jobs: { dispose(): void };
  queuedRun?: Promise<unknown> | undefined;
  currentSessionId?: string | undefined;
  closeModule?: ((id: string) => Promise<void>) | undefined;
  subagents: { dispose(): Promise<void> };
  terminals: { closeAll(): Promise<void> };
  disposeDiagnostics?: (() => Promise<void>) | undefined;
  flushPersistence: () => Promise<void>;
}): Promise<void> {
  resources.controller?.abort("stopped");
  resources.calls.abortAll(new Error("Session closed"));
  resources.approvals.dispose();
  resources.questions.dispose();
  resources.jobs.dispose();
  await resources.queuedRun;
  if (resources.currentSessionId && resources.closeModule) {
    await resources.closeModule(resources.currentSessionId);
  }
  await Promise.all([
    resources.subagents.dispose(),
    resources.terminals.closeAll(),
    resources.disposeDiagnostics ? resources.disposeDiagnostics() : Promise.resolve(),
  ]);
  await resources.flushPersistence();
}

export function buildSessionStartedEvent(
  sessionId: SessionId,
  options: SessionOptions,
  prompt: string,
  prepared: Awaited<ReturnType<typeof prepareSessionInput>> & { time: MessageTime },
  extras: RunExtras,
  budget: import("./budget").RunBudget,
  reasoning?: ReasoningEffort,
): Event {
  const { input, attached, difficulty, time } = prepared;
  return {
    type: "session.started",
    sessionId,
    provider: options.providerId,
    model: options.model,
    ...(options.role ? { role: options.role } : {}),
    prompt,
    ...(input === prompt ? {} : { input }),
    time,
    ...(attached.media.length > 0 ? { attachments: attached.media } : {}),
    attachmentSnapshot: attached.snapshot,
    ...(extras.contexts?.length ? { contexts: extras.contexts } : {}),
    ...(reasoning ? { reasoning } : {}),
    effort: reasoning ?? "auto",
    ...(extras.voiceShare === undefined ? {} : { voiceShare: extras.voiceShare }),
    ...(extras.surface === undefined ? {} : { surface: extras.surface }),
    ...(difficulty ? { difficulty } : {}),
    ...(options.variant ? { variant: options.variant } : {}),
    ...(options.promptStamp && !options.language ? { system: options.promptStamp } : {}),
    ...(extras.queueId ? { queueId: extras.queueId } : {}),
    ...(extras.resumed ? { resumed: true } : {}),
    ...(extras.continuation ? { continuation: true } : {}),
    ...(extras.internal ? { internal: true } : {}),
    ...(extras.actor ? { actor: extras.actor } : {}),
    ...(extras.orchestrator ? { orchestrator: extras.orchestrator } : {}),
    ...(extras.startedBy ? { startedBy: extras.startedBy } : {}),
    ...(budget.hasLimits() ? { budget: budget.view() } : {}),
  };
}

export async function runPrePromptHooks(
  runHooks: (
    event: "sessionStart" | "userPromptSubmit",
    payload: { prompt: string },
    signal: AbortSignal,
  ) => Promise<{ blocked?: boolean; reason?: string; context?: string[] } | undefined>,
  prompt: string,
  signal: AbortSignal,
): Promise<string[]> {
  const context: string[] = [];
  const startHook = await runHooks("sessionStart", { prompt }, signal);
  context.push(...(startHook?.context ?? []));
  if (startHook?.blocked) {
    throw new HarnessError(
      "invalid_input",
      `Session blocked by hook: ${startHook.reason ?? "sessionStart denied the operation"}`,
    );
  }
  const promptHook = await runHooks("userPromptSubmit", { prompt }, signal);
  context.push(...(promptHook?.context ?? []));
  if (promptHook?.blocked) {
    throw new HarnessError(
      "invalid_input",
      `Prompt blocked by hook: ${promptHook.reason ?? "userPromptSubmit denied the operation"}`,
    );
  }
  return context;
}

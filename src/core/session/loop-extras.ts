import { HarnessError } from "../../errors";
import type { FileDiagnostics } from "../../tools/diagnostics/types";
import type { ReadTracker } from "../../tools/util/read-tracker";
import type { RunGuardOptions } from "../loop/run-guards";
import { buildZeroStepPreflight } from "../preflight";
import type { Command, Event, Message, ReasoningEffort, SessionId } from "../types";
import { dispatch, shouldWakeFromCommand } from "./commands";
import { resolveCommandWake } from "./drain-queue";
import type { SessionOptions } from "./options";
import type { RunExtras, SessionRuntime } from "./runtime";

export async function prepareSessionPreflight(
  options: SessionOptions,
  history: readonly Message[],
  summaryWake: boolean,
  prompt: string,
  reads: ReadTracker,
  diagnostics: FileDiagnostics,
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
  const shadowCheckCommand =
    (options.shadowVerify === true || process.env.FLECTEN_BENCHMARK === "1") &&
    preflight?.detectedCheckCommand
      ? preflight.detectedCheckCommand
      : undefined;
  return {
    ...(preflight ? { preflightText: preflight.text } : {}),
    ...(shadowCheckCommand ? { shadowCheckCommand } : {}),
  };
}

/** Working set and per-run guards; summary wakes, structured roles and the talker skip guards. */
export function sessionLoopExtras(
  options: SessionOptions,
  summaryWake: boolean,
): {
  progressProbe?: NonNullable<SessionOptions["progressProbe"]>;
  workingSetTokens?: number;
  guards?: RunGuardOptions;
  critic?: boolean;
  turnMeter?: boolean;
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
    ...(options.critic ? { critic: true } : {}),
    ...(options.turnMeter ? { turnMeter: true } : {}),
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
  input: string,
  attached: {
    media: import("../attachment-reference").AttachmentReference[];
    snapshot: import("../attachment-reference").AttachmentSnapshot;
  },
  extras: RunExtras,
  budget: import("./budget").RunBudget,
  reasoning?: ReasoningEffort,
): Event {
  return {
    type: "session.started",
    sessionId,
    provider: options.providerId,
    model: options.model,
    ...(options.role ? { role: options.role } : {}),
    prompt,
    ...(input === prompt ? {} : { input }),
    ...(attached.media.length > 0 ? { attachments: attached.media } : {}),
    attachmentSnapshot: attached.snapshot,
    ...(extras.contexts?.length ? { contexts: extras.contexts } : {}),
    ...(reasoning ? { reasoning } : {}),
    ...(options.variant ? { variant: options.variant } : {}),
    ...(options.promptStamp && !options.language ? { system: options.promptStamp } : {}),
    ...(extras.queueId ? { queueId: extras.queueId } : {}),
    ...(extras.resumed ? { resumed: true } : {}),
    ...(extras.continuation ? { continuation: true } : {}),
    ...(extras.internal ? { internal: true } : {}),
    ...(extras.actor ? { actor: extras.actor } : {}),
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

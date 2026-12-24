import continueEmpty from "../../../prompts/loop/continue-empty.md" with { type: "text" };
import continueGoal from "../../../prompts/loop/continue-goal.md" with { type: "text" };
import continueLength from "../../../prompts/loop/continue-length.md" with { type: "text" };
import continueProtocol from "../../../prompts/loop/continue-protocol.md" with { type: "text" };
import repetitionLoopNotice from "../../../prompts/loop/repetition-loop.md" with { type: "text" };
import truncatedCall from "../../../prompts/loop/truncated-call.md" with { type: "text" };
import { isHuman } from "../../../shared/actor";
import { isObject } from "../../util/json";
import { parseCompletionSignal } from "../goal/completion";
import type { GoalState } from "../goal/state";
import type { CompletionSignal, GoalTodo } from "../goal/types";
import { messageTime, withTime } from "../message-time";
import { publishedPageResult } from "../pages/runtime";
import type { AssistantMessage, Message, ToolResult } from "../types";
import { formatRepetitionLoop } from "./repetition";
import type { StreamedTurn } from "./stream";
import type { LoopOptions } from "./types";

export const CONTINUE_LENGTH = continueLength.trim();
export const CONTINUE_EMPTY = continueEmpty.trim();
export const CONTINUE_PROTOCOL = continueProtocol.trim();
export const CONTINUE_REPETITION = repetitionLoopNotice.trim();
export const TRUNCATED_CALL = truncatedCall.trim();
const CONTINUE_GOAL = continueGoal.trim();
const GOAL_NO_PROGRESS_LIMIT = 3;
const PROTOCOL_STREAK_LIMIT = 3;
// ponytail: a fixed ceiling stops a finished model that never signals completion. Replace it with
// a check for new evidence between reminders if long runs start reaching it.
const PROTOCOL_RUN_LIMIT = 12;

export interface DoneResult {
  summary: string;
  evidence: string[];
}

export function pushSyntheticNotice(messages: Message[], text: string, options: LoopOptions): void {
  messages.push({ role: "user", content: text, synthetic: true });
  options.emit({ type: "notice.applied", text, internal: true });
}

/** A resumed pass continues the history as it is; the prompt is already in it. */
export function openRun(messages: Message[], prompt: string, options: LoopOptions): void {
  if (options.resume) return;
  messages.push(initialMessage(prompt, options));
  // The preflight is context the model keeps for the whole run. It is recorded as a notice,
  // so a reopened session replays the same history instead of dropping it.
  if (options.preflightText) pushSyntheticNotice(messages, options.preflightText, options);
}

/** Publish the already checkpointed deliverable without asking the model to reconstruct it. */
export function publishPageResult(
  text: string | undefined,
  messages: Message[],
  options: LoopOptions,
): DoneResult | undefined {
  if (!text) return undefined;
  const remaining = options.goal?.remainingCriteria() ?? [];
  const issue =
    options.completionGuard?.() ??
    (remaining.length ? `Cannot finish while work remains:\n${remaining.join("\n")}` : undefined);
  if (issue) {
    pushSyntheticNotice(messages, issue, options);
    return undefined;
  }
  const done = { summary: text, evidence: [] };
  messages.push({
    role: "assistant",
    content: publishedPageResult(text),
    reasoning: "",
    toolCalls: [],
  });
  markGoalDone(options.goal, done);
  options.emit({ type: "message.started" });
  options.emit({
    type: "message.finished",
    text,
    reasoning: "",
    toolCalls: [],
    summary: text,
    complete: true,
  });
  return done;
}

export function continueGoalMessage(goal: GoalState): string {
  const remaining = goal
    .remainingCriteria()
    .map((criterion, index) => `${index + 1}. ${criterion}`);
  return [CONTINUE_GOAL, ...remaining].join("\n");
}

export function goalTodosOf(data: unknown): GoalTodo[] | undefined {
  if (!isObject(data) || data.kind !== "todo" || data.op === "list") {
    return undefined;
  }
  const source = Array.isArray(data.items)
    ? data.items
    : Array.isArray(data.todos)
      ? data.todos
      : undefined;
  if (!source) return undefined;
  const todos: GoalTodo[] = [];
  for (const entry of source) {
    if (!isObject(entry)) return undefined;
    if (typeof entry.content !== "string" || typeof entry.status !== "string") return undefined;
    todos.push({ content: entry.content, status: entry.status });
  }
  return todos;
}

export function blockGoal(goal: GoalState | undefined, reason: string): void {
  if (goal?.status === "active") goal.markBlocked(reason);
}

function initialMessage(prompt: string, options: LoopOptions): Message {
  return {
    role: "user",
    content: prompt,
    ...(options.syntheticPrompt ? { synthetic: true } : {}),
    ...(options.sentAt === undefined ? {} : { sentAt: options.sentAt }),
    ...(options.difficulty ? { difficulty: options.difficulty } : {}),
    effort: options.reasoning ?? "auto",
    ...(options.userSource === undefined ? {} : { memorySource: options.userSource }),
    ...(options.language
      ? { workingLanguage: "en" as const, sourceLanguage: options.language.language }
      : {}),
    ...(options.attachments && options.attachments.length > 0
      ? { images: options.attachments }
      : {}),
  };
}

export function parseTurnCompletion(
  message: AssistantMessage,
  stopReason: string,
  options: LoopOptions,
): CompletionSignal | undefined {
  if (
    options.responseFormat === "structured" ||
    options.responseFormat === "plain" ||
    options.toolContext.subagents?.inbox.pending
  )
    return undefined;
  if (message.toolCalls.length > 0 || stopReason === "max_tokens") return undefined;
  return parseCompletionSignal(message.content);
}

export function doneFromToolResult(result: ToolResult): DoneResult | undefined {
  const data = result.data;
  if (!result.terminate || data === null || typeof data !== "object" || !("kind" in data)) {
    return undefined;
  }
  const record = data as { kind?: unknown; summary?: unknown; evidence?: unknown };
  if (record.kind !== "done" || typeof record.summary !== "string") return undefined;
  return {
    summary: record.summary,
    evidence: Array.isArray(record.evidence)
      ? record.evidence.filter((item): item is string => typeof item === "string")
      : [],
  };
}

export function markGoalDone(goal: GoalState | undefined, done: DoneResult): void {
  goal?.markMet(done.summary.trim() === "" ? undefined : done.summary);
  for (const item of done.evidence) {
    if (goal && item.trim() !== "" && !goal.evidence.includes(item)) goal.addEvidence(item);
  }
}

export interface GoalProgress {
  evidenceCount: number;
  criteria: string;
}

export function goalProgress(goal: GoalState): GoalProgress {
  return { evidenceCount: goal.evidence.length, criteria: goal.criteria.join("\n") };
}

export function goalProgressed(goal: GoalState, before: GoalProgress, usedTools: boolean): boolean {
  return (
    usedTools ||
    goal.evidence.length > before.evidenceCount ||
    goal.criteria.join("\n") !== before.criteria
  );
}

export class TurnContinuations {
  #lengthAttempts = 0;
  #emptyAttempts = 0;
  #protocolStreak = 0;
  #protocolTotal = 0;
  #pageIncompleteAttempts = 0;
  #repetitionAttempts = 0;
  #sawToolCall = false;
  #noProgressTurns = 0;

  resetForToolUse(): void {
    this.#sawToolCall = true;
    this.#protocolStreak = 0;
    this.#lengthAttempts = 0;
    this.#emptyAttempts = 0;
    this.#pageIncompleteAttempts = 0;
    this.#repetitionAttempts = 0;
  }

  takeRepetitionLoop(limit = 1): boolean {
    if (this.#repetitionAttempts >= limit) return false;
    this.#repetitionAttempts += 1;
    return true;
  }

  takePageIncomplete(limit = 3): boolean {
    if (this.#pageIncompleteAttempts >= limit) return false;
    this.#pageIncompleteAttempts += 1;
    return true;
  }

  takeLength(stopReason: string, limit: number): boolean {
    if (stopReason !== "max_tokens" || this.#lengthAttempts >= limit) return false;
    this.#lengthAttempts += 1;
    return true;
  }

  takeEmpty(visible: boolean, limit: number): boolean {
    if (visible || this.#emptyAttempts >= limit) return false;
    this.#emptyAttempts += 1;
    return true;
  }

  /** Text without a tool call or a completion signal: remind, as long as reminders still lead to work. */
  takeProtocol(): boolean {
    if (!this.#sawToolCall || this.#protocolExhausted()) return false;
    this.#protocolStreak += 1;
    this.#protocolTotal += 1;
    return true;
  }

  /** A run that ignored every reminder ends without its model ever having claimed completion. */
  endReason(): "end" | "completion_missing" {
    return this.#protocolExhausted() ? "completion_missing" : "end";
  }

  #protocolExhausted(): boolean {
    return (
      this.#protocolStreak >= PROTOCOL_STREAK_LIMIT || this.#protocolTotal >= PROTOCOL_RUN_LIMIT
    );
  }

  noteGoalContinuation(): void {
    this.#noProgressTurns = 0;
  }

  noteGoalProgress(progressed: boolean): boolean {
    this.#noProgressTurns = progressed ? 0 : this.#noProgressTurns + 1;
    return this.#noProgressTurns >= GOAL_NO_PROGRESS_LIMIT;
  }
}

export function handleRepetitionLoop(
  streamed: StreamedTurn,
  messages: Message[],
  continuations: TurnContinuations,
  options: LoopOptions,
  turn: number,
): { recover: true } | { recover: false; summary: string } {
  const detail = streamed.repetitionLoop
    ? formatRepetitionLoop(streamed.repetitionLoop.hit, streamed.repetitionLoop.channel)
    : "Stopped repetition doom loop.";
  options.emit({ type: "message.reset", reason: "repetition_loop" });
  if (continuations.takeRepetitionLoop()) {
    pushSyntheticNotice(messages, `${detail}\n\n${CONTINUE_REPETITION}`, options);
    options.emit({ type: "turn.finished", turn, reason: "repetition_loop" });
    return { recover: true };
  }
  blockGoal(options.goal, detail);
  options.emit({ type: "turn.finished", turn, reason: "repetition_loop" });
  return { recover: false, summary: detail };
}

export async function takeSteering(messages: Message[], options: LoopOptions): Promise<boolean> {
  const steered = (await options.takeSteering?.()) ?? [];
  const inbox = options.toolContext.childInbox ?? options.toolContext.subagents?.inbox;
  if (options.toolContext.childInbox)
    await options.toolContext.childInbox.checkpoint(options.signal);
  const incoming = inbox?.notices();
  if (incoming) pushSyntheticNotice(messages, incoming, options);
  for (const steer of steered) {
    const { writtenAt, voiceShare, surface } = steer;
    const time =
      steer.kind === "notice"
        ? undefined
        : messageTime(messages, { writtenAt, voiceShare, surface });
    const effort = options.reasoning ?? "auto";
    const input = options.language ? await options.language.input(steer.text) : steer.text;
    messages.push({
      role: "user",
      content: withTime(input, time),
      ...(time ? { sentAt: time.sentAt, effort } : {}),
      ...(steer.kind !== "notice" && isHuman(steer.actor) && options.allowUserMemory
        ? { memorySource: steer.display ?? steer.text }
        : {}),
      ...(options.language
        ? { workingLanguage: "en" as const, sourceLanguage: options.language.language }
        : {}),
      ...(steer.attachments && steer.attachments.length > 0 ? { images: steer.attachments } : {}),
    });
    if (steer.kind === "notice") {
      const hook = await options.hooks?.run(
        "notification",
        {
          sessionId: options.toolContext.sessionId,
          cwd: options.toolContext.cwd,
          notification: { level: "info", message: steer.text, code: "job_completed" },
        },
        options.signal,
      );
      for (const run of hook?.runs ?? []) options.emit({ type: "hook.finished", hook: run });
      options.emit({ type: "notice.applied", text: input });
      continue;
    }
    // A changed human instruction invalidates the reviewer's original intent context.
    // Another agent redirects the run too, but its words are not the person's vocabulary.
    if (isHuman(steer.actor)) options.dictionary?.observe(steer.display ?? steer.text);
    if (steer.actor !== "twin") delete options.userSource;
    options.emit({
      type: "steer.applied",
      text: steer.display ?? steer.text,
      ...(input !== (steer.display ?? steer.text) ? { input } : {}),
      ...(time ? { time } : {}),
      effort,
      ...(voiceShare === undefined ? {} : { voiceShare }),
      ...(surface === undefined ? {} : { surface }),
      ...(steer.queueId ? { queueId: steer.queueId } : {}),
      ...(steer.actor ? { actor: steer.actor } : {}),
      ...(steer.orchestrator ? { orchestrator: steer.orchestrator } : {}),
      ...(steer.attachmentRefs?.length ? { attachments: steer.attachmentRefs } : {}),
      ...(steer.attachmentSnapshot ? { attachmentSnapshot: steer.attachmentSnapshot } : {}),
      ...(steer.contexts?.length ? { contexts: steer.contexts } : {}),
    });
  }
  return !!incoming || steered.length > 0;
}

/** Messages queued during a final stream get a turn before the report is sealed. */
export async function deferChildCompletion(options: LoopOptions): Promise<boolean> {
  const inbox = options.toolContext.childInbox;
  if (!inbox) return false;
  await inbox.checkpoint(options.signal);
  if (inbox.pending || inbox.updates.size) return true;
  inbox.closed = true;
  return false;
}

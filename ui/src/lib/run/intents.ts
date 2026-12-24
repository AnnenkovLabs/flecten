/**
 * What thread cards ask the run store to do. Cards sit deep inside the thread, so they send
 * a window event instead of passing callbacks through every level, like task rename does.
 */

import type { QuestionAnswer } from "../../../../shared/question";
import type { RunStore } from "../run.svelte";

/** `stop` cancels a running compaction, `cancel` a scheduled one, `check` asks if it can run. */
export type CompactionControl = "stop" | "cancel" | "check";

export type ApprovalChoice = "allow_once" | "allow_session" | "allow_always" | "deny";

export interface RunIntents {
  approval(sessionId: string, id: string, choice: ApprovalChoice, feedback?: string): void;
  questionAnswer?(sessionId: string, id: string, answers: QuestionAnswer[], note?: string): void;
  questionDismiss?(sessionId: string, id: string, note?: string): void;
  cancelTool(callId: string): void;
  continueTask(): void;
  compactContext?(focus?: string): void;
  controlCompaction?(action: CompactionControl): void;
  stopJob(id: string): void;
}

const APPROVAL = "flecten:approval";
const QUESTION_ANSWER = "flecten:question-answer";
const QUESTION_DISMISS = "flecten:question-dismiss";
const CANCEL_TOOL = "flecten:tool-cancel";
const CONTINUE = "flecten:task-continue";
const COMPACT = "flecten:context-compact";
const COMPACTION = "flecten:compaction-control";
const STOP_JOB = "flecten:job-stop";
export const OPEN_SUBAGENT = "flecten:subagent-open";
export function openSubagent(id: string): void {
  emit(OPEN_SUBAGENT, { id });
}

function emit(name: string, detail: Record<string, unknown>): void {
  window.dispatchEvent(new CustomEvent(name, { detail }));
}

export function answerQuestion(
  sessionId: string,
  id: string,
  answers: QuestionAnswer[],
  note?: string,
): void {
  emit(QUESTION_ANSWER, { sessionId, id, answers, ...(note !== undefined ? { note } : {}) });
}

export function dismissQuestion(sessionId: string, id: string, note?: string): void {
  emit(QUESTION_DISMISS, { sessionId, id, ...(note !== undefined ? { note } : {}) });
}

export function answerApproval(
  sessionId: string,
  id: string,
  choice: ApprovalChoice,
  feedback?: string,
): void {
  emit(APPROVAL, { sessionId, id, choice, ...(feedback !== undefined ? { feedback } : {}) });
}

export function cancelToolCall(callId: string): void {
  emit(CANCEL_TOOL, { callId });
}

export function continueTask(): void {
  emit(CONTINUE, {});
}

export function compactContext(focus?: string): void {
  emit(COMPACT, typeof focus === "string" ? { focus } : {});
}

export function controlCompaction(action: CompactionControl): void {
  emit(COMPACTION, { action });
}

export function stopJob(id: string): void {
  emit(STOP_JOB, { id });
}

function detailOf(event: Event): Record<string, unknown> {
  const detail = (event as CustomEvent<unknown>).detail;
  return detail && typeof detail === "object" ? (detail as Record<string, unknown>) : {};
}

function isChoice(value: unknown): value is ApprovalChoice {
  return (
    value === "allow_once" ||
    value === "allow_session" ||
    value === "allow_always" ||
    value === "deny"
  );
}

export function listenRunIntents(run: RunStore): () => void {
  return listenIntents({
    approval: (sessionId, id, choice, feedback) =>
      void run.task.respondApproval(sessionId, id, choice, feedback),
    questionAnswer: (sessionId, id, answers, note) =>
      void run.task.respondQuestion(sessionId, id, answers, note),
    questionDismiss: (sessionId, id, note) => void run.task.dismissQuestion(sessionId, id, note),
    cancelTool: (callId) => void run.task.cancelTool(callId),
    continueTask: () => run.controls.continue(),
    compactContext: (focus) => void run.task.compact(focus),
    controlCompaction: (a) => (a === "stop" ? run.stop() : void run.task.controlCompaction(a)),
    stopJob: (id) => void run.task.stopJob(id),
  });
}

/** Subscribes to card intents; returns the unsubscribe. */
function listenIntents(target: RunIntents): () => void {
  const listeners: Array<[string, (event: Event) => void]> = [
    [
      APPROVAL,
      (event) => {
        const { sessionId, id, choice, feedback } = detailOf(event);
        if (typeof sessionId === "string" && typeof id === "string" && isChoice(choice)) {
          target.approval(
            sessionId,
            id,
            choice,
            typeof feedback === "string" ? feedback : undefined,
          );
        }
      },
    ],
    [
      QUESTION_ANSWER,
      (event) => {
        const { sessionId, id, answers, note } = detailOf(event);
        if (typeof sessionId === "string" && typeof id === "string" && Array.isArray(answers)) {
          target.questionAnswer?.(
            sessionId,
            id,
            answers as QuestionAnswer[],
            typeof note === "string" ? note : undefined,
          );
        }
      },
    ],
    [
      QUESTION_DISMISS,
      (event) => {
        const { sessionId, id, note } = detailOf(event);
        if (typeof sessionId === "string" && typeof id === "string") {
          target.questionDismiss?.(sessionId, id, typeof note === "string" ? note : undefined);
        }
      },
    ],
    [
      CANCEL_TOOL,
      (event) => {
        const { callId } = detailOf(event);
        if (typeof callId === "string") target.cancelTool(callId);
      },
    ],
    [CONTINUE, () => target.continueTask()],
    [
      COMPACT,
      (event) => {
        const { focus } = detailOf(event);
        target.compactContext?.(typeof focus === "string" ? focus : undefined);
      },
    ],
    [
      COMPACTION,
      (event) => {
        const { action } = detailOf(event);
        if (action === "stop" || action === "cancel" || action === "check")
          target.controlCompaction?.(action);
      },
    ],
    [
      STOP_JOB,
      (event) => {
        const { id } = detailOf(event);
        if (typeof id === "string") target.stopJob(id);
      },
    ],
  ];
  for (const [name, listener] of listeners) window.addEventListener(name, listener);
  return () => {
    for (const [name, listener] of listeners) window.removeEventListener(name, listener);
  };
}

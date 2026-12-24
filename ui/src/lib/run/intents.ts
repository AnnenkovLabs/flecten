/**
 * What thread cards ask the run store to do. Cards sit deep inside the thread, so they send
 * a window event instead of passing callbacks through every level, like task rename does.
 */

import type { QuestionAnswer } from "../../../../shared/question";

/** `stop` cancels a running compaction, `cancel` a scheduled one, `check` asks if it can run. */
export type CompactionControl = "stop" | "cancel" | "check";

export type ApprovalChoice = "allow_once" | "allow_session" | "allow_always" | "deny";

/** Where a card stands: a side chat's id, or nothing for the main chat. */
type Chat = string | undefined;

export interface RunIntents {
  approval(sessionId: string, id: string, choice: ApprovalChoice, feedback?: string): void;
  questionAnswer?(sessionId: string, id: string, answers: QuestionAnswer[], note?: string): void;
  questionDismiss?(sessionId: string, id: string, note?: string): void;
  cancelTool(chat: Chat, callId: string): void;
  continueTask(chat: Chat): void;
  compactContext?(chat: Chat, focus?: string): void;
  controlCompaction?(chat: Chat, action: CompactionControl): void;
  stopJob(chat: Chat, id: string): void;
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

export function cancelToolCall(chat: Chat, callId: string): void {
  emit(CANCEL_TOOL, { chat, callId });
}

export function continueTask(chat: Chat): void {
  emit(CONTINUE, { chat });
}

export function compactContext(chat: Chat, focus?: string): void {
  emit(COMPACT, { chat, ...(focus === undefined ? {} : { focus }) });
}

export function controlCompaction(chat: Chat, action: CompactionControl): void {
  emit(COMPACTION, { chat, action });
}

export function stopJob(chat: Chat, id: string): void {
  emit(STOP_JOB, { chat, id });
}

function detailOf(event: Event): Record<string, unknown> {
  const detail = (event as CustomEvent<unknown>).detail;
  return detail && typeof detail === "object" ? (detail as Record<string, unknown>) : {};
}

function chatOf(detail: Record<string, unknown>): Chat {
  return typeof detail.chat === "string" ? detail.chat : undefined;
}

function isChoice(value: unknown): value is ApprovalChoice {
  return (
    value === "allow_once" ||
    value === "allow_session" ||
    value === "allow_always" ||
    value === "deny"
  );
}

/** Subscribes the run store to card intents; returns the unsubscribe. */
export function listenIntents(target: RunIntents): () => void {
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
        const detail = detailOf(event);
        if (typeof detail.callId === "string") target.cancelTool(chatOf(detail), detail.callId);
      },
    ],
    [CONTINUE, (event) => target.continueTask(chatOf(detailOf(event)))],
    [
      COMPACT,
      (event) => {
        const detail = detailOf(event);
        const { focus } = detail;
        target.compactContext?.(chatOf(detail), typeof focus === "string" ? focus : undefined);
      },
    ],
    [
      COMPACTION,
      (event) => {
        const detail = detailOf(event);
        const { action } = detail;
        if (action === "stop" || action === "cancel" || action === "check")
          target.controlCompaction?.(chatOf(detail), action);
      },
    ],
    [
      STOP_JOB,
      (event) => {
        const detail = detailOf(event);
        if (typeof detail.id === "string") target.stopJob(chatOf(detail), detail.id);
      },
    ],
  ];
  for (const [name, listener] of listeners) window.addEventListener(name, listener);
  return () => {
    for (const [name, listener] of listeners) window.removeEventListener(name, listener);
  };
}

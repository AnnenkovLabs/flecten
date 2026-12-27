import { PLAN_CHANGE, PLAN_START } from "../../../shared/plan";
import {
  type PendingQuestion,
  parseRecommendedLabel,
  type QuestionAnswer,
} from "../../../shared/question";
import type { Card, CardChoice } from "../contracts";
import { type MessageKey, t } from "../text";
import type { Approval } from "./events";

const TITLES: Record<string, MessageKey> = {
  shell: "May I run this command?",
  write: "May I change this file?",
  read: "May I read this file?",
  network: "May I use the internet?",
  mcp: "May I use an external tool?",
  skill: "May I use a skill?",
  external_path: "May I touch a file outside the project?",
};

/** The one thing being allowed, whole: what is left out could be the dangerous part. */
function subject({ action, target, tool }: Approval): string {
  if (["shell", "network", "read", "write", "external_path"].includes(action)) return target;
  return target && target !== tool ? `${tool}\n${target}` : tool;
}

export function approvalCard(approval: Approval): Card {
  const risks = approval.risks ?? [];
  const dangerous = risks.length > 0 || approval.humanOnly === true;
  return {
    id: approval.id,
    kind: "approval",
    title: t(TITLES[approval.action] ?? "May I use an external tool?"),
    detail: subject(approval),
    risks: risks.map((risk) => risk.label),
    dangerous,
    choices: [
      { id: "allow", label: t("Yes, once"), tone: "yes" },
      ...(dangerous
        ? []
        : [{ id: "allow_session", label: t("Yes, for this chat"), tone: "plain" as const }]),
      { id: "deny", label: t("No"), tone: "no" },
    ],
  };
}

/** The two answers to a plan are wire words; the person reads them in their language. */
const PLAN_LABELS: Record<string, MessageKey> = {
  [PLAN_START]: "Start work",
  [PLAN_CHANGE]: "Change the plan",
};

/** A request with several questions is asked one card at a time, then answered at once. */
export interface Asking {
  question: PendingQuestion;
  answers: QuestionAnswer[];
}

export const cardId = (asking: Asking): string => `${asking.question.id}#${asking.answers.length}`;

export function questionCard(asking: Asking): Card {
  const item = asking.question.questions[asking.answers.length]!;
  // A plan is what is being approved; otherwise the options are explained under each other.
  const detail =
    item.plan?.text ??
    item.options
      .flatMap(({ label, description }) =>
        description ? [`${parseRecommendedLabel(label).text}: ${description}`] : [],
      )
      .join("\n");
  return {
    id: cardId(asking),
    kind: "question",
    title: item.question,
    ...(detail ? { detail } : {}),
    ...(item.multiple ? { multiple: true } : {}),
    choices: [
      ...item.options.map((option, index) => ({
        id: String(index),
        label: PLAN_LABELS[option.label]
          ? t(PLAN_LABELS[option.label]!)
          : parseRecommendedLabel(option.label).text,
        tone: "plain" as const,
      })),
      ...(item.multiple ? [{ id: "done", label: t("Confirm"), tone: "yes" as const }] : []),
      { id: "skip", label: t("Skip"), tone: "plain" },
    ],
  };
}

/** Records one answer. Returns the command once the last question is answered or the request is skipped. */
export function answerQuestion(
  asking: Asking,
  choice: CardChoice,
): Record<string, unknown> | undefined {
  const { question, answers } = asking;
  if (choice.id === "skip") return { type: "question.dismiss", id: question.id };
  const item = question.questions[answers.length]!;
  const picked = choice.ids ?? (choice.id === undefined ? [] : [choice.id]);
  answers.push({
    id: item.id,
    values: picked.flatMap((id) => item.options[Number(id)]?.label ?? []),
    ...(choice.text ? { customText: choice.text } : {}),
  });
  return answers.length < question.questions.length
    ? undefined
    : { type: "question.respond", id: question.id, answers };
}

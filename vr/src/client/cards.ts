import {
  type PendingQuestion,
  parseRecommendedLabel,
  type QuestionAnswer,
} from "../../../shared/question";
import type { Card } from "../contracts";
import { type MessageKey, t } from "../text";
import type { Approval } from "./events";
import { baseName } from "./labels";

const TITLES: Record<string, MessageKey> = {
  shell: "May I run this command?",
  write: "May I change this file?",
  read: "May I read this file?",
  network: "May I use the internet?",
  mcp: "May I use an external tool?",
  skill: "May I use a skill?",
  external_path: "May I touch a file outside the project?",
};

/** The one thing being allowed, in words a person can check. */
function subject(approval: Approval): string {
  const { action, target } = approval;
  if (action === "shell") return target.length > 180 ? `${target.slice(0, 180)}…` : target;
  if (action === "network") return URL.canParse(target) ? new URL(target).host : target;
  if (action === "read" || action === "write" || action === "external_path")
    return baseName(target);
  return approval.tool;
}

export function approvalCard(approval: Approval): Card {
  const risks = approval.risks ?? [];
  const dangerous = risks.length > 0 || approval.humanOnly === true;
  return {
    id: approval.id,
    kind: "approval",
    title: t(TITLES[approval.action] ?? "May I use an external tool?"),
    detail: [subject(approval), ...risks.map((risk) => risk.label)].join("\n"),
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

/** A request with several questions is asked one card at a time, then answered at once. */
export interface Asking {
  question: PendingQuestion;
  answers: QuestionAnswer[];
}

export const cardId = (asking: Asking): string => `${asking.question.id}#${asking.answers.length}`;

export function questionCard(asking: Asking): Card {
  const item = asking.question.questions[asking.answers.length]!;
  return {
    id: cardId(asking),
    kind: "question",
    title: item.question,
    choices: [
      ...item.options.map((option, index) => ({
        id: String(index),
        label: parseRecommendedLabel(option.label).text,
        tone: "plain" as const,
      })),
      { id: "skip", label: t("Skip"), tone: "plain" },
    ],
  };
}

/** Records one answer. Returns the command once the last question is answered or the request is skipped. */
export function answerQuestion(
  asking: Asking,
  choice: { id?: string; text?: string },
): Record<string, unknown> | undefined {
  const { question, answers } = asking;
  if (choice.id === "skip") return { type: "question.dismiss", id: question.id };
  const item = question.questions[answers.length]!;
  const option = choice.id === undefined ? undefined : item.options[Number(choice.id)];
  answers.push({
    id: item.id,
    values: option ? [option.label] : [],
    ...(choice.text ? { customText: choice.text } : {}),
  });
  return answers.length < question.questions.length
    ? undefined
    : { type: "question.respond", id: question.id, answers };
}

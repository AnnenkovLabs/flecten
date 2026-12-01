import { formatQuestionAnswers, type QuestionItem } from "../../../shared/question";
import type { ToolResult } from "../../core/types";
import type { ToolContext } from "../types";
import { defineTool } from "../types";
import { type AskArgs, askSpec } from "./schema";

function buildItems(args: AskArgs): QuestionItem[] {
  const usedIds = new Set<string>();
  return args.questions.map((entry, index) => {
    let id = entry.id ?? `q${index + 1}`;
    while (usedIds.has(id)) id = `${id}_${index + 1}`;
    usedIds.add(id);
    return {
      id,
      header: entry.header,
      question: entry.question,
      options: entry.options.map((option) => ({
        label: option.label,
        ...(option.description !== undefined && option.description.length > 0
          ? { description: option.description }
          : {}),
      })),
      ...(entry.multiple ? { multiple: true } : {}),
      ...(entry.allowCustom === false ? { allowCustom: false } : {}),
    };
  });
}

export async function runAsk(args: AskArgs, context: ToolContext): Promise<ToolResult> {
  if (context.signal.aborted) {
    return {
      ok: false,
      output: "",
      error: "Question cancelled because the run stopped.",
      data: { kind: "question", status: "aborted", questions: [], answers: [] },
    };
  }
  const questions = buildItems(args);
  if (!context.questions) {
    return {
      ok: false,
      output: "",
      error:
        "Interactive user questions are unavailable in this execution scope. Choose a sensible default or explain what decision is needed in your response.",
      data: { kind: "question", status: "unavailable", questions, answers: [] },
    };
  }

  const promptId = `q_${crypto.randomUUID()}`;
  const prompt = {
    id: promptId,
    ...(context.callId ? { callId: context.callId } : {}),
    ...(context.permissionActor ? { actor: context.permissionActor } : {}),
    ...(args.background ? { background: true } : {}),
    questions,
  };

  if (args.background && context.questions.askBackground) {
    context.questions.askBackground(prompt);
    return {
      ok: true,
      output:
        "Question posted in the background. Continue independent work; the user's answer will arrive asynchronously when they reply.",
      data: {
        kind: "question",
        id: promptId,
        status: "pending",
        background: true,
        questions,
        answers: [],
      },
    };
  }

  const resolution = await context.questions.ask(prompt, context.signal);

  if (resolution.status === "aborted") {
    return {
      ok: false,
      output: "",
      error: "Question cancelled because the run stopped.",
      data: {
        kind: "question",
        id: promptId,
        status: "aborted",
        questions,
        answers: [],
      },
    };
  }

  if (resolution.status === "dismissed") {
    const note = resolution.note?.trim();
    return {
      ok: false,
      output: "",
      error: note
        ? `User dismissed the question with note: ${note}`
        : "User dismissed the question without answering. Do not assume an answer; pause or explain what is needed.",
      data: {
        kind: "question",
        id: promptId,
        status: "dismissed",
        questions,
        answers: [],
        ...(note ? { note } : {}),
      },
    };
  }

  return {
    ok: true,
    output: formatQuestionAnswers(questions, resolution.answers, resolution.note),
    data: {
      kind: "question",
      id: promptId,
      status: "answered",
      questions,
      answers: resolution.answers,
      ...(resolution.note ? { note: resolution.note } : {}),
    },
  };
}

export const askTool = defineTool({
  ...askSpec,
  timeoutMs: () => 24 * 60 * 60_000,
  execute: runAsk,
});

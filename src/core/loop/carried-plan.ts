import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import planCarried from "../../../prompts/plan-carried.md" with { type: "text" };
import { estimateTokens, PROFILE_4 } from "../../context";
import { approvedPlan } from "../../security/holds";
import { todoSpec } from "../../tools/todo/schema";
import { redact } from "../../util/redact";
import type { Message } from "../types";

const MAX_PLAN_TOKENS = 8_000;

/**
 * The plan is finished when the last todo list written since its approval is all closed.
 * shortcut: a list compacted away counts as unfinished; store a finished mark if that hurts.
 */
function finished(messages: readonly Message[]): boolean {
  for (let index = messages.length - 1; index >= 0; index--) {
    const message = messages[index];
    if (message?.role === "tool" && message.name === "plan_submit") return false;
    if (message?.role !== "assistant") continue;
    const call = message.toolCalls?.findLast((each) => each.name === "todo");
    if (!call) continue;
    const list = todoSpec.schema.safeParse(call.args).data?.items ?? [];
    return (
      list.length > 0 &&
      list.every((item) => item.status === "completed" || item.status === "cancelled")
    );
  }
  return false;
}

/** What a compaction summary keeps of the approved plan: its file, and its text when it fits. */
export async function carriedPlan(options: {
  cwd?: string;
  sessionId?: string;
  approvalSessionId?: string;
  priorMessages: readonly Message[];
  contextLimit?: number;
}): Promise<string> {
  const chatId = options.approvalSessionId ?? options.sessionId;
  const path = chatId ? approvedPlan(chatId) : undefined;
  if (!path || finished(options.priorMessages)) return "";
  const notice = `\n\n${planCarried.trim().replace("{{path}}", () => path)}`;
  const text = await readFile(resolve(options.cwd ?? ".", path), "utf8").catch(() => "");
  const budget = Math.min(MAX_PLAN_TOKENS, Math.floor((options.contextLimit ?? 0) * 0.2));
  return text && estimateTokens(text, PROFILE_4).tokens <= budget
    ? `${notice}\n\n${redact(text).trim()}`
    : notice;
}

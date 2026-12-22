import { z } from "zod";
import { pageStartIndex } from "../../context";
import { parsePageCommand } from "../pages/control";
import { PageRuntime } from "../pages/runtime";
import type { Message, ToolCall, ToolResult } from "../types";
import { contextEstimate } from "./context";
import { lastEffort } from "./context-messages";
import { resetStablePrefix } from "./prefix-guard";
import type { LoopOptions } from "./types";

const RewindTriggerSchema = z.object({
  kind: z.literal("context_page_rewind"),
  summary: z.string(),
  next: z.string(),
  focus: z.string().optional(),
});

function findBeginPair(
  messages: readonly Message[],
  start: number,
): [Message, Message] | undefined {
  const beginCalls = new Map<string, ToolCall>();
  for (let i = start + 1; i < messages.length; i += 1) {
    const msg = messages[i];
    if (msg?.role === "assistant") {
      for (const call of msg.toolCalls) {
        if (call.name !== "context") continue;
        const parsed = parsePageCommand(call.args);
        if (parsed.success && parsed.data.op === "begin") beginCalls.set(call.id, call);
      }
    } else if (msg?.role === "tool" && msg.name === "context" && !msg.isError) {
      const call = beginCalls.get(msg.toolCallId);
      if (call) {
        return [{ role: "assistant", content: "", reasoning: "", toolCalls: [call] }, { ...msg }];
      }
    }
  }
  return undefined;
}

/** Shared rewind mutation used by both live loop execution and durable event replay. */
export function applyContextRewind(
  messages: Message[],
  rewind: { readonly summary: string; readonly next: string; readonly focus?: string | undefined },
  hadActivePage = new PageRuntime(messages).active() !== undefined,
): void {
  const start = pageStartIndex(messages);
  const startMsg = messages[start];
  const hasActiveSummary =
    startMsg?.role === "user" && Boolean(startMsg.contextSummary?.activePage);
  const beginPair = hasActiveSummary ? undefined : findBeginPair(messages, start);
  const removed = messages.splice(start + 1);
  if (hadActivePage && beginPair) {
    messages.push(...beginPair);
  }
  // A level the person raised inside the rewound stretch stays raised.
  const effort = lastEffort(removed);
  const focusLine = rewind.focus ? `\nFocus: ${rewind.focus}` : "";
  messages.push({
    role: "user",
    content: `[Context Rewound]\nSummary: ${rewind.summary}\nNext: ${rewind.next}${focusLine}`,
    synthetic: true,
    ...(effort ? { effort } : {}),
  });
}

/**
 * Rewinds dead-end exploration inside the active page back to `pageStartIndex(messages)`
 * while keeping the active page open and disk files untouched.
 */
export async function runInContextRewind(
  messages: Message[],
  results: readonly ToolResult[],
  options: LoopOptions,
  pages: PageRuntime,
): Promise<boolean> {
  let trigger: z.infer<typeof RewindTriggerSchema> | undefined;
  for (const result of results) {
    if (!result.ok) continue;
    const parsed = RewindTriggerSchema.safeParse(result.data);
    if (parsed.success) {
      trigger = parsed.data;
      break;
    }
  }
  if (!trigger) return false;

  applyContextRewind(messages, trigger, pages.active() !== undefined);
  options.toolContext.reads?.clearShownRanges();
  resetStablePrefix(messages);
  options.emit({
    type: "context.rewound",
    summary: trigger.summary,
    next: trigger.next,
    ...(trigger.focus ? { focus: trigger.focus } : {}),
  });
  options.emit({
    type: "context.usage",
    used: contextEstimate(options.system, messages, options.tools),
    window: options.contextWindow,
    reserve: options.reserveTokens,
    source: "estimate",
  });
  return true;
}

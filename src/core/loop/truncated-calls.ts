import type { Message, ToolCall, ToolResult } from "../types";
import { toolMessage } from "./tool-message";
import { executeCalls, type ToolExecutionOptions } from "./tools";
import { TRUNCATED_CALL, type TurnContinuations } from "./turn";
import type { LoopOptions } from "./types";

type Observe = (call: ToolCall, result: ToolResult) => Promise<ToolResult>;

/**
 * A response cut off by max_tokens: run every complete call except the cut tail, close the tail
 * with an error result, and tell the loop whether to continue or end the run.
 */
export async function settleTruncatedCalls(
  toolCalls: readonly ToolCall[],
  speculative: ToolExecutionOptions["speculative"],
  execution: ToolExecutionOptions,
  options: LoopOptions,
  messages: Message[],
  continuations: TurnContinuations,
  turn: number,
  observe: Observe,
): Promise<"continue" | "stopped" | "end"> {
  const completeCalls = toolCalls.slice(0, -1).filter((call) => {
    const prepared = options.tools.prepare(call);
    return !prepared.error && typeof call.args === "object" && call.args !== null;
  });
  const truncated = (call: ToolCall): void => {
    const result: ToolResult = { ok: false, output: "", error: TRUNCATED_CALL };
    options.emit({ type: "tool.started", call });
    options.emit({ type: "tool.finished", call, result });
    messages.push(toolMessage(call, result));
  };
  if (completeCalls.length === toolCalls.length - 1 && completeCalls.length > 0) {
    const results: ToolResult[] = [];
    await executeCalls(completeCalls, { ...execution, speculative }, options.emit, results);
    speculative?.cancelAll();
    for (const [index, call] of completeCalls.entries()) {
      const result = results[index];
      if (result) messages.push(toolMessage(call, await observe(call, result)));
    }
    const tail = toolCalls.at(-1);
    if (tail) truncated(tail);
    continuations.resetForToolUse();
    if (options.stopSignal?.aborted) {
      options.emit({ type: "turn.finished", turn, reason: "stopped" });
      return "stopped";
    }
    options.emit({ type: "turn.finished", turn, reason: "tool_use" });
    return "continue";
  }
  speculative?.cancelAll();
  for (const call of toolCalls) truncated(call);
  if (options.stopSignal?.aborted) {
    options.emit({ type: "turn.finished", turn, reason: "stopped" });
    return "stopped";
  }
  const retryLen = continuations.takeLength("max_tokens", options.continuations);
  options.emit({ type: "turn.finished", turn, reason: retryLen ? "continue_length" : "end" });
  return retryLen ? "continue" : "end";
}

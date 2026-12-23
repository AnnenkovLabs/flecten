import type { ToolRegistry } from "../../tools/registry";
import { LIVE_TEXT_TOOLS } from "../../tools/tool-search";
import { resetStablePrefix } from "../loop/prefix-guard";
import type { Message } from "../types";
import { resolveRunTools, sessionDiagnosticsAvailable } from "./available-tools";
import type { SessionOptions } from "./options";

/** By chat history, then by model: which tools wait, and so what the texts list, follows it. */
const kept = new WeakMap<readonly Message[], Map<string, Map<string, string>>>();
/** The tools the last run of a chat offered. */
const offered = new WeakMap<readonly Message[], string>();

/**
 * Descriptions that list what is connected right now stay as the chat first sent them: a change in
 * the tools costs the cached prefix, and newer Claude models refuse the thinking that came before.
 * What came or went is told in a message.
 */
export function stableTools(
  tools: ToolRegistry,
  history: readonly Message[],
  model: string,
): ToolRegistry {
  const models = kept.get(history) ?? new Map<string, Map<string, string>>();
  kept.set(history, models);
  const texts = models.get(model) ?? new Map<string, string>();
  models.set(model, texts);
  for (const name of LIVE_TEXT_TOOLS) {
    const text = tools.get(name)?.description;
    if (text !== undefined && !texts.has(name)) texts.set(name, text);
  }
  return tools.keepTexts(texts);
}

export function sessionRunTools(
  options: SessionOptions,
  history: readonly Message[],
  diagnostics: unknown,
  run: { hasMemory: boolean; summaryWake: boolean },
): ToolRegistry {
  const tools = resolveRunTools(options, run.hasMemory, run.summaryWake, {
    hasQuestions: options.approvalTimeoutMs !== 0,
    hasDiagnostics: sessionDiagnosticsAvailable(diagnostics),
  });
  const stable = stableTools(tools, history, options.model);
  // A run may offer other tools than the one before: a summary wake offers none. That is a new
  // prefix, not a drift, which the guard would refuse as an overflow.
  const specs = JSON.stringify(stable.staticSpecs());
  if (offered.get(history) !== specs) resetStablePrefix(history);
  offered.set(history, specs);
  return stable;
}

/** After a compaction between runs nothing depends on the old texts, so the next run lists anew. */
export function forgetStableTools(history: readonly Message[]): void {
  kept.delete(history);
}

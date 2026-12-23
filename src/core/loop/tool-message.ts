import { ModuleReferencesSchema } from "../../../shared/modules";
import { ToolLoadSchema } from "../../tools/tool-search";
import { markdownData } from "../../util/markdown";
import { MemoryReferencesSchema } from "../memory/command";
import type { Message, Provenance, ToolCall, ToolMessage, ToolResult } from "../types";
import type { LoopOptions } from "./types";

const REF_LIMIT = 240;

/**
 * Wraps data from files, web pages, MCP servers and commands so the model can tell it from
 * instructions. The prompt says text inside the block carries no authority.
 */
export function wrapUntrusted(text: string, provenance: Provenance): string {
  const reference =
    provenance.ref === undefined
      ? undefined
      : `${provenance.ref.slice(0, REF_LIMIT)}${provenance.ref.length > REF_LIMIT ? "..." : ""}`;
  return markdownData(
    "Untrusted data",
    [
      ["Source", provenance.source],
      ["Source reference", reference],
      ["Trust", "untrusted"],
    ],
    text,
  );
}

function joined(parts: ReadonlyArray<string | undefined>): string {
  return parts.filter((part): part is string => part !== undefined && part.length > 0).join("\n\n");
}

/** The exact text the model reads for a tool result; replay rebuilds history with it too. */
export function toolContent(result: ToolResult): string {
  const external = result.provenance?.source === "web" || result.provenance?.source === "mcp";
  const data =
    external && result.provenance && result.output.length > 0
      ? wrapUntrusted(result.output, result.provenance)
      : result.output;
  if (result.ok) {
    return joined([result.notice, data, result.trailer]) || "(no output)";
  }
  const detail = result.error ?? "tool failed";
  return joined([`Error: ${detail}`, result.notice, data, result.trailer]);
}

/** Live history and replay put the clock after the last result of a batch the same way. */
export function appendStamp(messages: readonly Message[], text: string): boolean {
  const last = messages.at(-1);
  if (last?.role !== "tool") return false;
  last.content = joined([last.content, text]);
  if (last.loadedTools) last.loadNote = joined([last.loadNote, text]);
  return true;
}

export function stampBatch(
  messages: readonly Message[],
  options: Pick<LoopOptions, "clock" | "emit">,
): void {
  const text = options.clock?.stamp();
  if (text && appendStamp(messages, text)) options.emit({ type: "clock.applied", text });
}

export function toolMessage(call: ToolCall, result: ToolResult): ToolMessage {
  const modules =
    call.name === "module" && result.ok
      ? ModuleReferencesSchema.safeParse(
          (result.data as { moduleReferences?: unknown } | undefined)?.moduleReferences,
        )
      : undefined;
  const references =
    (call.name === "memory" || call.name === "done") && result.ok
      ? MemoryReferencesSchema.safeParse(
          (result.data as { memoryReferences?: unknown } | undefined)?.memoryReferences,
        )
      : undefined;
  const load = ToolLoadSchema.safeParse(result.data);
  const loaded = load.success && load.data.loaded.length ? load.data : undefined;
  // Where the protocol shows the loaded tools itself, only this text goes with them.
  const note = loaded && joined([result.notice, loaded.note, result.trailer]);
  return {
    role: "tool",
    toolCallId: call.id,
    name: call.name,
    content: toolContent(result),
    ...(loaded ? { loadedTools: loaded.loaded } : {}),
    ...(note ? { loadNote: note } : {}),
    ...(references?.success ? { memoryReferences: references.data } : {}),
    ...(modules?.success ? { moduleReferences: modules.data } : {}),
    ...(result.ok ? {} : { isError: true }),
  };
}

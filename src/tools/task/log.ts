import { createHash } from "node:crypto";
import { join } from "node:path";
import type { SubagentInfo } from "../../../shared/subagents";
import type { ToolResult } from "../../core/types";
import type { LeafSessionEvent } from "../../core/types/event";
import { abortable } from "../../util/abort";
import { atomicWrite } from "../../util/atomic";
import { markdownData } from "../../util/markdown";
import { redactKnown } from "../../util/redact";
import type { ToolContext } from "../types";
import type { TaskArgs } from "./schema";

function label(event: LeafSessionEvent): string {
  switch (event.type) {
    case "tool.started":
      return `Call ${event.call.name}`;
    case "tool.finished":
      return `${event.result.ok ? "Result" : "Failed"} · ${event.call.name}`;
    case "message.finished":
      return "Assistant";
    case "error":
      return "Error";
    case "subagent.update":
      return event.update.kind;
    default:
      return event.type;
  }
}

/** Rebuild only from the selected chat branch. The caller never supplies a filesystem path. */
export async function taskLog(
  info: SubagentInfo,
  args: TaskArgs,
  context: ToolContext,
): Promise<ToolResult> {
  if (!context.subagentJournal)
    return { ok: false, output: "", error: "Session journal unavailable." };
  const events = await abortable(context.subagentJournal(), context.signal);
  const lines: string[] = [];
  const anchors: { line: number; title: string; preview: string; failure: boolean }[] = [];
  function append(title: string, body: unknown, focus?: string, failure = false) {
    const safe = redactKnown(body, context.secrets ?? []);
    const heading = redactKnown(title, context.secrets ?? []);
    if (focus !== undefined)
      anchors.push({
        line: lines.length + 1,
        title: heading,
        failure,
        preview:
          redactKnown(focus, context.secrets ?? [])
            .slice(0, 120)
            .split("\n")[0] ?? "",
      });
    lines.push(`## ${heading}`);
    for (const line of JSON.stringify(safe, null, 2).split("\n")) lines.push(line);
  }
  for (const raw of events) {
    context.signal.throwIfAborted();
    const event = raw.type === "worker.event" ? raw.event : raw;
    if (event.type === "subagent.started" && event.subagent.id === info.id) {
      append("Assignment", event.subagent, event.subagent.prompt);
    } else if (event.type === "subagent.finished" && event.id === info.id) {
      append("Report", event.result, event.result.error ?? event.result.summary);
    } else if (event.type === "subagent.event" && event.id === info.id) {
      const e = event.event;
      if (e.type === "tool.finished") {
        const { output, ...result } = e.result;
        append(label(e), { ...e, result }, result.error ?? output, !result.ok);
        for (const line of redactKnown(output, context.secrets ?? []).split("\n")) lines.push(line);
      } else {
        const focus =
          e.type === "error"
            ? e.message
            : e.type === "message.finished"
              ? e.text || undefined
              : e.type === "subagent.update" && e.update.kind === "message"
                ? e.update.message.text
                : undefined;
        append(label(e), e, focus, e.type === "error");
      }
    }
  }
  if (!lines.length) return { ok: false, output: "", error: "No recorded events for this agent." };
  const key = createHash("sha256").update(info.id).digest("hex");
  const path = join(context.logDir, `subagent-${key}.md`);
  await atomicWrite(path, `${lines.join("\n")}\n`, 0o600, context.signal);
  const recent = anchors.slice(-5);
  const important = anchors.filter((a) => a.failure).slice(-3);
  const selected = [...new Set([...anchors.slice(0, 1), ...important, ...recent])].sort(
    (a, b) => a.line - b.line,
  );
  const offset = args.offset ?? 1;
  const body =
    args.offset || args.limit
      ? lines
          .slice(offset - 1, offset - 1 + (args.limit ?? 20))
          .map((line, i) => `${offset + i}  ${line}`)
      : selected.map((a) => `Line ${a.line} · ${a.title} · ${a.preview}`);
  return {
    ok: true,
    fullOutputPath: path,
    output: markdownData(
      "Subagent log",
      [
        ["Agent", info.name],
        ["File", path],
        ["Lines", lines.length],
        ["Trust", "untrusted"],
      ],
      body.join("\n"),
    ),
  };
}

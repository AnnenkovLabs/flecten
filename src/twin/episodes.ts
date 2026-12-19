import { z } from "zod";
import type { TwinSourceId } from "../../shared/twin";

const MAX_STEPS = 40;
const MAX_FIELD = 400;
const MAX_WORK = 4000;

const callPart = z.union([
  // Claude Code, Command Code.
  z
    .object({ type: z.literal("tool_use"), name: z.string(), input: z.unknown() })
    .transform((part) => ({ name: part.name, args: part.input })),
  // Oh My Pi.
  z
    .object({ type: z.literal("toolCall"), name: z.string(), arguments: z.unknown() })
    .transform((part) => ({ name: part.name, args: part.arguments })),
]);
const chatRecord = z.object({
  message: z.object({ role: z.literal("assistant"), content: z.array(z.unknown()) }),
});
const codexCall = z.object({
  type: z.literal("response_item"),
  payload: z.object({
    type: z.enum(["function_call", "custom_tool_call"]),
    name: z.string(),
    arguments: z.unknown().optional(),
    input: z.unknown().optional(),
  }),
});
const flectenCall = z.object({
  type: z.literal("tool.finished"),
  call: z.object({ name: z.string(), args: z.unknown() }),
});
const flectenRecord = z.object({
  event: z.union([
    flectenCall,
    z.object({ type: z.literal("worker.event"), event: flectenCall }).transform((e) => e.event),
  ]),
});

function clip(text: string, limit: number): string {
  return text.length <= limit ? text : `${text.slice(0, limit)}…`;
}

/** One step in one line of plain text: the tool and the arguments that show what changed. */
export function describeStep(name: string, args: unknown): string {
  let value = args;
  if (typeof value === "string") {
    try {
      value = JSON.parse(value);
    } catch {
      return `${name}: ${clip(value as string, MAX_FIELD)}`;
    }
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return name;
  const fields = Object.entries(value).flatMap(([key, field]) => {
    if (field === undefined || field === null || field === "") return [];
    const text = typeof field === "string" ? field : JSON.stringify(field);
    return [`${key}=${clip(text, MAX_FIELD)}`];
  });
  return fields.length ? `${name}: ${fields.join(" | ")}` : name;
}

/** Tool calls in one stored record, in the producer's own format. Results are not read. */
export function recordedSteps(id: TwinSourceId, value: unknown): string[] {
  if (id === "flecten") {
    const parsed = flectenRecord.safeParse(value);
    return parsed.success
      ? [describeStep(parsed.data.event.call.name, parsed.data.event.call.args)]
      : [];
  }
  if (id === "codex") {
    const parsed = codexCall.safeParse(value);
    if (!parsed.success) return [];
    const { name, arguments: args, input } = parsed.data.payload;
    return [describeStep(name, args ?? input)];
  }
  const parsed = chatRecord.safeParse(value);
  if (!parsed.success) return [];
  return parsed.data.message.content.flatMap((part) => {
    const call = callPart.safeParse(part);
    return call.success ? [describeStep(call.data.name, call.data.args)] : [];
  });
}

/** The end of a stretch of work matters most, so the oldest steps are the ones left out. */
export function workSummary(steps: readonly string[]): string {
  const kept: string[] = [];
  let room = MAX_WORK;
  for (const step of steps.slice(-MAX_STEPS).reverse()) {
    if (step.length + 1 > room) break;
    kept.unshift(step);
    room -= step.length + 1;
  }
  const skipped = steps.length - kept.length;
  return [...(skipped > 0 ? [`(${skipped} earlier steps)`] : []), ...kept].join("\n");
}

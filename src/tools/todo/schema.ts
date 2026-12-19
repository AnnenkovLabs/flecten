import { z } from "zod";
import { isObject } from "../../util/json";

export const todoStatuses = ["pending", "in_progress", "completed", "cancelled"] as const;
export type TodoStatus = (typeof todoStatuses)[number];

export const todoItemSchema = z
  .object({
    content: z.string().trim().min(1).max(240).describe("Short imperative task description"),
    status: z.enum(todoStatuses).default("pending").describe("Task status"),
  })
  .strict();

export const todoParametersSchema = z
  .object({
    items: z
      .array(todoItemSchema)
      .max(30)
      .describe("Complete ordered checklist; pass an empty array to clear"),
  })
  .strict();

/** Accepts the canonical `{ items }` shape and forgives legacy fields (`op`, `id`, `priority`). */
const todoRuntimeSchema = z.preprocess((raw) => {
  if (!isObject(raw)) return raw;
  if (raw.op === "clear") return { items: [] };
  const source = Array.isArray(raw.items)
    ? raw.items
    : Array.isArray(raw.todos)
      ? raw.todos
      : undefined;
  if (!source) return raw;
  const items = source.map((entry) => {
    if (!isObject(entry)) return entry;
    const text =
      typeof entry.content === "string"
        ? entry.content
        : typeof entry.step === "string"
          ? entry.step
          : entry.text;
    const status =
      typeof entry.status === "string" && (todoStatuses as readonly string[]).includes(entry.status)
        ? entry.status
        : "pending";
    return { content: text, status };
  });
  return { items };
}, todoParametersSchema);

export const todoSpec = {
  name: "todo",
  description:
    "Track a concise working checklist for multi-step work (3+ distinct steps). Send the complete list on every update: unfinished items you leave out stay open until you send them as completed or cancelled. An empty items array clears the list. Emit alongside your next real tool call rather than spending a solo turn. Keep at most one item in_progress.",
  schema: todoRuntimeSchema,
  parametersSchema: todoParametersSchema,
};

export type TodoArgs = z.infer<typeof todoParametersSchema>;
export type TodoItem = z.infer<typeof todoItemSchema>;

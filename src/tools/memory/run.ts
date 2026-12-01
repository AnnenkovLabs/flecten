import { z } from "zod";
import description from "../../../prompts/tool-description-memory.md" with { type: "text" };
import { MemoryCandidateParameterSchema, MemoryCandidateSchema } from "../../core/memory/command";
import { defineTool } from "../types";

const MemoryToolInputSchema = MemoryCandidateSchema.partial()
  .extend({
    cues: MemoryCandidateSchema.shape.cues.unwrap().optional(),
    operation: z.enum(["topics", "list", "read", "sources", "save", "forget", "reconcile"]),
    id: z.string().min(1).max(160).optional(),
    ids: z.array(z.string().min(1).max(160)).min(1).max(6).optional(),
    topic: z.string().min(1).max(64).optional(),
    save: z.array(MemoryCandidateSchema).max(8).optional(),
    forget: z
      .array(
        z
          .object({
            id: z.string().min(1).max(160),
            expectedRevision: z.number().int().positive(),
          })
          .strict(),
      )
      .max(8)
      .optional(),
    query: z.string().max(160).optional(),
    cursor: z.number().int().nonnegative().optional(),
  })
  .strict();

const DictionaryParameterSchema = z
  .object({
    id: z.string(),
    term: z.string(),
    aliases: z.array(z.string()),
    definition: z.string(),
    category: z.string(),
    clarification: z.string().optional(),
    sources: z.array(z.string()),
  })
  .strict();

const MemoryReconcileItemSchema = z
  .object({
    key: z.string(),
    kind: z.string(),
    summary: z.string(),
    content: z.string(),
    reason: z.string(),
    cues: z.array(z.string()).optional(),
    topics: z.array(z.string()).optional(),
    appliesWhen: z.string().optional(),
    priority: z.enum(["normal", "critical"]),
    expectedRevision: z.number(),
    evidence: z.array(
      z
        .object({
          role: z.enum(["user", "tool"]),
          quote: z.string(),
        })
        .strict(),
    ),
  })
  .strict();

// Compact provider schema without repetitive length/pattern bounds; runtime enforces MemoryToolInputSchema.
const MemoryToolParametersSchema = MemoryCandidateParameterSchema.partial()
  .extend({
    dictionary: DictionaryParameterSchema.optional(),
    operation: z.enum(["topics", "list", "read", "sources", "save", "forget", "reconcile"]),
    id: z.string().optional(),
    ids: z.array(z.string()).optional(),
    topic: z.string().optional(),
    save: z.array(MemoryReconcileItemSchema).optional(),
    forget: z
      .array(
        z
          .object({
            id: z.string(),
            expectedRevision: z.number(),
          })
          .strict(),
      )
      .optional(),
    query: z.string().optional(),
    cursor: z.number().optional(),
  })
  .strict();

export const memoryTool = defineTool({
  name: "memory",
  description: description.trim(),
  // Provider tool schemas require an object root; operation-specific validation lives in runtime.
  schema: MemoryToolInputSchema,
  parametersSchema: MemoryToolParametersSchema,
  mutating: true,
  execute: async (args, context) =>
    context.memory
      ? context.memory.execute(args)
      : {
          ok: false,
          output: "",
          error: "Project memory is not available in this execution scope.",
        },
});

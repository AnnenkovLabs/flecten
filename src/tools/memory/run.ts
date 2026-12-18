import { z } from "zod";
import description from "../../../prompts/tool-description-memory.md" with { type: "text" };
import readDescription from "../../../prompts/tool-description-memory-read.md" with {
  type: "text",
};
import {
  MemoryCandidateParameterSchema,
  MemoryCommandSchema,
  MemoryReadCommandSchema,
} from "../../core/memory/command";
import { defineTool } from "../types";

const DictionaryParameterSchema = z
  .object({
    id: z.string(),
    term: z.string(),
    aliases: z.array(z.string()).optional(),
    definition: z.string(),
    category: z.string(),
    clarification: z.string().optional(),
    sources: z.array(z.string()).optional(),
  })
  .strict();

// Keep the provider's object root flat. The registry validates the selected operation.
const MemorySaveParameters = MemoryCandidateParameterSchema.extend({
  dictionary: DictionaryParameterSchema.optional(),
});

const MemoryToolParametersSchema = MemorySaveParameters.partial()
  .extend({
    operation: z.enum(["topics", "list", "read", "sources", "save", "forget", "reconcile"]),
    id: z.string().optional(),
    ids: z.array(z.string()).optional(),
    topic: z.string().optional(),
    save: z.array(MemorySaveParameters).optional(),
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
  schema: MemoryCommandSchema,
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

export const memoryReadTool = defineTool({
  name: memoryTool.name,
  description: readDescription.trim(),
  schema: MemoryReadCommandSchema,
  execute: memoryTool.execute,
});

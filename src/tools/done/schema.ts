import { z } from "zod";
import description from "../../../prompts/tool-description-done.md" with { type: "text" };
import { MemoryCandidateSchema } from "../../core/memory/command";

export const doneWithoutMemoryParametersSchema = z
  .object({
    summary: z.string(),
    evidence: z.array(z.string()),
  })
  .strict();

const DoneMemoryCandidateSchema = z
  .object({
    key: z.string(),
    kind: z.string(),
    summary: z.string(),
    content: z.string(),
    reason: z.string(),
    cues: z.array(z.string()).optional(),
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

export const doneParametersSchema = doneWithoutMemoryParametersSchema
  .extend({
    memoryCandidates: DoneMemoryCandidateSchema.array().optional(),
  })
  .strict();

export const doneSpec = {
  name: "done",
  description: description.trim(),
  schema: z
    .object({
      summary: z.string().min(1).describe("What was done"),
      evidence: z.array(z.string().min(1)).min(1).describe("Concrete proof the work is complete"),
      // Definitions use memory.save; repeating its full schema here inflates every request.
      memoryCandidates: MemoryCandidateSchema.omit({ dictionary: true }).array().max(3).optional(),
    })
    .strict(),
  parametersSchema: doneParametersSchema,
};

// Completion is authoritative; optional memory validates inside the protected capture branch.
export const doneExecutionSchema = doneSpec.schema.extend({
  memoryCandidates: z.unknown().optional(),
});
export type DoneArgs = z.infer<typeof doneExecutionSchema>;

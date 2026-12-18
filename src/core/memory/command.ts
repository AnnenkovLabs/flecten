import { z } from "zod";
import { DictionaryEntrySchema } from "../../../shared/dictionary";
import { memoryKeySchema, memoryKindSchema } from "./schema";

const isoTimestamp = z
  .string()
  .min(1)
  .max(64)
  .refine(
    (value) => z.iso.datetime({ offset: true }).safeParse(value).success,
    "Invalid ISO-8601 timestamp",
  );

export const MemoryCandidateSchema = z
  .object({
    key: memoryKeySchema,
    kind: memoryKindSchema,
    summary: z.string().trim().min(1).max(160),
    content: z.string().trim().min(1).max(1600),
    reason: z.string().trim().min(1).max(500),
    cues: z.array(z.string().trim().min(1).max(80)).max(8).default([]),
    topics: z.array(z.string().trim().min(1).max(64)).max(3).optional(),
    appliesWhen: z.string().trim().min(1).max(300).optional(),
    dictionary: DictionaryEntrySchema.optional(),
    priority: z.enum(["normal", "critical"]),
    expiresAt: isoTimestamp.optional(),
    expectedRevision: z.number().int().nonnegative(),
    evidence: z
      .array(
        z
          .object({
            role: z.enum(["user", "tool"]),
            quote: z.string().min(8).max(1200),
          })
          .strict(),
      )
      .min(1)
      .max(4),
  })
  .strict();

// Default only new records. A partial update must never silently reclassify a
// lesson or demote a critical record, even when the revision matches.
const MemorySaveInput = MemoryCandidateSchema.partial({ kind: true, priority: true })
  .extend({ expectedRevision: MemoryCandidateSchema.shape.expectedRevision.default(0) })
  .refine(
    (item) =>
      item.expectedRevision === 0 || (item.kind !== undefined && item.priority !== undefined),
    "For an update, read the current record and include both kind and priority.",
  );

function completeSave<T extends z.infer<typeof MemorySaveInput>>(item: T) {
  return { ...item, kind: item.kind ?? "context", priority: item.priority ?? "normal" };
}

export const MemoryReadCommandSchema = z.discriminatedUnion("operation", [
  z
    .object({ operation: z.literal("topics"), cursor: z.number().int().nonnegative().optional() })
    .strict(),
  z
    .object({
      operation: z.literal("list"),
      kind: memoryKindSchema.optional(),
      topic: z.string().min(1).max(64).optional(),
      query: z.string().max(160).optional(),
      cursor: z.number().int().nonnegative().optional(),
    })
    .strict(),
  z
    .object({
      operation: z.literal("read"),
      id: z.string().min(1).max(160).optional(),
      ids: z.array(z.string().min(1).max(160)).min(1).max(6).optional(),
    })
    .strict()
    .refine((value) => Boolean(value.id) !== Boolean(value.ids), "Choose id or ids"),
  z.object({ operation: z.literal("sources") }).strict(),
]);

export const MemoryCommandSchema = z.discriminatedUnion("operation", [
  ...MemoryReadCommandSchema.options,
  MemorySaveInput.safeExtend({ operation: z.literal("save") }).transform(completeSave),
  z
    .object({
      operation: z.literal("reconcile"),
      save: z.array(MemorySaveInput.transform(completeSave)).max(8).default([]),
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
        .default([]),
    })
    .strict()
    .refine(
      (value) => value.save.length + value.forget.length > 0,
      "Provide save or forget operations",
    ),
  z
    .object({
      operation: z.literal("forget"),
      id: z.string().min(1).max(160),
      expectedRevision: z.number().int().positive(),
    })
    .strict(),
]);

export const MemoryCandidateParameterSchema = z
  .object({
    key: z.string(),
    kind: z.string().optional(),
    summary: z.string(),
    content: z.string(),
    reason: z.string(),
    cues: z.array(z.string()).optional(),
    topics: z.array(z.string()).optional(),
    appliesWhen: z.string().optional(),
    priority: z.enum(["normal", "critical"]).optional(),
    expiresAt: z.string().optional(),
    expectedRevision: z.number().optional(),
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

export type MemoryCandidate = z.infer<typeof MemoryCandidateSchema>;
export type MemoryCommand = z.infer<typeof MemoryCommandSchema>;

export interface MemoryReference {
  id: string;
  revision: number;
  level: "index" | "full" | "invalidated";
}

export const MemoryReferencesSchema = z
  .array(
    z
      .object({
        id: z.string().min(1),
        revision: z.number().int().positive(),
        level: z.enum(["index", "full", "invalidated"]),
      })
      .strict(),
  )
  .max(5024);

export interface MemoryDelivery {
  text: string;
  references: MemoryReference[];
}

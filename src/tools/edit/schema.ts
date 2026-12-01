import { z } from "zod";

const editHunk = z
  .object({
    oldString: z.string().min(1).describe("Exact text to replace"),
    newString: z.string().describe("Replacement text"),
    replaceAll: z.boolean().optional().describe("Replace every exact occurrence in this hunk"),
  })
  .strict();

export const HashEditItemSchema = z
  .object({
    op: z.enum(["replace", "delete", "insert_after"]).describe("Hashline edit operation"),
    start: z.string().min(1).describe('Start line reference in "LINE:HH" format'),
    end: z
      .string()
      .min(1)
      .optional()
      .describe('Optional inclusive end line reference in "LINE:HH" format'),
    content: z
      .string()
      .optional()
      .describe("Replacement or inserted text for replace and insert_after"),
  })
  .strict()
  .superRefine((item, context) => {
    if ((item.op === "replace" || item.op === "insert_after") && item.content === undefined) {
      context.addIssue({
        code: "custom",
        message: `content is required for ${item.op} hashEdits`,
        path: ["content"],
      });
    }
    if (item.op === "insert_after" && item.end !== undefined) {
      context.addIssue({
        code: "custom",
        message: "insert_after cannot specify end",
        path: ["end"],
      });
    }
  });

export const editSpec = {
  name: "edit",
  description:
    "Replace exact text in one existing file. Read it first and copy source text without displayed line numbers. Pass either one oldString/newString pair or an edits array of non-overlapping replacements against the same original contents. oldString must match once unless replaceAll=true; add surrounding lines to disambiguate. Empty newString deletes the matched text. Preserves line endings and rejects files changed since reading. Use write for a new file.",
  schema: z
    .object({
      path: z.string().min(1).describe("File path, relative to the project or absolute"),
      oldString: z.string().min(1).optional().describe("Exact text to replace"),
      newString: z.string().optional().describe("Replacement text"),
      replaceAll: z.boolean().optional().describe("Replace every exact occurrence"),
      edits: z
        .array(editHunk)
        .min(1)
        .optional()
        .describe("Several non-overlapping replacements applied together"),
      hashEdits: z
        .array(HashEditItemSchema)
        .min(1)
        .optional()
        .describe("Hashline-anchored edits using LINE:HH references"),
      why: z.string().optional().describe("Reason for editing outside the project"),
    })
    .strict()
    .superRefine((args, context) => {
      const hasSingle = args.oldString !== undefined || args.newString !== undefined;
      const hasEdits = args.edits !== undefined;
      const hasHashEdits = args.hashEdits !== undefined;
      const modes = Number(hasSingle) + Number(hasEdits) + Number(hasHashEdits);
      if (modes > 1) {
        context.addIssue({
          code: "custom",
          message: "Pass either oldString/newString, edits, or hashEdits, not more than one",
          path: [hasHashEdits ? "hashEdits" : "edits"],
        });
      } else if (
        modes === 0 ||
        (hasSingle && (args.oldString === undefined || args.newString === undefined))
      ) {
        context.addIssue({
          code: "custom",
          message: "oldString and newString are required when edits or hashEdits is not provided",
          path: ["oldString"],
        });
      }
    }),
};

export type EditArgs = z.infer<typeof editSpec.schema>;
export type EditHunk = z.infer<typeof editHunk>;
export type HashEditItem = z.infer<typeof HashEditItemSchema>;

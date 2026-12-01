import { z } from "zod";

export const readSpec = {
  name: "read",
  description:
    "Read text files, directories, notebooks (.ipynb), PDFs (with pages), or images (PNG/JPEG/WebP/GIF/AVIF) with 1-based line numbers (prefer over bash cat/head/tail/ls/sed). Aligns slices to symbol boundaries, truncates long lines in place, and lists remaining symbols. Read existing files before edit/write/apply_patch.",
  schema: z
    .object({
      focus: z.string().min(1).max(4000).optional().describe("Images only: inspection question"),
      path: z.string().min(1).describe("File or directory path"),
      pages: z
        .string()
        .min(1)
        .max(32)
        .optional()
        .describe('PDF only: page ("3") or range ("1-5", max 25)'),
      offset: z
        .number()
        .int()
        .optional()
        .describe("1-based start line, or negative to read from the end (e.g. -50)"),
      characterOffset: z
        .number()
        .int()
        .nonnegative()
        .optional()
        .describe("Char cursor within a long line"),
      limit: z.number().int().nonnegative().max(10_000).optional().describe("Max lines to read"),
    })
    .strict(),
};

export type ReadArgs = z.infer<typeof readSpec.schema>;

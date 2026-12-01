import { z } from "zod";

export const grepSpec = {
  name: "grep",
  description:
    "Code-aware content search backed by ripgrep (prefer over bash rg/grep). Ranks symbol definitions and source files first, auto-expands compact definitions, falls back to BM25 identifier search on zero regex hits unless literal=true, respects .gitignore, and primes read tracking for edit. Narrow path/glob/type before raising maxResults.",
  schema: z
    .object({
      pattern: z
        .string()
        .min(1)
        .describe("Regex, BM25 identifier query, or exact text if literal=true"),
      literal: z.boolean().optional().describe("Exact substring search without regex/BM25"),
      path: z.string().optional().describe("Directory or file; default project root"),
      glob: z.string().optional().describe("File glob filter, e.g. *.ts"),
      type: z.string().min(1).optional().describe("File type filter, e.g. ts, py, rust"),
      caseSensitive: z.boolean().optional().describe("Case-sensitive match (default true)"),
      multiline: z.boolean().optional().describe("Match across line breaks"),
      context: z
        .number()
        .int()
        .nonnegative()
        .max(20)
        .optional()
        .describe("Context lines around matches"),
      beforeContext: z
        .number()
        .int()
        .nonnegative()
        .max(20)
        .optional()
        .describe("Lines before match (-B)"),
      afterContext: z
        .number()
        .int()
        .nonnegative()
        .max(20)
        .optional()
        .describe("Lines after match (-A)"),
      offset: z.number().int().nonnegative().optional().describe("Skip leading matches/files"),
      hidden: z.boolean().optional().describe("Include hidden files"),
      count: z.boolean().optional().describe("Per-file match counts"),
      filesWithMatches: z.boolean().optional().describe("Paths only (overrides count)"),
      maxResults: z
        .number()
        .int()
        .positive()
        .max(500)
        .optional()
        .describe("Max matches/files (default 200)"),
    })
    .strict(),
};

export type GrepArgs = z.infer<typeof grepSpec.schema>;

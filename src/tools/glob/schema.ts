import { z } from "zod";

export const globSpec = {
  name: "glob",
  description:
    "Find files/dirs via ripgrep (prefer over bash find/ls). mode=entries lists immediate children; mode=files searches recursively, respects .gitignore, skips generated dirs unless includeGenerated=true, and returns nextOffset. Slash-free patterns match at any depth.",
  schema: z
    .object({
      pattern: z.string().min(1).default("*").describe("Glob pattern, e.g. **/*.ts"),
      mode: z
        .enum(["entries", "files"])
        .optional()
        .describe("entries (shallow) or files (recursive)"),
      includeGenerated: z.boolean().optional().describe("Include build/dependency caches"),
      offset: z.number().int().nonnegative().optional().describe("Pagination cursor (nextOffset)"),
      path: z.string().optional().describe("Directory to search; default project root"),
      hidden: z.boolean().optional().describe("Include dotfiles"),
      sort: z
        .enum(["mtime", "path"])
        .optional()
        .describe("Sort: mtime (newest first, default) or path"),
      maxResults: z
        .number()
        .int()
        .positive()
        .max(5000)
        .optional()
        .describe("Max paths (default 500)"),
    })
    .strict(),
};

export type GlobArgs = z.infer<typeof globSpec.schema>;

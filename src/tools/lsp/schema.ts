import { z } from "zod";

export const positionOperations = new Set(["definition", "implementation", "references", "hover"]);

export const lspOperations = [
  "definition",
  "references",
  "hover",
  "documentSymbol",
  "workspaceSymbol",
  "implementation",
  "diagnostics",
] as const;

export const lspSpec = {
  name: "lsp",
  description:
    "Code intelligence via language servers (1-based line/column, or pass symbol to resolve the column automatically): definition, references, hover, documentSymbol, workspaceSymbol, implementation, diagnostics.",
  schema: z
    .object({
      op: z.enum(lspOperations),
      path: z.string().min(1).describe("File path"),
      line: z.number().int().positive().optional().describe("1-based line number"),
      column: z
        .number()
        .int()
        .positive()
        .optional()
        .describe("1-based column (optional when symbol is given)"),
      symbol: z
        .string()
        .trim()
        .min(1)
        .max(160)
        .optional()
        .describe(
          "Symbol name to locate on line (or unique in file); supports name#2 for 2nd occurrence",
        ),
      query: z.string().optional().describe("workspaceSymbol query"),
      includeWarnings: z
        .boolean()
        .optional()
        .describe("diagnostics: include warnings (default true)"),
    })
    .strict()
    .refine(
      (args) =>
        !positionOperations.has(args.op) || args.line !== undefined || args.symbol !== undefined,
      {
        path: ["line"],
        message: "Provide a 1-based line or a symbol for this operation.",
      },
    ),
};

export type LspArgs = z.infer<typeof lspSpec.schema>;

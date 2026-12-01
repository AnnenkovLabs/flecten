import { z } from "zod";

export const batchExecSpec = {
  name: "batch_exec",
  description:
    "Run an async JavaScript/TypeScript snippet in an isolated Bun subprocess with RPC bridges to parent tools (read, grep, glob, edit) and persistent session scratch tools (saveScratchTool, listScratchTools, runScratchTool). Use this to combine multi-file reads, searches, filtering, or edits in a single turn. All inner tool calls enforce full permissions, sandbox rules, read tracking, and hooks.",
  schema: z
    .object({
      code: z
        .string()
        .min(1)
        .max(32_000)
        .describe("Async JS/TS snippet body; may use await, return, and RPC helpers"),
      timeoutMs: z
        .number()
        .int()
        .min(1_000)
        .max(120_000)
        .optional()
        .describe("Execution timeout in milliseconds (1000 to 120000; default 30000)"),
      why: z.string().optional().describe("Reason for running this batch script"),
    })
    .strict(),
};

export type BatchExecArgs = z.infer<typeof batchExecSpec.schema>;

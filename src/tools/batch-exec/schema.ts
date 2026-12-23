import { z } from "zod";

export const batchExecSpec = {
  name: "batch_exec",
  description:
    'Run an async JS/TS Code Mode script in an isolated Bun subprocess to combine multi-file reads, searches, filtering, edits, and verification in one turn. Example: `const hits = await grep("foo", "src"); const docs = await mapLimit(paths, 8, (p) => read(p)); await edit("src/a.ts", "old", "next"); return (await bash("bun test")).output;`. Helpers: read(path|args, offset?, limit?), grep(pattern|args, path?), glob(pattern|args, path?), edit(path|args, oldString?, newString?, replaceAll?), write(path|args, content?), apply_patch(patch|args), lsp(op|args, path?, line?, column?), bash(command|args, timeoutMs?), callTool(name, args), listTools(), mapLimit(items, concurrency, fn), saveScratchTool/listScratchTools/runScratchTool. Use for 3+ coordinated operations or filtering large outputs; prefer direct tools for a single simple call. All inner calls enforce permissions, path locks, sandbox rules, read tracking, and hooks. To run many subagents, call task from the script and use their reports, giving the script and each wait enough time: `const reports = await mapLimit(files, 4, async (file) => (await callTool("task", { agent: "explore", prompt: "List the public functions of " + file, timeoutMs: 280000 })).output); return reports;` with timeoutMs 300000 on batch_exec. A wait that runs out returns the subagent id; wait again with operation "wait".',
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
        .max(300_000)
        .optional()
        .describe("Execution timeout in milliseconds (1000 to 300000; default 30000)"),
      why: z.string().optional().describe("Reason for running this batch script"),
    })
    .strict(),
};

export type BatchExecArgs = z.infer<typeof batchExecSpec.schema>;

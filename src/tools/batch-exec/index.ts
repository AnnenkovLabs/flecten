import { defineTool } from "../types";
import { isValidScratchToolName, runBatchExec } from "./run";
import { type BatchExecArgs, batchExecSpec } from "./schema";

export const batchExecTool = defineTool({
  ...batchExecSpec,
  group: "scripts",
  loading: "large",
  mutating: true,
  timeoutMs: (args) => (args.timeoutMs ?? 30_000) + 10_000,
  provenance: () => ({ source: "shell", ref: "batch_exec" }),
  execute: runBatchExec,
});

export { type BatchExecArgs, batchExecSpec, isValidScratchToolName, runBatchExec };

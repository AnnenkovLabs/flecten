import { runApplyPatch } from "./apply-patch/run";
import { applyPatchSpec } from "./apply-patch/schema";
import { runAsk } from "./ask/run";
import { askSpec } from "./ask/schema";
import { runBashTool } from "./bash/run";
import { bashSpec } from "./bash/schema";
import { batchExecTool } from "./batch-exec";
import { runDone } from "./done/run";
import { doneExecutionSchema, doneSpec } from "./done/schema";
import { runEdit } from "./edit/run";
import { editSpec } from "./edit/schema";
import { runGlob } from "./glob/run";
import { globSpec } from "./glob/schema";
import { runGrep } from "./grep/run";
import { grepSpec } from "./grep/schema";
import { runJobs } from "./jobs/run";
import { jobsSpec } from "./jobs/schema";
import { runLsp } from "./lsp/run";
import { lspSpec } from "./lsp/schema";
import { memoryTool } from "./memory/run";
import { readTool } from "./read/tool";
import { taskTool } from "./task/run";
import { runTerminalTool } from "./terminal/run";
import { terminalSpec } from "./terminal/schema";
import { runTodo } from "./todo/run";
import { todoSpec } from "./todo/schema";
import { defineTool, type Tool } from "./types";
import { runWebFetch, runWebSearch } from "./web/run";
import { webFetchSpec, webSearchSpec } from "./web/schema";
import { runWrite } from "./write/run";
import { writeSpec } from "./write/schema";

export function builtinTools(imageFocus = false): Tool[] {
  const byName = new Map<string, Tool>();
  const resolveTool = (name: string): Tool | undefined => byName.get(name);
  const tools: Tool[] = [
    batchExecTool,
    memoryTool,
    readTool(imageFocus),
    defineTool({
      ...grepSpec,
      provenance: (args) => ({ source: "file", ref: args.path ?? "." }),
      execute: runGrep,
    }),
    defineTool({ ...globSpec, execute: runGlob }),
    defineTool({
      ...lspSpec,
      provenance: (args) => ({ source: "file", ref: args.path }),
      execute: runLsp,
    }),
    defineTool({ ...editSpec, mutating: true, execute: runEdit }),
    defineTool({ ...applyPatchSpec, mutating: true, execute: runApplyPatch }),
    defineTool({ ...writeSpec, mutating: true, execute: runWrite }),
    defineTool({ ...todoSpec, mutating: false, execute: runTodo }),
    taskTool,
    defineTool({ ...askSpec, timeoutMs: () => 24 * 60 * 60_000, execute: runAsk }),
    defineTool({
      ...webFetchSpec,
      provenance: (args) => ({ source: "web", ref: args.url }),
      execute: runWebFetch,
    }),
    defineTool({
      ...webSearchSpec,
      provenance: (args) => ({ source: "web", ref: args.query }),
      execute: runWebSearch,
    }),
    defineTool({
      ...bashSpec,
      mutating: true,
      timeoutMs: (args) =>
        args.op === "wait"
          ? (args.timeoutMs ?? 600_000) + 10_000
          : args.timeoutMs
            ? args.timeoutMs + 10_000
            : 600_000,
      provenance: (args) => ({
        source: "shell",
        ref: args.command ?? `${args.op ?? "run"} ${args.id ?? "default"}`,
      }),
      execute: runBashTool,
    }),
    defineTool({
      ...jobsSpec,
      timeoutMs: (args) => (args.timeoutMs ?? 600_000) + 10_000,
      provenance: (args) => ({ source: "shell", ref: `job ${args.id ?? args.op}` }),
      execute: runJobs,
    }),
    defineTool({
      ...terminalSpec,
      mutating: true,
      timeoutMs: (args) => (args.op === "run" ? (args.timeoutMs ?? 600_000) + 10_000 : 30_000),
      provenance: (args) => ({
        source: "shell",
        ...(args.command ? { ref: args.command } : { ref: `terminal ${args.id ?? "default"}` }),
      }),
      execute: runTerminalTool,
    }),
    {
      ...defineTool({ ...doneSpec, mutating: true, execute: runDone }),
      schema: doneExecutionSchema,
    },
  ];
  for (const tool of tools) byName.set(tool.name, tool);
  return tools;
}

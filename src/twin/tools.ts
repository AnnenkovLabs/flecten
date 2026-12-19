import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { safeMemoryText } from "../core/memory/sources";
import type { ToolCall, ToolResult } from "../core/types";
import type { ToolSchema } from "../providers/types";
import { SandboxPolicy } from "../security/sandbox";
import { runBashTool } from "../tools/bash/run";
import { bashParametersSchema } from "../tools/bash/schema";
import { runGlob } from "../tools/glob/run";
import { globSpec } from "../tools/glob/schema";
import { runGrep } from "../tools/grep/run";
import { grepSpec } from "../tools/grep/schema";
import { runRead } from "../tools/read/run";
import { readSpec } from "../tools/read/schema";
import { defineTool, type Tool } from "../tools/types";
import { ReadTracker } from "../tools/util/read-tracker";
import type { TwinWorkspace } from "./workspace";

export interface TwinToolOptions {
  workspace: TwinWorkspace;
  secrets?: readonly string[];
}

const shellParameters = bashParametersSchema.pick({
  op: true,
  command: true,
  cwd: true,
  timeoutMs: true,
  background: true,
  id: true,
  lines: true,
});

const SHELL_DESCRIPTION =
  "Run a shell command. The project is read-only; write only inside $TWIN_DESK. Set background=true for a command that should keep running or wait for something: you are told when it exits. Manage background jobs with op='list' | 'read' | 'wait' | 'stop' and id.";

/**
 * The same general tools every agent has, confined to Twin's workspace. A shell exists only
 * when the OS can enforce the boundary; without it Twin keeps read, grep and glob.
 */
export function twinTools(workspace: TwinWorkspace): Tool[] {
  const policy = new SandboxPolicy({
    workspaceRoot: workspace.cwd,
    externalPaths: [...workspace.roots, workspace.desk],
    readDenyPrefixes: workspace.sandbox?.readDeniedPaths ?? [],
  });
  const guarded =
    <T extends { path?: string | undefined }>(
      execute: (args: T, context: Parameters<Tool["execute"]>[1]) => Promise<ToolResult>,
    ) =>
    async (args: T, context: Parameters<Tool["execute"]>[1]): Promise<ToolResult> => {
      const check = await policy.checkRead(args.path ?? workspace.cwd);
      if (!check.allowed) return { ok: false, output: "", error: check.reason };
      return execute(args, { ...context, cwd: workspace.cwd });
    };
  const read = defineTool({
    ...readSpec,
    schema: readSpec.schema.omit({ focus: true }),
    provenance: (args) => ({ source: "file", ref: args.path }),
    execute: guarded(runRead),
  });
  const { sandbox } = workspace;
  if (!sandbox)
    return [
      read,
      defineTool({
        ...grepSpec,
        provenance: (args) => ({ source: "file", ref: args.path ?? "." }),
        execute: guarded(runGrep),
      }),
      defineTool({ ...globSpec, execute: guarded(runGlob) }),
    ];
  return [
    defineTool({
      name: "bash",
      description: SHELL_DESCRIPTION,
      schema: shellParameters,
      provenance: () => ({ source: "file", ref: "shell" }),
      execute: async (args, context) => {
        const scratchDir = join(workspace.desk, "tmp");
        await mkdir(scratchDir, { recursive: true, mode: 0o700 });
        // The boundary comes from the workspace alone: no approval or grant can widen it.
        return runBashTool(args, {
          ...context,
          cwd: workspace.cwd,
          env: { ...context.env, ...workspace.env },
          osSandbox: sandbox,
          scratchDir,
        });
      },
    }),
    read,
  ];
}

/** A direct tool runner for one-shot learning requests that have no session around them. */
export function buildTwinToolkit(options: TwinToolOptions | undefined): {
  specs: ToolSchema[];
  run(call: ToolCall, signal: AbortSignal): Promise<ToolResult>;
} {
  if (!options)
    return {
      specs: [],
      async run() {
        return { ok: false, output: "", error: "Twin tools are not enabled for this request" };
      },
    };
  const { workspace, secrets = [] } = options;
  const tools = twinTools(workspace);
  const byName = new Map(tools.map((tool) => [tool.name, tool]));
  const reads = new ReadTracker();
  return {
    specs: tools.map(({ name, description, parameters }) => ({ name, description, parameters })),
    async run(call, signal) {
      const tool = byName.get(call.name);
      if (!tool) return { ok: false, output: "", error: `Unknown tool: ${call.name}` };
      const parsed = tool.schema.safeParse(call.args ?? {});
      if (!parsed.success) return { ok: false, output: "", error: parsed.error.message };
      const result = await tool.execute(parsed.data, {
        sessionId: "twin",
        cwd: workspace.cwd,
        signal,
        logDir: join(workspace.desk, "logs"),
        limits: {
          readLimitLines: 400,
          maxOutputBytes: 32_000,
          maxOutputLines: 600,
          bashTimeoutMs: 60_000,
        },
        reads,
        secrets,
      });
      return { ...result, output: safeMemoryText(result.output, secrets) };
    },
  };
}

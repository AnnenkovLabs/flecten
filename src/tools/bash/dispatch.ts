import type { ToolResult } from "../../core/types";
import { isObject } from "../../util/json";
import { runJobs } from "../jobs/run";
import { runTerminalTool } from "../terminal/run";
import type { ToolContext } from "../types";
import { resolveToolPath } from "../util/paths";
import { startBackgroundBash } from "./background";
import type { BashArgs, BashCommandArgs } from "./schema";

function isJobId(id: string | undefined, context: ToolContext): boolean {
  if (!id) return false;
  if (context.terminals?.getJob(id)) return true;
  return id.startsWith("job-") || id.startsWith("remote-");
}

async function listExecutionSessions(context: ToolContext): Promise<ToolResult> {
  const [jobsRes, termRes] = await Promise.all([
    runJobs({ op: "list" }, context),
    runTerminalTool({ op: "list" }, context),
  ]);
  const sections: string[] = [];
  if (jobsRes.ok && jobsRes.output && jobsRes.output !== "No background jobs.") {
    sections.push(`Background jobs:\n${jobsRes.output}`);
  }
  if (termRes.ok && termRes.output.trim().length > 0) {
    sections.push(`Interactive terminals:\n${termRes.output}`);
  }
  const jobsData = isObject(jobsRes.data) ? jobsRes.data : {};
  const termData = isObject(termRes.data) ? termRes.data : {};
  return {
    ok: jobsRes.ok || termRes.ok,
    output: sections.join("\n\n") || "No active background jobs or terminals.",
    ...(!jobsRes.ok && !termRes.ok ? { error: jobsRes.error ?? termRes.error } : {}),
    data: {
      kind: "bash_sessions",
      jobs: Array.isArray(jobsData.jobs) ? jobsData.jobs : [],
      remoteJobs: Array.isArray(jobsData.remoteJobs) ? jobsData.remoteJobs : [],
      terminals: Array.isArray(termData.terminals) ? termData.terminals : [],
    },
  };
}

/** Routes unified `bash` calls across foreground commands, background jobs, SSH jobs, and PTYs. */
export async function dispatchBashTool(
  args: BashArgs,
  context: ToolContext,
  runForeground: (
    cmdArgs: BashCommandArgs,
    context: ToolContext,
    cwd: string,
  ) => Promise<ToolResult>,
): Promise<ToolResult> {
  const op = args.op ?? "run";

  if (op === "list") return listExecutionSessions(context);

  if (op === "submit") {
    return runJobs(
      {
        op: "submit",
        ...(args.remote ? { remote: args.remote } : {}),
        ...(args.argv ? { argv: args.argv } : {}),
      },
      context,
    );
  }

  if (op === "wait") {
    return runJobs(
      {
        op: "wait",
        ...(args.id ? { id: args.id } : {}),
        ...(args.lines !== undefined ? { lines: args.lines } : {}),
        ...(args.timeoutMs !== undefined ? { timeoutMs: args.timeoutMs } : {}),
      },
      context,
    );
  }

  if (op === "write") {
    return runTerminalTool(
      {
        op: "write",
        ...(args.id ? { id: args.id } : {}),
        ...(args.input !== undefined ? { input: args.input } : {}),
      },
      context,
    );
  }

  if (op === "read" || op === "output" || op === "status") {
    if (op === "status" || op === "output" || isJobId(args.id, context)) {
      return runJobs(
        {
          op: op === "status" ? "status" : "output",
          ...(args.id ? { id: args.id } : {}),
          ...(args.lines !== undefined ? { lines: args.lines } : {}),
          ...(args.offset !== undefined ? { offset: args.offset } : {}),
        },
        context,
      );
    }
    return runTerminalTool({ op: "read", ...(args.id ? { id: args.id } : {}) }, context);
  }

  if (op === "stop" || op === "kill") {
    if (isJobId(args.id, context)) {
      return runJobs(
        {
          op: "stop",
          ...(args.id ? { id: args.id } : {}),
          ...(args.lines !== undefined ? { lines: args.lines } : {}),
        },
        context,
      );
    }
    return runTerminalTool({ op: "kill", ...(args.id ? { id: args.id } : {}) }, context);
  }

  const command = args.command;
  if (!command || command.trim().length === 0) {
    return { ok: false, output: "", error: "command is required for op='run'" };
  }

  if (args.interactive === true) {
    return runTerminalTool(
      {
        op: "run",
        command,
        ...(args.id ? { id: args.id } : {}),
        ...(args.title ? { title: args.title } : {}),
        ...(args.cwd ? { cwd: args.cwd } : {}),
        ...(args.timeoutMs !== undefined ? { timeoutMs: args.timeoutMs } : {}),
      },
      context,
    );
  }

  const cwd = resolveToolPath(context.cwd, args.cwd ?? ".");
  const cmdArgs: BashCommandArgs = { ...args, command };
  if (args.background) return startBackgroundBash(cmdArgs, context, cwd);
  return runForeground(cmdArgs, context, cwd);
}

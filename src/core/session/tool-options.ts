import { join } from "node:path";
import { ReadTracker } from "../../tools/util/read-tracker";
import type { GoalState } from "../goal/state";
import { allowedEnv } from "./failure";
import { compileModelProfile } from "./model-profile";
import type { SessionOptions } from "./options";

export function sessionReadsTracker(limit = 64) {
  const bySession = new Map<string, ReadTracker>();
  return (sessionId: string, explicit?: ReadTracker): ReadTracker => {
    if (explicit) return explicit;
    let reads = bySession.get(sessionId);
    if (!reads) {
      reads = new ReadTracker();
      if (bySession.size >= limit) {
        const oldest = bySession.keys().next().value;
        if (oldest !== undefined) bySession.delete(oldest);
      }
      bySession.set(sessionId, reads);
    }
    return reads;
  };
}

/**
 * Environment of commands: the allowlisted part under a sandbox policy, the whole one
 * otherwise, with the variables of the session on top.
 */
function sessionEnvironment(options: SessionOptions): { env?: Record<string, string> } {
  if (options.sandbox) {
    return { env: { ...allowedEnv(options.sandbox.envAllowlist), ...options.env } };
  }
  if (!options.env) return {};
  const inherited: Record<string, string> = {};
  for (const [name, value] of Object.entries(process.env)) {
    if (value === undefined) continue;
    // Windows may enumerate Path even when process.env.PATH is defined.
    const key = process.platform === "win32" && name.toUpperCase() === "PATH" ? "PATH" : name;
    inherited[key] = value;
  }
  return { env: { ...inherited, ...options.env } };
}

/** Live session configuration shared by built-in and module tool execution. */
export function sessionToolOptions(options: SessionOptions, sessionId: string, goal?: GoalState) {
  return {
    sessionId,
    ...(goal ? { omittedTodos: goal.omittedTodos.bind(goal) } : {}),
    ...(options.watchTerminal ? { watchTerminal: options.watchTerminal } : {}),
    ...(options.taskBudget ? { taskBudget: options.taskBudget } : {}),
    ...(options.approvalSessionId ? { approvalSessionId: options.approvalSessionId } : {}),
    ...(options.permissionActor ? { permissionActor: options.permissionActor } : {}),
    ...(options.permissionIntent ? { permissionIntent: options.permissionIntent } : {}),
    services: options.modules?.services?.(sessionId),
    cwd: options.cwd,
    logDir: options.logDir(sessionId),
    ...(options.childInbox ? { childInbox: options.childInbox } : {}),
    ...(options.readJournal
      ? {
          subagentJournal: options.readJournal.bind(
            options,
            options.approvalSessionId ?? sessionId,
          ),
        }
      : {}),
    scratchDir: join(options.cwd, ".flecten-scratch", sessionId),
    limits: options.limits,
    ...(options.permissions ? { permissions: options.permissions } : {}),
    ...(options.security ? { security: options.security } : {}),
    ...(options.checkpoints ? { checkpoints: options.checkpoints } : {}),
    ...(options.shellCheckpoints ? { shellCheckpoints: options.shellCheckpoints } : {}),
    ...(options.subagentRunnerFactory
      ? { subagentRunnerFactory: options.subagentRunnerFactory }
      : {}),
    ...(options.secrets ? { secrets: options.secrets() } : {}),
    ...(options.osSandbox ? { osSandbox: options.osSandbox } : {}),
    ...(options.sandbox ? { sandbox: options.sandbox } : {}),
    ...sessionEnvironment(options),
    ...(options.webSearch ? { webSearch: options.webSearch } : {}),
    hashline: compileModelProfile(options.model, options.providerId).editFormat === "hashline",
  };
}

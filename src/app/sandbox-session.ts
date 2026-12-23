import type { HarnessConfig } from "../config/schema";
import type { SessionOptions } from "../core/session/options";
import { SandboxManager, sandboxEnvironment } from "../sandbox/manager";
import { PORT_BLOCK } from "../sandbox/ports";
import type { SandboxRecord } from "../sandbox/registry";
import type { SandboxPolicy } from "../security/sandbox";
import type { ShellCheckpointService } from "../store/checkpoints";
import type { OsSandboxContext } from "../tools/types";
import { osSandboxFor, sandboxFor } from "./service-policy";
import { CheckpointStore, shellCheckpointsFor } from "./shell-checkpoints";

/** Everything of a session that is bound to the folder it works in. */
export interface SandboxSession {
  cwd: string;
  checkpoints: CheckpointStore;
  shellCheckpoints: ShellCheckpointService | undefined;
  sandbox: SandboxPolicy | undefined;
  osSandbox: OsSandboxContext | undefined;
  /** What commands started in the sandbox find: its ports and its folders. */
  env: Record<string, string>;
}

/**
 * Binds a session to a sandbox. File checkpoints and shell snapshots are made inside the
 * worktree, so undoing the work of one sandbox never touches another or the checkout.
 */
export function sandboxSession(record: SandboxRecord, config: HarnessConfig): SandboxSession {
  const checkpoints = new CheckpointStore({ cwd: record.path });
  const os = osSandboxFor(config, record.path);
  return {
    cwd: record.path,
    checkpoints,
    shellCheckpoints: shellCheckpointsFor(record.path, config, checkpoints),
    sandbox: sandboxFor(config, record.path),
    // git inside the worktree writes its index and objects to the shared git directory.
    osSandbox: os
      ? { ...os, writablePaths: [...(os.writablePaths ?? []), record.commonDir] }
      : undefined,
    env: sandboxEnvironment(record),
  };
}

/** Prompt section that tells a model it works in a sandbox, and which ports are its own. */
export function sandboxSection(record: SandboxRecord): string {
  return [
    "# Sandbox",
    "",
    `You work in an isolated git worktree of the project: \`${record.path}\`, branch \`${record.branch}\`, cut from commit ${record.base.slice(0, 12)}. Uncommitted changes of the main checkout are not here. Use paths relative to the working directory.`,
    `Ports ${record.port}-${record.port + PORT_BLOCK - 1} are reserved for you: start a dev server on ${record.port}.`,
    record.owner.kind === "chat"
      ? "The branch belongs to this chat. Commit your work here, and push it and open its pull request when the user wants it on GitHub. The main checkout and its branches are the user's."
      : "Your work stays on this branch: the agent that started you brings it in.",
  ].join("\n");
}

type ChatScope = SandboxSession & Pick<SessionOptions, "security">;

/** Bound sessions of open chats; a settings change that matters builds a new one. */
const scopes = new Map<string, { project: string; key: string; scope: ChatScope }>();

/** On Windows an indexing Git process holds the worktree open until it exits. */
export async function settleChatSandbox(project: string, id: string): Promise<void> {
  for (const entry of scopes.values()) {
    if (entry.project === project && entry.scope.env.FLECTEN_SANDBOX === id)
      await entry.scope.shellCheckpoints?.ready();
  }
}

/**
 * Options of a chat that works in a sandbox: both of its roles read, write and run commands
 * in the worktree. Undefined for a chat without one, or when the worktree is gone.
 */
export async function chatSandboxScope(
  options: Pick<SessionOptions, "cwd" | "sessionId">,
  config: HarnessConfig,
): Promise<ChatScope | undefined> {
  if (!options.sessionId) return undefined;
  const record = await new SandboxManager({ project: options.cwd }).forSession(options.sessionId);
  if (!record) {
    scopes.delete(options.sessionId);
    return undefined;
  }
  const key = JSON.stringify([record.id, config.sandbox, config.checkpoints, config.permissions]);
  const known = scopes.get(options.sessionId);
  if (known?.key === key) return known.scope;
  const session = sandboxSession(record, config);
  await session.checkpoints.init().catch(() => undefined);
  const { sandbox, osSandbox } = session;
  const scope: ChatScope = { ...session, security: () => ({ sandbox, osSandbox }) };
  scopes.set(options.sessionId, { project: options.cwd, key, scope });
  return scope;
}

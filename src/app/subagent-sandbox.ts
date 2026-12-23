import type { HarnessConfig } from "../config/schema";
import type { SessionOptions } from "../core/session/options";
import type {
  SubagentChildRequest,
  SubagentChildResult,
  SubagentSpec,
} from "../core/subagents/types";
import { SandboxManager } from "../sandbox/manager";
import { isObject } from "../util/json";
import { type SandboxSession, sandboxSection, sandboxSession } from "./sandbox-session";

const WRITING_TOOLS = new Set([
  "write",
  "edit",
  "apply_patch",
  "notebook_edit",
  "bash",
  "terminal",
]);

/** The sandbox of one subagent run. */
export interface SubagentIsolation extends SandboxSession {
  /** Prompt section that tells the child where it works. */
  section: string;
  /** Ends the sandbox: an unchanged one disappears, otherwise the answer says where the work is. */
  finish(): Promise<string | undefined>;
}

/** The folder a child session works in, when it is not the folder of the project. */
export type ChildFolder = Pick<
  SessionOptions,
  "cwd" | "checkpoints" | "shellCheckpoints" | "sandbox" | "osSandbox" | "env"
>;

/** A child of a session that works in a sandbox works there too, inside the same boundary. */
export function inheritedFolder(
  request: Pick<SubagentChildRequest, "parentFolder">,
  project: string,
): ChildFolder | undefined {
  const parent = request.parentFolder;
  if (!parent || parent.cwd === project) return undefined;
  const security = parent.security?.();
  return {
    cwd: parent.cwd,
    ...(parent.checkpoints ? { checkpoints: parent.checkpoints } : {}),
    shellCheckpoints: parent.shellCheckpoints,
    sandbox: security?.sandbox,
    osSandbox: security?.osSandbox,
    env: parent.env,
  };
}

/**
 * A subagent works in its own worktree when its definition says `isolation: worktree`, or
 * when the project isolates every subagent that can write.
 */
export function wantsIsolation(
  spec: Pick<SubagentSpec, "isolation" | "allowedTools">,
  config: HarnessConfig,
): boolean {
  if (spec.isolation === "worktree") return true;
  return (
    config.sandboxes?.subagents === true &&
    spec.allowedTools.some((tool) => WRITING_TOOLS.has(tool))
  );
}

/** Cuts a sandbox for a subagent from the commit its parent's folder is on. */
export async function isolateSubagent(
  runtime: { cwd: string; config: HarnessConfig; trusted: boolean },
  spec: Pick<SubagentSpec, "id" | "name">,
): Promise<SubagentIsolation> {
  const { config } = runtime;
  const manager = new SandboxManager({
    project: runtime.cwd,
    root: config.sandboxes?.root,
    trusted: () => runtime.trusted,
  });
  const sandbox = await manager.create({ owner: { kind: "subagent", label: spec.name } });
  const session = sandboxSession(sandbox, config);
  await session.checkpoints.init().catch(() => undefined);
  return {
    ...session,
    section: `${sandboxSection(sandbox)}\nWhen you finish, everything you changed is committed on the branch for you.`,
    async finish() {
      // Indexing for shell snapshots runs git inside the worktree; it ends before removal.
      await session.shellCheckpoints?.ready().catch(() => undefined);
      const outcome = await manager.finish(
        sandbox.id,
        `flecten(${spec.id}): sandbox ${sandbox.id}`,
      );
      if (!outcome.kept) return undefined;
      const { status } = outcome;
      return [
        `Sandbox ${sandbox.id}: ${status.files} file(s) changed (+${status.insertions} -${status.deletions}), ${status.commits} commit(s) on branch ${sandbox.branch}, worktree ${sandbox.path}.`,
        `The main checkout is untouched. Bring the work in with \`git merge --squash ${sandbox.branch}\` or a cherry-pick, and check the result there.`,
      ].join(" ");
    },
  };
}

/** Adds where the sandboxed work is to the report of the child, keeping the report valid JSON. */
export function noteSandbox(
  result: SubagentChildResult,
  note: string | undefined,
): SubagentChildResult {
  if (note === undefined) return result;
  try {
    const parsed: unknown = JSON.parse(result.text);
    if (isObject(parsed) && typeof parsed.summary === "string") {
      return {
        ...result,
        text: JSON.stringify({ ...parsed, summary: `${parsed.summary}\n\n${note}` }),
      };
    }
  } catch {
    // A child that failed has no report to extend.
  }
  return { ...result, text: result.text.length > 0 ? `${result.text}\n\n${note}` : note };
}

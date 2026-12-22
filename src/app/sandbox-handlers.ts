import { productEnv } from "../../shared/environment.cjs";
import { loadConfig } from "../config/load";
import { SandboxManager } from "../sandbox/manager";
import { sandboxPatch } from "../sandbox/worktree";
import { settleChatSandbox } from "./sandbox-session";
import { flag, required } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service";

export const SANDBOX_COMMANDS = [
  "sandboxes.apply",
  "sandboxes.create",
  "sandboxes.list",
  "sandboxes.remove",
] as const;
export type SandboxCommandType = (typeof SANDBOX_COMMANDS)[number];

const LABEL_LIMIT = 200;

/**
 * Sandboxes of the project for clients: a new chat that works in its own worktree, what
 * exists, bringing the work of one into the checkout, and removing one.
 */
export function sandboxHandlers(app: AppService): Record<SandboxCommandType, Handler> {
  const sandboxes = () => new SandboxManager({ project: app.info().cwd });
  return {
    "sandboxes.create": async (input) => {
      const info = app.info();
      const config = await loadConfig(info.cwd, productEnv("CONFIG"));
      const manager = new SandboxManager({
        project: info.cwd,
        root: config.sandboxes?.root,
        trusted: () => info.trustAccepted,
      });
      // The chat does not exist yet: its first `run` with this id starts it in the sandbox.
      const sessionId = `s_${crypto.randomUUID()}`;
      const label = typeof input.label === "string" ? input.label.slice(0, LABEL_LIMIT) : "";
      const sandbox = await manager.create({
        owner: { kind: "chat", label, sessionId },
        ...(typeof input.base === "string" && input.base.length > 0 ? { base: input.base } : {}),
      });
      return { sandbox, sessionId };
    },
    "sandboxes.list": async () => {
      const manager = sandboxes();
      await manager.reconcile();
      return { sandboxes: await manager.list() };
    },
    "sandboxes.apply": async (input) => {
      const manager = sandboxes();
      const id = required(input, "id");
      const apply = await manager.apply(id);
      if (apply.applied && input.includePatch === true) {
        const tree = (await manager.list()).find((s) => s.id === id);
        if (tree) return { apply: { ...apply, repo: tree.repo, patch: await sandboxPatch(tree) } };
      }
      return { apply };
    },
    "sandboxes.remove": async (input) => {
      const id = required(input, "id");
      const project = app.info().cwd;
      await settleChatSandbox(project, id);
      await new SandboxManager({ project }).remove(id, { force: flag(input, "force") });
      return { removed: true };
    },
  };
}

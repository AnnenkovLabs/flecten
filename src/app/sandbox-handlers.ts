import { productEnv } from "../../shared/environment.cjs";
import { loadConfig } from "../config/load";
import { SandboxManager } from "../sandbox/manager";
import { PORT_BLOCK } from "../sandbox/ports";
import type { SandboxRecord } from "../sandbox/registry";
import { describeWork, sandboxPatch } from "../sandbox/worktree";
import { assertNothingRuns, moveChat } from "./sandbox-move";
import { settleChatSandbox } from "./sandbox-session";
import { flag, required } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service";

export const SANDBOX_COMMANDS = [
  "sandboxes.apply",
  "sandboxes.create",
  "sandboxes.enter",
  "sandboxes.leave",
  "sandboxes.list",
  "sandboxes.remove",
] as const;
export type SandboxCommandType = (typeof SANDBOX_COMMANDS)[number];

const LABEL_LIMIT = 200;

function movedNotice(record: SandboxRecord): string {
  return `You now work in ${record.path}, an isolated git worktree on branch ${record.branch}. Uncommitted changes of the project folder are not here. Ports ${record.port}-${record.port + PORT_BLOCK - 1} are reserved for you. Paths are relative to this folder. Continue the task.`;
}

/** An agent removes or applies only what nobody else is working in. */
async function assertFree(
  app: AppService,
  manager: SandboxManager,
  id: string,
  by: string,
): Promise<SandboxRecord | undefined> {
  const record = (await manager.list()).find((item) => item.id === id);
  const holder = record?.owner.sessionId;
  if (record?.owner.kind === "subagent" && record.state === "active")
    throw new Error(`A subagent still works in ${id}.`);
  if (holder && holder !== by && app.session.busy(holder))
    throw new Error(`The chat that works in ${id} is running. Wait until it stops.`);
  return record;
}

/** Refuses to drop work that exists nowhere else, and names it. */
async function assertNothingLost(manager: SandboxManager, record: SandboxRecord): Promise<void> {
  if (await manager.removable(record.id)) return;
  throw new Error(
    `${record.path} holds work that is nowhere else, so it was not removed. Bring it over with worktree_apply, keep it, or set discardChanges to delete it for good.\n${await describeWork(record)}`,
  );
}

/**
 * Sandboxes of the project for clients: a new chat that works in its own worktree, what
 * exists, bringing the work of one into the checkout, and removing one.
 */
export function sandboxHandlers(app: AppService): Record<SandboxCommandType, Handler> {
  const sandboxes = () => new SandboxManager({ project: app.info().cwd });
  const configured = async () => {
    const info = app.info();
    const config = await loadConfig(info.cwd, productEnv("CONFIG"));
    return new SandboxManager({
      project: info.cwd,
      root: config.sandboxes?.root,
      trusted: () => info.trustAccepted,
    });
  };
  return {
    "sandboxes.create": async (input) => {
      const manager = await configured();
      // The chat does not exist yet: its first `run` with this id starts it in the sandbox.
      const sessionId = `s_${crypto.randomUUID()}`;
      const label = typeof input.label === "string" ? input.label.slice(0, LABEL_LIMIT) : "";
      const sandbox = await manager.create({
        owner: { kind: "chat", label, sessionId },
        ...(typeof input.base === "string" && input.base.length > 0 ? { base: input.base } : {}),
      });
      return { sandbox, sessionId };
    },
    "sandboxes.enter": async (input) => {
      const sessionId = required(input, "sessionId");
      if (app.lines?.bySession(sessionId))
        throw new Error("A Lines chat stays in the project folder.");
      assertNothingRuns(app, sessionId);
      const manager = await configured();
      const path = typeof input.path === "string" ? input.path : undefined;
      const label = typeof input.name === "string" ? input.name.slice(0, LABEL_LIMIT) : "";
      const owner = { kind: "chat" as const, label, sessionId };
      const previous = await manager.release(sessionId);
      let sandbox: SandboxRecord;
      try {
        sandbox = path ? await manager.adopt({ owner, path }) : await manager.create({ owner });
      } catch (error) {
        // `release` dropped the chat from the owner it gave back.
        if (previous)
          await manager.adopt({ owner: { ...previous.owner, sessionId }, path: previous.path });
        throw error;
      }
      const when = await moveChat(app, sessionId, async () => ({
        notice: movedNotice(sandbox),
        cwd: sandbox.path,
      }));
      return { sandbox, when, ...(previous ? { previous: previous.path } : {}) };
    },
    "sandboxes.leave": async (input) => {
      const sessionId = required(input, "sessionId");
      const remove = input.action === "remove";
      const force = flag(input, "discardChanges");
      assertNothingRuns(app, sessionId);
      const manager = await configured();
      const sandbox = await manager.forSession(sessionId);
      if (!sandbox) throw new Error("This chat already works in the project folder.");
      if (remove && sandbox.external)
        throw new Error(`${sandbox.path} is your own worktree: leave it with action keep.`);
      if (remove && !force) await assertNothingLost(manager, sandbox);
      await manager.release(sessionId);
      const project = app.info().cwd;
      const when = await moveChat(app, sessionId, async () => {
        if (remove) {
          await settleChatSandbox(project, sandbox.id);
          await manager.remove(sandbox.id, { force });
        }
        return {
          notice: `You now work in the project folder ${project} again${remove ? ", and the worktree is removed" : `; the worktree stays at ${sandbox.path} on branch ${sandbox.branch}`}. Paths are relative to this folder. Continue the task.`,
          cwd: project,
        };
      });
      return { sandbox, when, removed: remove };
    },
    "sandboxes.list": async () => {
      const manager = sandboxes();
      await manager.reconcile();
      return { sandboxes: await manager.list() };
    },
    "sandboxes.apply": async (input) => {
      const manager = sandboxes();
      const id = required(input, "id");
      if (typeof input.by === "string") await assertFree(app, manager, id, input.by);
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
      const manager = new SandboxManager({ project });
      const force = flag(input, "force");
      if (typeof input.by === "string") {
        const record = await assertFree(app, manager, id, input.by);
        if (record?.owner.sessionId === input.by)
          throw new Error("This chat works in it: use worktree_leave.");
        if (record && !force) await assertNothingLost(manager, record);
      }
      await settleChatSandbox(project, id);
      await manager.remove(id, { force });
      return { removed: true };
    },
  };
}

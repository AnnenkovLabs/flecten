import origin from "../../../prompts/chats/origin.md" with { type: "text" };
import type { ChatsArgs, LedAccess } from "../../../shared/chats";
import { findRepo, head } from "../../move/folder-state";
import { reasoningLevels } from "../../providers/thinking";
import { SandboxManager } from "../../sandbox/manager";
import { type sessionModels, validateModelChoice } from "../session-models";
import { TaskLimitError } from "../session-pool";
import type { SessionStorage } from "../session-storage";
import type { LedCaps } from "./cap";
import type { ChatLinks } from "./links";
import { parseAddress, sandboxOf } from "./report";
import { startRun } from "./started";
import type { WatchDeps } from "./watch";

export interface ChatDeps extends WatchDeps {
  pool: WatchDeps["pool"] & Pick<import("../session-pool").SessionPool, "flush" | "close">;
  logs: Pick<SessionStorage, "read" | "list" | "delete" | "close">;
  models: Pick<ReturnType<typeof sessionModels>, "select" | "direct">;
  trusted(): boolean;
  smallTasks: Pick<import("../small-tasks").SmallTasksRuntime, "renameSession">;
  git?: { changed(cwd: string): void } | undefined;
  caps: LedCaps;
}

/** A chat whose leader lives on another computer. */
export interface Away {
  id: string;
  access: LedAccess;
  computer: string;
}

/** What the leading chat's words come with: who wrote them. */
export function originContext(leader: string, title: string) {
  return { kind: "task" as const, source: leader, label: title.slice(0, 512), text: origin.trim() };
}

export async function startChat(
  deps: ChatDeps,
  links: ChatLinks,
  leader: { id: string; title: string },
  args: ChatsArgs & { title: string; brief: string; model: string },
  signal: AbortSignal,
  away?: Away,
) {
  const config = deps.config();
  const address = parseAddress(config, args.model);
  if (!address) throw new Error(`model needs the form provider/model: ${args.model}`);
  const choice = { ...address, ...(args.reasoning ? { reasoning: args.reasoning } : {}) };
  validateModelChoice(config, choice);
  const levels = reasoningLevels(config.providers[address.provider]?.models[address.model]);
  if (args.reasoning && !levels.includes(args.reasoning))
    throw new Error(
      `reasoning ${args.reasoning} is not supported by ${args.model}. Valid levels: ${levels.join(", ") || "none"}.`,
    );
  const id = away?.id ?? `s_${crypto.randomUUID()}`;
  const own = await sandboxOf(deps.cwd, leader.id);
  const manager = new SandboxManager({
    project: deps.cwd,
    root: config.sandboxes?.root,
    trusted: deps.trusted,
  });
  // A sandboxed leader never writes into the user's checkout, and neither may its chats.
  // A chat from elsewhere always has its own copy: the one its code landed in, or a new one.
  const landed = away ? await sandboxOf(deps.cwd, id) : undefined;
  const copy = away && !landed ? await committed(deps.cwd, signal) : Boolean(args.sandbox || own);
  const sandbox =
    landed ??
    (copy
      ? await manager.create({
          owner: { kind: "chat", label: args.title, sessionId: id },
          ...(own ? { base: own.branch } : {}),
        })
      : undefined);
  try {
    deps.pool.publish(await deps.models.select(id, choice));
    deps.models.direct(id);
    await links.put({
      chat: id,
      leader: leader.id,
      title: args.title,
      model: args.model,
      ...(sandbox ? { sandboxId: sandbox.id } : {}),
      started: true,
      state: "working",
      delivered: false,
      questionIds: [],
      ...(away ? { away: { computer: away.computer }, access: away.access } : {}),
    });
    if (away) deps.caps.set(id, away.access);
    signal.throwIfAborted();
    await startRun(deps.pool, {
      type: "run",
      sessionId: id,
      prompt: args.brief,
      actor: "agent",
      orchestrator: leader.id,
      startedBy: { chat: leader.id, model: args.model },
      contexts: [originContext(leader.id, leader.title)],
    });
  } catch (error) {
    await links.forget(id);
    await deps.pool.close(id);
    await deps.logs.close(id);
    await deps.logs.delete(id).catch(() => undefined);
    if (sandbox) await manager.remove(sandbox.id, { force: true });
    if (error instanceof TaskLimitError)
      throw new Error(`${error.message} The chat can be started when another one finishes.`);
    throw error;
  }
  // The log must hold the start before the title can be attached to it.
  await deps.pool.flush(id);
  await deps.smallTasks.renameSession(id, args.title);
  return { id, sandbox, fromLeader: own };
}

/** Whether a sandbox can be cut from the folder: it is a repository with a commit. */
async function committed(cwd: string, signal: AbortSignal) {
  const repo = await findRepo(cwd, signal);
  return Boolean(repo && (await head(repo)));
}

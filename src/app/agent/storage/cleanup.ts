import { lstat, rm } from "node:fs/promises";
import { basename, join } from "node:path";
import type { SandboxView } from "../../../sandbox/manager";
import { SandboxManager } from "../../../sandbox/manager";
import { CheckpointStore } from "../../../store/checkpoints";
import { resolveStateRoot } from "../../../store/paths";
import type { ToolContext } from "../../../tools/types";
import { redact } from "../../../util/redact";
import { expiredTrash } from "../../session-history";
import { callingChat } from "../chat/history";
import type { AgentHost } from "../host";
import { add, bytes, entries, measure, none } from "./measure";

export const CLEANUP = ["trash", "checkpoints", "finished_sandboxes", "logs", "caches"] as const;
export type Cleanup = (typeof CLEANUP)[number];

const DAY_MS = 86_400_000;

export interface Plan {
  /** What goes and how much, named in the approval. */
  detail: string;
  lost: string;
  count: number;
  remove(context: ToolContext): Promise<string>;
}

interface Scope {
  host: AgentHost;
  project: string;
  olderThanDays: number;
  context: ToolContext;
  deadline: number;
}

export async function sandboxes(host: AgentHost): Promise<SandboxView[]> {
  return ((await host.command("sandboxes.list")) as { sandboxes: SandboxView[] }).sandboxes;
}

/** Old files under `folders`, listed now so that nothing newer is removed later. */
async function oldFiles(scope: Scope, folders: string[]) {
  const cutoff = Date.now() - scope.olderThanDays * DAY_MS;
  const files: string[] = [];
  const size = none();
  const pending = [...folders];
  for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
    scope.context.signal.throwIfAborted();
    if (Date.now() > scope.deadline) break;
    const info = await lstat(next).catch(() => undefined);
    if (info?.isDirectory()) {
      const parent = next;
      for (const name of await entries(parent)) pending.push(join(parent, name));
    } else if (info?.isFile() && info.mtimeMs <= cutoff) {
      files.push(next);
      add(size, { bytes: info.size, files: 1, partial: false });
    }
  }
  return { files, size };
}

async function filesPlan(scope: Scope, folders: string[], what: string, lost: string) {
  const { files, size } = await oldFiles(scope, folders);
  return {
    detail: `${files.length} ${what} (${bytes(size.bytes)})`,
    lost,
    count: files.length,
    async remove(context: ToolContext) {
      for (const file of files) {
        context.signal.throwIfAborted();
        await rm(file, { force: true });
      }
      return `Removed ${files.length} ${what}, ${bytes(size.bytes)}.`;
    },
  } satisfies Plan;
}

async function trashPlan(scope: Scope): Promise<Plan> {
  const root = join(resolveStateRoot(scope.project), "trash");
  const folders = await expiredTrash(root, Date.now() - scope.olderThanDays * DAY_MS + 1);
  const size = none();
  for (const folder of folders)
    add(size, await measure(folder, scope.context.signal, scope.deadline));
  const what = `deleted chats in the trash (${bytes(size.bytes)}${size.partial ? " or more" : ""})`;
  return {
    detail: `${folders.length} ${what}: ${folders.map((path) => basename(path)).join(", ")}`,
    lost: "Those chats cannot be restored.",
    count: folders.length,
    async remove(context) {
      for (const folder of folders) {
        context.signal.throwIfAborted();
        await rm(folder, { recursive: true, force: true });
      }
      return `Removed ${folders.length} ${what}.`;
    },
  };
}

async function checkpointPlan(scope: Scope): Promise<Plan> {
  const cutoff = Date.now() - scope.olderThanDays * DAY_MS;
  const store = scope.context.checkpoints ?? new CheckpointStore({ cwd: scope.project });
  const old = (await store.list()).filter((entry) => Date.parse(entry.createdAt) <= cutoff);
  return {
    detail: `${old.length} file checkpoints and the file copies only they use`,
    lost: "Files can no longer be restored to those points.",
    count: old.length,
    async remove(context) {
      const result = await store.prune({
        maxAgeMs: Date.now() - cutoff,
        signal: context.signal,
      });
      return `Removed ${result.removed.length} checkpoints and freed ${bytes(result.bytesFreed)}.`;
    },
  };
}

async function sandboxPlan(scope: Scope): Promise<Plan> {
  const cutoff = Date.now() - scope.olderThanDays * DAY_MS;
  const manager = new SandboxManager({ project: scope.project });
  const gone: SandboxView[] = [];
  let holding = 0;
  const size = none();
  for (const box of await sandboxes(scope.host)) {
    if (box.state !== "finished" || box.createdAt > cutoff) continue;
    if (!(await manager.removable(box.id))) {
      holding += 1;
      continue;
    }
    gone.push(box);
    add(size, await measure(box.path, scope.context.signal, scope.deadline));
  }
  const kept = holding ? ` ${holding} more hold work that exists nowhere else and stay.` : "";
  return {
    detail: `${gone.length} finished sandboxes (${bytes(size.bytes)}${size.partial ? " or more" : ""})${gone.length ? `: ${gone.map((box) => `${box.id} on ${box.branch}`).join(", ")}` : ""}.${kept}`,
    lost: "Their folders, including files Git ignores there, are deleted.",
    count: gone.length,
    async remove(context) {
      const lines: string[] = [];
      for (const box of gone) {
        context.signal.throwIfAborted();
        try {
          // Without force: the manager refuses again if work appeared meanwhile.
          await scope.host.command("sandboxes.remove", { id: box.id });
          lines.push(`Removed sandbox ${box.id}.`);
        } catch (error) {
          lines.push(
            `Kept sandbox ${box.id}: ${redact(error instanceof Error ? error.message : String(error))}`,
          );
        }
      }
      return lines.join("\n");
    },
  };
}

export async function plan(what: Cleanup, scope: Scope): Promise<Plan> {
  const state = resolveStateRoot(scope.project);
  if (what === "trash") return trashPlan(scope);
  if (what === "checkpoints") return checkpointPlan(scope);
  if (what === "finished_sandboxes") return sandboxPlan(scope);
  if (what === "caches")
    return filesPlan(
      scope,
      [join(state, "cache")],
      "cache files",
      "They are downloaded again when needed.",
    );
  const current = callingChat(scope.context);
  const sessions = join(state, "sessions");
  const folders = (await entries(sessions))
    .filter((id) => id !== current && id !== `${current}_worker`)
    .map((id) => join(sessions, id, "logs"));
  return filesPlan(
    scope,
    folders,
    "saved tool output logs",
    "Full tool output can no longer be opened; the chats themselves stay.",
  );
}

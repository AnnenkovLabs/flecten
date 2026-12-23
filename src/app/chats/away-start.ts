import { rm } from "node:fs/promises";
import { hostname } from "node:os";
import { z } from "zod";
import { type ChatsArgs, type Code, LedAccessSchema } from "../../../shared/chats";
import type { LedEntry } from "../../computers/led-wire";
import { PermissionsConfigSchema, SandboxConfigSchema } from "../../config/schema";
import type { ToolResult } from "../../core/types";
import { commitsOf, keepCommit, packCode } from "../../move/code";
import { findRepo } from "../../move/folder-state";
import { awayDone, fail, findComputer, folderThere, listComputers } from "./away-computers";
import { askDaemon, LONG_MS, newPackageId, packageDir, relay } from "./daemon";
import { sandboxOf } from "./report";
import type { ChatDeps } from "./start";

const Known = z.object({ known: z.array(z.string()).max(200) });
const Made = z.object({ cwd: z.string().min(1) });
export const LedReplySchema = z.object({
  result: z.object({ ok: z.boolean(), output: z.string() }),
});

/** Access of the leading chat: a chat it leads elsewhere gets no more than this. */
function accessOf(deps: ChatDeps) {
  const config = deps.config();
  return LedAccessSchema.parse({
    permissions: config.permissions ?? PermissionsConfigSchema.parse({}),
    sandbox: config.sandbox ?? SandboxConfigSchema.parse({}),
  });
}

type StartArgs = ChatsArgs & { computer: string; title: string; brief: string; model: string };

/** Starts a chat on another computer on the code as it is here, uncommitted work included. */
export async function startAway(
  deps: ChatDeps,
  leader: { id: string; title: string },
  args: StartArgs,
  signal: AbortSignal,
): Promise<ToolResult> {
  const { computers, repository } = await listComputers(deps.cwd, signal);
  const computer = findComputer(computers, args.computer);
  const { id: at, name } = computer;
  if (!computer.online) return fail(`${name} is offline. Nothing was started.`);
  if (!computer.able) return fail(`Flecten on ${name} is too old to lead chats there.`);
  if (computer.models && !computer.models.includes(args.model)) {
    const model = args.model.slice(args.model.indexOf("/") + 1);
    const same = computer.models.filter((address) => address.endsWith(`/${model}`));
    const fitting = (same.length ? same : computer.models).slice(0, 30);
    return fail(
      `${args.model} is not connected on ${name}. Connected there: ${fitting.join(", ") || "nothing"}.`,
    );
  }
  const folder = (await sandboxOf(deps.cwd, leader.id))?.path ?? deps.cwd;
  // Only a project has `git`: a chat without one never carries a folder.
  const git = deps.git !== undefined && (await findRepo(folder, signal)) !== undefined;
  const id = newPackageId();
  let target = folderThere(computer, repository);
  if (args.folder) {
    target = computer.projects.find((project) => project.path === args.folder);
    if (!target)
      return fail(
        `${args.folder} is not a folder of ${name}. Its folders: ${computer.projects.map((project) => project.path).join(", ") || "none"}.`,
      );
  } else if (!target && !git)
    return fail(
      "This folder is not a Git repository, so its code cannot travel. Run git init and commit here, or give folder: a folder of that computer to work in.",
    );
  const own =
    !args.folder ||
    args.folder === computer.made ||
    (repository !== null && target?.repository === repository);
  signal.throwIfAborted();
  let made: string | undefined;
  if (!target) {
    const request = { op: "folder" as const, computer: at, id, leaderCwd: deps.cwd };
    // Not the signal of the run: a folder made there must be known here to be removed again.
    // shortcut: a connection lost between making and answering leaves an empty folder there.
    const { cwd } = Made.parse(await askDaemon(request));
    target = { path: cwd, repository: null, trusted: true };
    made = id;
  }
  if (!target.trusted)
    return fail(
      `${target.path} is not trusted on ${name}. Trust it there: open this folder of ${name} in Flecten and accept the trust prompt, then start again.`,
    );
  const carried = git && own;
  const chat = `s_${crypto.randomUUID()}`;
  const entry: LedEntry = {
    computer: at,
    computerName: name,
    cwd: target.path,
    chat,
    title: args.title,
    model: args.model,
    leader: leader.id,
    leaderCwd: deps.cwd,
    projectless: deps.git === undefined,
    base: null,
    state: "working",
    ...(made ? { made } : {}),
  };
  try {
    // Known to the daemon before anything goes there: one drop then takes all of it back.
    await askDaemon({ op: "record", entry });
    signal.throwIfAborted();
    let code: Code | undefined;
    if (carried) {
      const query = { type: "chat.move.known" as const, commits: await commitsOf(folder, signal) };
      const { known } = Known.parse(await relay(at, target.path, query, signal));
      code = await packCode({ folder, dir: packageDir(id), id, known, signal });
      entry.base = code.work;
      await askDaemon({ op: "record", entry });
      await keepCommit(folder, chat, code.work, signal);
      const send = { op: "transfer" as const, computer: at, id, file: code.file };
      await askDaemon({ ...send, direction: "send" }, signal, LONG_MS);
      const land = { type: "code.land" as const, code, chat, title: args.title };
      await relay(at, target.path, land, signal);
    }
    const { title, brief, model, reasoning } = args;
    const command = {
      type: "chats.led" as const,
      leader: { ...leader, computer: hostname().slice(0, 80) || "Computer" },
      args: { operation: "start", title, brief, model, ...(reasoning ? { reasoning } : {}) },
      access: accessOf(deps),
      chat,
    };
    const { result } = LedReplySchema.parse(await relay(at, target.path, command, signal));
    if (!result.ok) throw new Error(result.output);
    signal.throwIfAborted();
    const travelled = carried
      ? "The code is there as it is here, uncommitted work included, ignored files left out."
      : "None of your files went there: it works on what that folder holds.";
    return awayDone(
      `${result.output} It runs on ${name} in ${target.path}. ${travelled} Flecten wakes you when it finishes or asks.`,
      { id: chat, title: args.title, model: args.model, cwd: target.path },
      { id: at, name },
    );
  } catch (error) {
    // Nothing of a start that did not finish stays there; a computer that is away hears it later.
    await askDaemon({ op: "end", chats: [chat], drop: true }).catch(() => undefined);
    throw error;
  } finally {
    if (carried) {
      await askDaemon({ op: "clean", computer: at, id }).catch(() => undefined);
      await rm(packageDir(id), { recursive: true, force: true });
    }
  }
}

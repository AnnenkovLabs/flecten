import { rm } from "node:fs/promises";
import type { ChatsArgs, Code, LedCommand, LedNews } from "../../../shared/chats";
import type { ToolResult } from "../../core/types";
import { landCode, packCode, unlandCode } from "../../move/code";
import { serialized } from "../../sandbox/git";
import { SandboxManager } from "../../sandbox/manager";
import { packageDir } from "./daemon";
import type { ChatLinks } from "./links";
import { sandboxOf, wakeMessage } from "./report";
import { type ChatDeps, startChat } from "./start";
import { startRun } from "./started";
import type { ChatWatch } from "./watch";

const fail = (output: string): ToolResult => ({ ok: false, output });

/**
 * The chats of this folder that are led from another computer, and the wake of a chat of this one
 * whose chats are elsewhere.
 */
export function ledTarget(
  deps: ChatDeps,
  links: ChatLinks,
  watch: ChatWatch,
  execute: (self: string, args: ChatsArgs, signal: AbortSignal) => Promise<ToolResult>,
) {
  /** Land, start and drop of one chat never overlap: a drop that follows a start waits for it. */
  const inOrder = <T>(chat: string, task: () => Promise<T>) =>
    serialized(`led:${deps.cwd}:${chat}`, task);

  function assertTrusted() {
    if (!deps.trusted())
      throw new Error(
        `${deps.cwd} is not trusted on this computer. Trust it: open this folder in Flecten and accept the trust prompt.`,
      );
  }

  async function remove(leader: string, chat: string, signal: AbortSignal, unland?: string) {
    const link = await links.get(chat);
    if (link && link.leader !== leader) return fail(`This chat does not lead ${chat}.`);
    if (link) await watch.stop([link]);
    const manager = new SandboxManager({ project: deps.cwd, trusted: deps.trusted });
    const sandbox = await manager.forSession(chat);
    // Only what was made for this leader goes: a link to it, or a sandbox no chat ran in yet.
    if (!link && (await deps.logs.read(chat)).length)
      return fail(`This chat does not lead ${chat}.`);
    await deps.pool.close(chat);
    await deps.logs.close(chat);
    await deps.logs.delete(chat).catch(() => undefined);
    if (sandbox) await manager.remove(sandbox.id, { force: true });
    await links.forget(chat);
    // A folder made for this chat is emptied only while no other chat lives in it.
    if (unland && !(await links.list()).length && !(await deps.logs.list({})).length)
      await unlandCode(deps.cwd, unland, signal);
    return { ok: true, output: `Removed chat ${chat}.` };
  }

  async function start(command: LedCommand, signal: AbortSignal): Promise<ToolResult> {
    const { leader, args, access, chat } = command;
    const { title, brief, model } = args;
    if (!access || !chat || !title || !brief || !model)
      return fail("start needs access, chat, title, brief and model.");
    const landed = await sandboxOf(deps.cwd, chat);
    const { sandbox } = await startChat(
      deps,
      links,
      leader,
      { ...args, title, brief, model },
      signal,
      { id: chat, access, computer: leader.computer },
    );
    const where = !sandbox
      ? "It works in the folder itself, which has no commit to cut a sandbox from."
      : landed
        ? `It works in its own sandbox on branch ${sandbox.branch}.`
        : `It works in its own sandbox on branch ${sandbox.branch}, cut from the last commit of that folder.`;
    return { ok: true, output: `Started chat ${chat} on ${model}. ${where}` };
  }

  async function run(command: LedCommand, signal: AbortSignal): Promise<ToolResult> {
    const { leader, args, drop } = command;
    const chat = command.chat ?? args.id ?? "";
    return inOrder(chat, async () => {
      const { operation } = args;
      if (args.computer || args.folder || operation === "computers" || operation === "apply")
        return fail("This is not something a chat does on another computer.");
      if (drop && args.id) return remove(leader.id, args.id, signal, command.unland);
      // Deleted here meanwhile: there is nothing left to stop.
      if (operation === "stop" && !(await links.get(args.id ?? "")))
        return { ok: true, output: `There is no chat ${args.id} to stop.` };
      if (operation === "start" || operation === "send" || operation === "answer") assertTrusted();
      if (operation === "start") return start(command, signal);
      if (operation === "send" && (await links.get(args.id ?? ""))?.leader !== leader.id)
        return fail("You can write only to chats you started on that computer.");
      return execute(leader.id, args, signal);
    });
  }

  return {
    /** The leading computer reads only `ok` and `output` of the reply, so a reason travels there. */
    async led(command: LedCommand, signal: AbortSignal): Promise<ToolResult> {
      const result = await run(command, signal);
      return result.ok || !result.error ? result : { ...result, output: result.error };
    },

    /** What the leader elsewhere would be woken with, and the state of each of its chats. */
    async news(leader: string): Promise<LedNews> {
      const own = async () =>
        (await links.list()).filter((link) => link.away && link.leader === leader);
      for (const link of await own())
        if (!link.delivered && link.state !== "working" && !link.news) {
          const news = crypto.randomUUID();
          await links.update(link.chat, () => ({ news }));
        }
      const all = await own();
      const due = all.filter((link) => link.news && !link.delivered && link.state !== "working");
      const reported = await Promise.all(
        due.map(async (link) => ({
          link,
          events: await deps.logs.read(link.chat),
          questions: watch.questions(link.chat),
        })),
      );
      const working = all.filter((link) => link.state === "working");
      return {
        prompt: due.length ? await wakeMessage(deps.cwd, deps.config(), reported, working) : null,
        chats: due.map((link) => ({ chat: link.chat, state: link.state, news: link.news ?? "" })),
        states: await Promise.all(
          all.map(async ({ chat, state }) => ({
            chat,
            state,
            sandbox: Boolean(await sandboxOf(deps.cwd, chat)),
          })),
        ),
      };
    },

    /** The leader was woken with it; news that changed since stays undelivered. */
    async heard(leader: string, chats: LedNews["chats"]) {
      for (const { chat, news } of chats)
        await links.update(chat, (link) =>
          link.leader === leader && link.news === news
            ? {
                delivered: true,
                questionIds: [
                  ...new Set([...link.questionIds, ...watch.questions(chat).map(({ id }) => id)]),
                ],
              }
            : {},
        );
    },

    /** Wakes a chat here with news from elsewhere; false while it is busy. */
    wake(sessionId: string, prompt: string, id: string): Promise<boolean> {
      return serialized(`wake:${deps.cwd}`, async () => {
        // A deleted leader has nobody to wake.
        if ((await links.woken(id)) || !(await deps.logs.read(sessionId)).length) return true;
        if (deps.pool.busy(sessionId)) return false;
        try {
          await startRun(deps.pool, { type: "run", sessionId, prompt, internal: true });
        } catch {
          return false;
        }
        await links.noteWoken(id);
        return true;
      });
    },

    async land(input: { code: Code; chat: string; title: string }, signal: AbortSignal) {
      return inOrder(input.chat, async () => {
        assertTrusted();
        const dir = packageDir(input.code.id);
        const sandboxes = new SandboxManager({
          project: deps.cwd,
          root: deps.config().sandboxes?.root,
          trusted: deps.trusted,
        });
        try {
          return await landCode({ ...input, cwd: deps.cwd, dir, sandboxes, signal });
        } finally {
          await rm(dir, { recursive: true, force: true });
        }
      });
    },

    /** The work of a finished chat as one commit on the code it started from. */
    async pack(leader: string, chat: string, id: string, signal: AbortSignal): Promise<Code> {
      assertTrusted();
      const link = await links.get(chat);
      if (!link?.away || link.leader !== leader)
        throw new Error(`This chat does not lead ${chat}.`);
      if (link.state !== "finished" || deps.pool.busy(chat))
        throw new Error(`Only a finished chat can be applied. State: ${link.state}.`);
      const sandbox = await sandboxOf(deps.cwd, chat);
      if (!sandbox)
        throw new Error(`Chat ${chat} has no sandbox: its work is already in ${deps.cwd} there.`);
      const { path: folder, base } = sandbox;
      return packCode({ folder, base, dir: packageDir(id), id, signal });
    },
  };
}

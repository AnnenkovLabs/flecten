import type { ChatResult, ChatsArgs } from "../../../shared/chats";
import type { ToolResult } from "../../core/types";
import { reasoningLevels, reasoningMode } from "../../providers/thinking";
import { SandboxManager } from "../../sandbox/manager";
import { markdownValue } from "../../util/markdown";
import { awayChats } from "./away";
import { type ChatLink, ChatLinks } from "./links";
import { connectedModels, noteFor } from "./notes";
import { changedFiles, fileList, questionsText, recentMessages, sandboxOf } from "./report";
import { type ChatDeps, originContext, startChat } from "./start";
import { startRun } from "./started";
import { ledTarget } from "./target";
import { ChatWatch } from "./watch";

const MODEL_LIMIT = 60;
const LIST_LIMIT = 30;

const REQUIRED = {
  models: [],
  start: ["title", "brief", "model"],
  list: [],
  read: ["id"],
  send: ["id", "message"],
  answer: ["id", "questionId", "answers"],
  stop: ["id"],
  apply: ["id"],
  computers: [],
} as const satisfies Record<ChatsArgs["operation"], readonly (keyof ChatsArgs)[]>;

const fail = (error: string): ToolResult => ({ ok: false, output: "", error });

function done(output: string, chat: string, title: string, model?: string): ToolResult {
  const data: ChatResult = {
    kind: "chat",
    sessionId: chat,
    title,
    ...(model ? { model } : {}),
  };
  return { ok: true, output, data };
}

/** The `chats` tool: the operations of a leading chat, and the wake that follows them. */
export function chatService(deps: ChatDeps) {
  const links = new ChatLinks(deps.cwd);
  const watch = new ChatWatch(deps, links);
  const away = awayChats(deps);

  const summaries = (query?: string) => deps.logs.list(query ? { query } : {});

  async function titleOf(id: string): Promise<string> {
    return (await summaries()).find((entry) => entry.id === id)?.title ?? id;
  }

  async function exists(id: string): Promise<{ title: string; link: ChatLink | undefined }> {
    const link = await links.get(id);
    const summary = (await summaries()).find((entry) => entry.id === id);
    if (!summary && !link) throw new Error(`There is no chat ${id}. Use list to find one.`);
    return { title: summary?.title ?? link?.title ?? id, link };
  }

  async function led(self: string, id: string): Promise<ChatLink> {
    const link = await links.get(id);
    if (link?.leader !== self) throw new Error(`This chat does not lead ${id}.`);
    return link;
  }

  function models(query?: string): ToolResult {
    const needle = query?.toLowerCase();
    const found = connectedModels(deps.config()).flatMap((entry) => {
      const note = noteFor(entry.model, entry.definition)?.name;
      const address = `${entry.provider}/${entry.model}`;
      if (needle && !`${address} ${note ?? ""}`.toLowerCase().includes(needle)) return [];
      const levels =
        reasoningMode(entry.definition) === "effort" ? reasoningLevels(entry.definition) : [];
      return [
        `- model: ${address}${note ? `, notes: ${note}` : ""}${levels.length ? `, reasoning: ${levels.join(", ")}` : ""}`,
      ];
    });
    const rest = found.length - MODEL_LIMIT;
    return {
      ok: true,
      output: [
        `# Models (${found.length})`,
        ...found.slice(0, MODEL_LIMIT),
        ...(rest > 0 ? [`And ${rest} more. Narrow the list with query.`] : []),
      ].join("\n"),
    };
  }

  async function list(query?: string): Promise<ToolResult> {
    const [found, all] = await Promise.all([summaries(query), links.list()]);
    const entries = found.slice(0, LIST_LIMIT).map((summary) => {
      const link = all.find((entry) => entry.chat === summary.id);
      const state =
        link?.state ??
        (summary.attention?.waiting
          ? "asking"
          : summary.running
            ? "working"
            : summary.interrupted
              ? "interrupted"
              : summary.stopReason === "error"
                ? "failed"
                : summary.stopReason === "stopped"
                  ? "stopped"
                  : "finished");
      const model = link?.model ?? summary.startedBy?.model;
      const leader = link?.leader ?? summary.startedBy?.chat;
      return [
        `- id: ${summary.id}`,
        `  title: ${markdownValue(summary.title)}`,
        `  state: ${state}`,
        ...(model ? [`  model: ${model}`] : []),
        ...(leader ? [`  leader: ${leader}`] : []),
        `  last activity: ${summary.updatedAt}`,
      ].join("\n");
    });
    const rest = found.length - LIST_LIMIT;
    return {
      ok: true,
      output: [
        `# Chats (${found.length})`,
        ...entries,
        ...(rest > 0 ? [`And ${rest} more. Narrow the list with query.`] : []),
      ].join("\n"),
    };
  }

  async function read(self: string, id: string): Promise<ToolResult> {
    const { title, link } = await exists(id);
    const [events, sandbox, files] = await Promise.all([
      deps.logs.read(id),
      sandboxOf(deps.cwd, id),
      changedFiles(deps.cwd, id).catch(() => []),
    ]);
    const questions = watch.questions(id);
    const approvals = watch.approvals(id);
    const state = link?.state ?? (deps.pool.busy(id) ? "working" : "finished");
    const model =
      link?.model ??
      events
        .flatMap((event) =>
          event.type === "session.started" ? [`${event.provider}/${event.model}`] : [],
        )
        .at(-1);
    const output = [
      `# Chat: ${markdownValue(title)}`,
      "",
      `- id: ${id}`,
      `- state: ${state}`,
      ...(model ? [`- model: ${model}`] : []),
      ...(link ? [`- leader: ${link.leader}`] : []),
      ...(sandbox ? [`- sandbox branch: ${sandbox.branch}`] : []),
      `- changed files: ${fileList(files)}`,
      ...(questions.length ? ["", "## Open questions", questionsText(questions)] : []),
      ...(approvals.length
        ? [
            "",
            "## Approvals waiting for the user",
            ...approvals.map(({ tool, target }) => `- ${tool}: ${markdownValue(target)}`),
          ]
        : []),
      "",
      "## Latest messages",
      recentMessages(events),
    ].join("\n");
    if (link?.leader === self && link.state !== "working" && link.state !== "asking")
      await links.update(id, () => ({ delivered: true }));
    return { ...done(output, id, title, model), provenance: { source: "file", ref: `chat ${id}` } };
  }

  async function send(self: string, id: string, message: string): Promise<ToolResult> {
    const { title, link } = await exists(id);
    const all = await links.list();
    if (id === self) return fail("A chat cannot write to itself.");
    if (all.some((entry) => entry.chat === self && entry.leader === id))
      return fail("That chat leads this one. Your last message is your report to it.");
    if (link && link.leader !== self) return fail(`Another chat leads ${id}.`);
    if (all.some((entry) => entry.leader === id)) return fail(`Chat ${id} leads chats of its own.`);
    const started = link?.started ?? false;
    await links.put({
      questionIds: [],
      ...link,
      chat: id,
      leader: self,
      title,
      started,
      state: "working",
      delivered: false,
    });
    const author = { actor: "agent" as const, orchestrator: self };
    // A chat the leader did not start has not been told who writes to it.
    const contexts = started ? {} : { contexts: [originContext(self, await titleOf(self))] };
    const busy = deps.pool.busy(id);
    try {
      if (busy)
        await deps.pool.send({
          type: "queue.add",
          sessionId: id,
          text: message,
          mode: "steer",
          ...author,
          ...contexts,
        });
      else
        await startRun(deps.pool, {
          type: "run",
          sessionId: id,
          prompt: message,
          ...author,
          ...contexts,
        });
    } catch (error) {
      if (link) await links.put(link);
      else await links.forget(id);
      throw error;
    }
    return done(
      busy ? `The working chat ${id} reads it at its next step.` : `Chat ${id} started again.`,
      id,
      title,
      link?.model,
    );
  }

  async function apply(self: string, id: string): Promise<ToolResult> {
    const link = await led(self, id);
    if (link.state !== "finished" || deps.pool.busy(id))
      return fail(`Only a finished chat can be applied. State: ${link.state}.`);
    const sandbox = await sandboxOf(deps.cwd, id);
    if (!sandbox)
      return fail(`Chat ${id} has no sandbox: its work is already in the project folder.`);
    if (await sandboxOf(deps.cwd, self))
      return fail(
        `You work in your own worktree. Commit the work of that chat and merge branch ${sandbox.branch} there.`,
      );
    const manager = new SandboxManager({ project: deps.cwd, trusted: deps.trusted });
    const result = await manager.apply(sandbox.id);
    if (!result.applied)
      return fail(
        result.reason === "no_changes"
          ? "The sandbox holds no changes."
          : `The changes conflict with the project, nothing was applied. ${result.detail ?? ""}`,
      );
    deps.git?.changed(deps.cwd);
    return done(
      `Applied ${result.files} file(s) of branch ${sandbox.branch} to the project as uncommitted changes.`,
      id,
      link.title,
      link.model,
    );
  }

  async function execute(self: string, args: ChatsArgs, signal: AbortSignal): Promise<ToolResult> {
    const { operation } = args;
    const missing = REQUIRED[operation].filter((field) => args[field] === undefined);
    if (missing.length) return fail(`${operation} needs ${missing.join(", ")}.`);
    const reads = ["models", "list", "read", "computers"].includes(operation);
    const mine = await links.get(self);
    if (mine?.away && (args.computer || operation === "computers"))
      return fail("A chat led from another computer stays on the computer it runs on.");
    if (!reads && mine?.started)
      return fail("A chat that another chat started leads no chats of its own.");
    const local = async (id: string) =>
      Boolean(await links.get(id)) || (await deps.logs.read(id)).length > 0;
    const elsewhere = mine?.away
      ? undefined
      : await away.execute(self, args, () => titleOf(self), local, signal);
    if (elsewhere) return elsewhere;
    switch (operation) {
      // Always answered above: only the computers of the daemon know it.
      case "computers":
        return fail("computers needs the Flecten daemon.");
      case "models":
        return models(args.query);
      case "list": {
        const here = await list(args.query);
        const there = mine?.away ? "" : await away.section(signal);
        return { ...here, output: `${here.output}${there}` };
      }
      case "read":
        return read(self, args.id!);
      case "send":
        return send(self, args.id!, args.message!);
      case "apply":
        return apply(self, args.id!);
      case "start": {
        const leader = { id: self, title: await titleOf(self) };
        const { id, sandbox, fromLeader } = await startChat(
          deps,
          links,
          leader,
          { ...args, title: args.title!, brief: args.brief!, model: args.model! },
          signal,
        );
        const where = sandbox
          ? `It works in its own sandbox on branch ${sandbox.branch}${fromLeader ? `, cut from your branch ${fromLeader.branch}: your uncommitted changes are not there` : ""}.`
          : "It works in the same folder as you.";
        return done(
          `Started chat ${id} on ${args.model}. ${where} Flecten wakes you when it finishes or asks.`,
          id,
          args.title!,
          args.model,
        );
      }
      case "answer": {
        const link = await led(self, args.id!);
        const pending = watch.questions(link.chat).find(({ id }) => id === args.questionId);
        if (!pending) return fail(`Chat ${link.chat} has no open question ${args.questionId}.`);
        await deps.pool.send({
          type: "question.respond",
          sessionId: link.chat,
          id: pending.id,
          answers: args.answers!,
          note: "Answered by the agent of the leading chat, not by the user.",
          actor: "agent",
          orchestrator: self,
        });
        await links.update(link.chat, (current) => ({
          questionIds: [...new Set([...current.questionIds, pending.id])],
        }));
        return done(`Answered ${pending.id}.`, link.chat, link.title, link.model);
      }
      case "stop": {
        const link = await led(self, args.id!);
        await watch.stop([link]);
        return done(`Stopped chat ${link.chat}.`, link.chat, link.title, link.model);
      }
    }
  }

  const target = ledTarget(deps, links, watch, execute);

  return {
    ...target,
    execute,
    /** The user stopped the leading chat: its chats stop and do not wake it. */
    async stopLed(leader: string) {
      await watch.stop(
        (await links.list()).filter((link) => link.leader === leader && link.started),
      );
      for (const link of await links.list())
        if (link.leader === leader) await links.update(link.chat, () => ({ delivered: true }));
      await away.stopLed(leader);
    },
    recover: (allowed: boolean) => watch.recover(allowed),
    async forget(chat: string) {
      await watch.forget(chat);
      // Chats elsewhere go on: only their link to the deleted leader is dropped.
      await away.forget(chat).catch(() => undefined);
    },
    dispose: () => watch.dispose(),
  };
}

export { ledCaps } from "./cap";
export type ChatService = ReturnType<typeof chatService>;

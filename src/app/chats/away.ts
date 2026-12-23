import { rm } from "node:fs/promises";
import { z } from "zod";
import { type ChatsArgs, CodeSchema } from "../../../shared/chats";
import type { ToolResult } from "../../core/types";
import { applyCode } from "../../move/code";
import { markdownValue } from "../../util/markdown";
import {
  awayDone,
  computersResult,
  fail,
  findComputer,
  folderThere,
  listComputers,
  modelsThere,
} from "./away-computers";
import { LedReplySchema, startAway } from "./away-start";
import {
  type AwayEntry,
  askDaemon,
  awayEntries,
  hasDaemon,
  LONG_MS,
  newPackageId,
  packageDir,
  relay,
} from "./daemon";
import { sandboxOf } from "./report";
import type { ChatDeps } from "./start";

const Delivered = z.object({ delivered: z.array(z.string()) });
const Packed = z.object({ packed: CodeSchema });

const offline = (entry: AwayEntry, then: string) =>
  `${entry.computerName} is offline. Last known state of chat ${entry.chat}: ${entry.state}. ${then}`;

/** The leader's side of the chats on other computers. */
export function awayChats(deps: ChatDeps) {
  const where = (entry: AwayEntry) => ({ id: entry.computer, name: entry.computerName });
  const chatOf = (entry: AwayEntry) => ({
    id: entry.chat,
    title: entry.title,
    model: entry.model,
    cwd: entry.cwd,
  });

  /** One operation of `chats` run by the service over there. */
  async function there(
    self: string,
    at: { computer: string; cwd: string },
    args: ChatsArgs,
    signal: AbortSignal,
  ) {
    const { computer: _computer, folder: _folder, ...rest } = args;
    const command = {
      type: "chats.led" as const,
      leader: { id: self, title: "", computer: "Computer" },
      args: rest,
    };
    return LedReplySchema.parse(await relay(at.computer, at.cwd, command, signal)).result;
  }

  async function apply(self: string, entry: AwayEntry, signal: AbortSignal) {
    if (!entry.online) return fail(offline(entry, "Nothing was applied."));
    if (!entry.base)
      return fail(
        `Nothing can be brought back from chat ${entry.chat}: it got no code from here, or its sandbox there is gone. What it did stays on ${entry.computerName}, in ${entry.cwd} or its sandbox there.`,
      );
    const folder = (await sandboxOf(deps.cwd, self))?.path ?? deps.cwd;
    const id = newPackageId();
    const command = { type: "code.pack" as const, id, chat: entry.chat, leader: self };
    const { packed: code } = Packed.parse(await relay(entry.computer, entry.cwd, command, signal));
    try {
      const fetch = { op: "transfer" as const, computer: entry.computer, id, file: code.file };
      await askDaemon({ ...fetch, direction: "fetch" }, signal, LONG_MS);
      const dir = packageDir(id);
      const result = await applyCode({ folder, dir, code, base: entry.base, signal });
      if (!result.applied)
        return fail(
          result.reason === "no_changes"
            ? "The chat changed nothing."
            : `The changes conflict with your folder, nothing was applied. ${result.detail ?? ""}`,
        );
      deps.git?.changed(deps.cwd);
      return awayDone(
        `Applied ${result.files} file(s) of the chat on ${entry.computerName} to ${folder} as uncommitted changes.`,
        chatOf(entry),
        where(entry),
      );
    } finally {
      await askDaemon({ op: "clean", computer: entry.computer, id }).catch(() => undefined);
      await rm(packageDir(id), { recursive: true, force: true });
    }
  }

  async function onChat(
    self: string,
    args: ChatsArgs & { id: string },
    entry: AwayEntry,
    signal: AbortSignal,
  ): Promise<ToolResult> {
    const { operation } = args;
    if (operation !== "read" && entry.leader !== self)
      return fail(`This chat does not lead ${entry.chat}.`);
    if (operation === "apply") return apply(self, entry, signal);
    if (operation === "stop") {
      const request = { op: "end" as const, chats: [entry.chat], drop: false };
      const { delivered } = Delivered.parse(await askDaemon(request, signal));
      return awayDone(
        delivered.includes(entry.chat)
          ? `Stopped chat ${entry.chat} on ${entry.computerName}.`
          : `${entry.computerName} is offline: chat ${entry.chat} is stopped when it returns.`,
        chatOf(entry),
        where(entry),
      );
    }
    if (!entry.online)
      return fail(
        offline(
          entry,
          operation === "read" ? "More can be read once it is back." : "Nothing was sent.",
        ),
      );
    const result = await there(self, entry, args, signal);
    if (!result.ok) return fail(result.output);
    return awayDone(
      `${result.output}${operation === "read" ? `\n\nThis chat runs on ${markdownValue(entry.computerName)} in ${entry.cwd}.` : ""}`,
      chatOf(entry),
      where(entry),
    );
  }

  /** A chat or list of a named computer, one it was not started from here included. */
  async function onComputer(
    self: string,
    args: ChatsArgs & { computer: string },
    signal: AbortSignal,
  ): Promise<ToolResult> {
    const { computers, repository } = await listComputers(deps.cwd, signal);
    const computer = findComputer(computers, args.computer);
    if (args.operation === "models") return modelsThere(computer, args);
    const entry = args.id
      ? (await awayEntries(deps.cwd, signal)).find((known) => known.chat === args.id)
      : undefined;
    if (entry) return onChat(self, { ...args, id: entry.chat }, entry, signal);
    if (args.operation !== "list" && args.operation !== "read")
      return fail(`This chat does not lead ${args.id} on ${computer.name}.`);
    if (!computer.online) return fail(`${computer.name} is offline.`);
    const project = folderThere(computer, repository);
    if (!project) return fail(`This project has no folder on ${computer.name} yet.`);
    return there(self, { computer: computer.id, cwd: project.path }, args, signal);
  }

  return {
    /** Undefined for what belongs to this computer. */
    async execute(
      self: string,
      args: ChatsArgs,
      title: () => Promise<string>,
      local: (id: string) => Promise<boolean>,
      signal: AbortSignal,
    ): Promise<ToolResult | undefined> {
      const { operation, computer, id } = args;
      if (operation === "computers") return computersResult(deps, signal);
      if (operation === "start" && args.folder && !computer) return fail("folder needs computer.");
      if (computer) {
        if (operation !== "start") return onComputer(self, { ...args, computer }, signal);
        const leader = { id: self, title: await title() };
        const { brief, model } = args;
        if (!args.title || !brief || !model) return fail("start needs title, brief and model.");
        return startAway(
          deps,
          leader,
          { ...args, computer, title: args.title, brief, model },
          signal,
        );
      }
      if (!id || (await local(id))) return undefined;
      const entry = (await awayEntries(deps.cwd, signal)).find((known) => known.chat === id);
      return entry ? onChat(self, { ...args, id }, entry, signal) : undefined;
    },

    /** The chats on other computers, for the list of this one. */
    async section(signal: AbortSignal): Promise<string> {
      const entries = await awayEntries(deps.cwd, signal);
      if (!entries.length) return "";
      return [
        "",
        "## On other computers",
        ...entries.map((entry) =>
          [
            `- id: ${entry.chat}`,
            `  title: ${markdownValue(entry.title)}`,
            `  computer: ${markdownValue(entry.computerName)}${entry.online ? "" : " (offline)"}`,
            `  state: ${entry.state}`,
            `  model: ${entry.model}`,
            `  leader: ${entry.leader}`,
          ].join("\n"),
        ),
      ].join("\n");
    },

    /** The leading chat was stopped: its chats elsewhere stop too. */
    async stopLed(leader: string) {
      const chats = (await awayEntries(deps.cwd))
        .filter((entry) => entry.leader === leader)
        .map((entry) => entry.chat);
      if (chats.length) await askDaemon({ op: "end", chats, drop: false });
    },

    async forget(leader: string) {
      if (hasDaemon()) await askDaemon({ op: "forget", leader });
    },
  };
}

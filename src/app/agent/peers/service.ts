import note from "../../../../prompts/chats/peer-note.md" with { type: "text" };
import origin from "../../../../prompts/chats/peer-origin.md" with { type: "text" };
import { type ContextReference, ContextReferencesSchema } from "../../../core/context-reference";
import type { SessionSummary } from "../../../core/services/storage";
import type { Event, ToolCall, ToolResult } from "../../../core/types";
import { isHeld } from "../../../security/holds";
import { CheckpointStore } from "../../../store/checkpoints";
import { isUserMessage } from "../../../store/events/branches";
import { markdownValue } from "../../../util/markdown";
import { redact } from "../../../util/redact";
import { ChatLinks } from "../../chats/links";
import { changedFiles, fileList, sandboxOf } from "../../chats/report";
import { startRun } from "../../chats/started";
import type { AppService } from "../../service";
import type { SessionPool } from "../../session-pool";
import { fileHistory } from "./history";

const HOUR = 60 * 60 * 1000;
const EXCHANGE_LIMIT = 6;
const NOTE_TIMEOUT_MS = 2_000;
const LINE_LIMIT = 200;
const NOTE_SOURCE = "flecten:alongside";

export interface PeerDeps {
  cwd: string;
  pool: Pick<SessionPool, "send" | "subscribe" | "busy" | "activity">;
  sessions(): Promise<SessionSummary[]>;
  events(id: string): Promise<(Event & { timestamp?: number })[]>;
}

const fail = (error: string): ToolResult => ({ ok: false, output: "", error });

const oneLine = (text: string) =>
  markdownValue(redact(text.trim().split("\n")[0] ?? "").slice(0, LINE_LIMIT));

const stopped = (chat: SessionSummary) =>
  chat.stopReason === "stopped" || chat.attention?.acceptance === "stopped";

/** Files the chat changed since `since`; a sandbox only knows its whole diff. */
async function recentFiles(cwd: string, chat: string, since: number): Promise<string[]> {
  if (await sandboxOf(cwd, chat)) return changedFiles(cwd, chat);
  const files = (await new CheckpointStore({ cwd }).list())
    .filter((entry) => entry.sessionId === chat || entry.sessionId === `${chat}_worker`)
    .filter((entry) => Date.parse(entry.createdAt) >= since)
    .flatMap((entry) =>
      entry.files
        .filter((file) => !entry.finalizedAt || file.beforeHash !== file.afterHash)
        .map((file) => file.path),
    );
  return [...new Set(files)].sort();
}

function latestRequest(events: readonly Event[], chat: SessionSummary): string {
  const event = events.findLast(isUserMessage);
  return oneLine(
    event?.type === "session.started"
      ? event.prompt
      : event?.type === "steer.applied"
        ? event.text
        : chat.lastPrompt,
  );
}

function latestStep(events: readonly Event[]): string | undefined {
  let call: ToolCall | undefined;
  for (const event of events) {
    const leaf = event.type === "worker.event" ? event.event : event;
    if (leaf.type === "tool.started") call = leaf.call;
  }
  if (!call) return undefined;
  const args = (call.args ?? {}) as Record<string, unknown>;
  const target = [args.path, args.command, args.title].find((value) => typeof value === "string");
  return `${call.name}${target ? ` ${oneLine(target as string)}` : ""}`;
}

/** Chats that work side by side: nobody leads, nobody reports. */
export function peerService(deps: PeerDeps) {
  /** When each message between two chats went out. */
  // shortcut: lives as long as the app, so a restart allows six more; persist it if that loops.
  const sent = new Map<string, number[]>();

  const working = (chat: SessionSummary) => deps.pool.busy(chat.id);
  const recent = (chat: SessionSummary) =>
    working(chat) || Date.now() - Date.parse(chat.updatedAt) <= HOUR;

  /** Chats this one leads or is led by: they belong to the `chats` tool. */
  async function led(self: string): Promise<Set<string>> {
    // Read anew each time: the chats service writes this file through its own instance.
    const links = await new ChatLinks(deps.cwd).list();
    return new Set(
      links.flatMap((link) =>
        link.leader === self ? [link.chat] : link.chat === self ? [link.leader] : [],
      ),
    );
  }

  async function peers(self: string | undefined) {
    const [all, family] = await Promise.all([deps.sessions(), led(self ?? "")]);
    return all.filter((chat) => chat.id !== self && !family.has(chat.id) && recent(chat));
  }

  async function describe(chat: SessionSummary) {
    const [events, files, sandbox] = await Promise.all([
      deps.events(chat.id),
      recentFiles(deps.cwd, chat.id, Date.now() - HOUR).catch(() => []),
      sandboxOf(deps.cwd, chat.id),
    ]);
    return { events, files, sandbox, request: latestRequest(events, chat) };
  }

  function state(chat: SessionSummary): string {
    const activity = deps.pool.activity().find((entry) => entry.sessionId === chat.id);
    if (
      activity?.approvals ||
      activity?.state?.questions?.length ||
      (!working(chat) && chat.attention?.waiting)
    )
      return "waiting for the user";
    if (working(chat)) return "working";
    return `idle since ${chat.updatedAt}${stopped(chat) ? ", stopped by the user" : ""}`;
  }

  async function list(self: string, signal: AbortSignal): Promise<ToolResult> {
    const found = await peers(self);
    if (!found.length)
      return { ok: true, output: "No other chat of this project was active in the last hour." };
    const own = new Set(await changedFiles(deps.cwd, self).catch(() => []));
    const sections: string[] = [];
    for (const chat of found) {
      signal.throwIfAborted();
      const { events, files, sandbox, request } = await describe(chat);
      const step = latestStep(events);
      const shared = files.filter((file) => own.has(file));
      sections.push(
        [
          `## ${markdownValue(redact(chat.title))}`,
          `- chatId: ${chat.id}`,
          `- state: ${state(chat)}`,
          `- latest request: ${request}`,
          ...(step ? [`- latest step: ${step}`] : []),
          `- files changed in the last hour: ${fileList(files)}`,
          ...(sandbox ? [`- worktree: ${sandbox.path} on branch ${sandbox.branch}`] : []),
          ...(shared.length ? [`- files this chat changed too: ${fileList(shared)}`] : []),
        ].join("\n"),
      );
    }
    return {
      ok: true,
      output: [`# Chats working alongside (${found.length})`, ...sections].join("\n\n"),
      provenance: { source: "file", ref: "other chats" },
    };
  }

  /** When the user last wrote in either chat. */
  async function userSpoke(chats: readonly string[]): Promise<number> {
    const logs = await Promise.all(chats.map((id) => deps.events(id)));
    return Math.max(0, ...logs.map((events) => events.findLast(isUserMessage)?.timestamp ?? 0));
  }

  async function send(self: string, id: string, message: string): Promise<ToolResult> {
    if (isHeld(self, "plan"))
      return fail(
        "A plan is being made in this chat, so no other chat may be asked to work until the user approves it.",
      );
    if (id === self) return fail("A chat cannot write to itself.");
    const all = await deps.sessions();
    const chat = all.find((entry) => entry.id === id);
    if (!chat)
      return fail(`There is no chat ${id} in this project. Use chats_working_nearby to find one.`);
    if ((await led(self)).has(id))
      return fail(
        `One of you leads the other. A chat that has the \`chats\` tool reaches chat ${id} with it.`,
      );
    if (stopped(chat))
      return fail("The user stopped that chat, so a colleague's message does not wake it.");
    if (!recent(chat))
      return fail("That chat was last active more than an hour ago. Carry on or ask the user.");
    const pair = [self, id].sort().join(" ");
    const since = await userSpoke([self, id]);
    const times = (sent.get(pair) ?? []).filter((time) => time > since);
    if (times.length >= EXCHANGE_LIMIT)
      return fail(
        `${EXCHANGE_LIMIT} messages went between these two chats since the user last wrote in either. Carry on with your task, or ask the user.`,
      );
    const at = Date.now();
    sent.set(pair, [...times, at]);
    const title = all.find((entry) => entry.id === self)?.title ?? self;
    const author = {
      actor: "agent" as const,
      orchestrator: self,
      contexts: [
        { kind: "task" as const, source: self, label: title.slice(0, 512), text: origin.trim() },
      ],
    };
    const text = redact(message);
    const busy = deps.pool.busy(id);
    try {
      if (busy)
        await deps.pool.send({ type: "queue.add", sessionId: id, text, mode: "steer", ...author });
      else await startRun(deps.pool, { type: "run", sessionId: id, prompt: text, ...author });
    } catch (error) {
      sent.set(
        pair,
        (sent.get(pair) ?? []).filter((time) => time !== at),
      );
      return fail(
        `The message was not delivered: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
    return {
      ok: true,
      output: `${busy ? "The working chat reads it at its next step." : "The idle chat started again with your message."} An answer arrives by itself; go on with your work.`,
      data: { kind: "chat", sessionId: id, title: chat.title },
    };
  }

  async function alongsideNote(self: string | undefined): Promise<ContextReference | undefined> {
    const found = (await peers(self)).filter(working);
    if (!found.length) return undefined;
    // Only what changes the picture: no step or time, so an unchanged note stays equal.
    const sections = await Promise.all(
      found.map(async (chat) => {
        const { files, sandbox, request } = await describe(chat);
        return [
          `- ${markdownValue(redact(chat.title))} (chatId: ${chat.id})`,
          `  - working on: ${request}`,
          `  - files changed: ${fileList(files)}`,
          ...(sandbox ? [`  - worktree: ${sandbox.path}`] : []),
        ].join("\n");
      }),
    );
    const text = [note.trim(), ...sections.sort()].join("\n");
    const last = self
      ? (await deps.events(self))
          .flatMap((event) =>
            event.type === "session.started" || event.type === "steer.applied"
              ? (event.contexts ?? [])
              : [],
          )
          .findLast((context) => context.source === NOTE_SOURCE)
      : undefined;
    if (last?.text === text) return undefined;
    const label = found.map((chat) => redact(chat.title)).join(", ");
    return { kind: "task", source: NOTE_SOURCE, label: label.slice(0, 512), text };
  }

  return {
    project: deps.cwd,
    history: fileHistory(deps, led),
    list,
    send,
    /** The contexts of a user's message, with the note on colleagues when there is news. */
    async alongside(
      self: string | undefined,
      contexts: readonly ContextReference[],
    ): Promise<ContextReference[]> {
      const late = new Promise<undefined>((resolve) => {
        setTimeout(resolve, NOTE_TIMEOUT_MS);
      });
      // The note is a courtesy: it never delays or fails the message it travels with.
      const added = await Promise.race([alongsideNote(self), late]).catch(() => undefined);
      if (!added) return [...contexts];
      return ContextReferencesSchema.safeParse([...contexts, added]).data ?? [...contexts];
    },
  };
}

export type PeerService = ReturnType<typeof peerService>;

/** Chats work side by side only where a person can open them, as for chats that lead. */
export function attachPeers(cwd: string, app: AppService): void {
  if (!app.chats) return;
  app.agentHost.peers = peerService({
    cwd,
    pool: app.session,
    sessions: () => app.listSessions(),
    events: (id) => app.readSession(id),
  });
}

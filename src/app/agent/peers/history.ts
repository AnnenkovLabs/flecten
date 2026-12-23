import { readFile, stat } from "node:fs/promises";
import { join } from "node:path";
import type { SessionSummary } from "../../../core/services/storage";
import type { Event, ToolResult } from "../../../core/types";
import { hashBytes } from "../../../store/checkpoints/fs";
import { isUserMessage } from "../../../store/events/branches";
import { markdownData, markdownValue } from "../../../util/markdown";
import { redact } from "../../../util/redact";
import {
  attributeLines,
  changeOf,
  commitsOf,
  type Edit,
  lastCommits,
  overlapping,
  recordedEdits,
} from "./edits";
import type { PeerDeps } from "./service";

const CHANGES_LIMIT = 12_000;
const LINES_LIMIT = 2_000;
const FILE_LIMIT = 30;
const OUTSIDE =
  "changed outside Flecten, by the user or another program, or before the kept checkpoints";

export interface HistoryQuery {
  /** Relative to the folder the asking chat works in, with forward slashes; "" is all of it. */
  path: string;
  /** That folder. */
  folder: string;
  line?: number | undefined;
  endLine?: number | undefined;
  limit: number;
  showChanges?: boolean | undefined;
  readable(path: string): Promise<boolean>;
  signal: AbortSignal;
}

const oneLine = (text: string) =>
  markdownValue(redact(text.trim().split("\n")[0] ?? "").slice(0, 200));

const eventText = (event: Event) =>
  event.type === "session.started"
    ? event.internal || event.resumed || event.continuation
      ? undefined
      : event.prompt
    : event.type === "steer.applied"
      ? event.text
      : undefined;

/** Line numbers as short ranges: 1-3, 7. */
function ranges(lines: readonly number[]): string {
  const groups: [number, number][] = [];
  for (const line of [...lines].sort((a, b) => a - b)) {
    const last = groups.at(-1);
    if (last && line === last[1] + 1) last[1] = line;
    else groups.push([line, line]);
  }
  return groups.map(([from, to]) => (from === to ? `${from}` : `${from}-${to}`)).join(", ");
}

export interface Sessions {
  summaries: Map<string, SessionSummary>;
  /** The chat a checkpoint's session belongs to. */
  chatOf(edit: Edit): string;
  events(chat: string): Promise<(Event & { timestamp?: number })[]>;
}

/** Workers and subagents write under their own session ids; this names the chat of each. */
async function sessionsOf(deps: PeerDeps, edits: readonly Edit[]): Promise<Sessions> {
  const list = await deps.sessions();
  const summaries = new Map(list.map((chat) => [chat.id, chat]));
  const owners = new Map(
    list.flatMap((chat) => [chat.id, `${chat.id}_worker`].map((id) => [id, chat.id])),
  );
  const journals = new Map<string, ReturnType<PeerDeps["events"]>>();
  const events = (chat: string) => {
    let journal = journals.get(chat);
    if (!journal) {
      journal = deps.events(chat).catch(() => []);
      journals.set(chat, journal);
    }
    return journal;
  };
  const unknown = new Set(
    edits.flatMap(({ checkpoint }) =>
      checkpoint.sessionId && !owners.has(checkpoint.sessionId) ? [checkpoint.sessionId] : [],
    ),
  );
  const claim = (event: Event, chat: string) => {
    if (event.type === "worker.event") claim(event.event, chat);
    if (event.type !== "subagent.event") return;
    const child = event.event.sessionId;
    if (child && unknown.delete(child)) owners.set(child, chat);
    claim(event.event, chat);
  };
  for (const chat of list) {
    if (!unknown.size) break;
    for (const event of await events(chat.id)) claim(event, chat.id);
  }
  return {
    summaries,
    events,
    chatOf: ({ checkpoint }) =>
      owners.get(checkpoint.sessionId ?? "") ?? checkpoint.sessionId ?? "",
  };
}

export function fileHistory(deps: PeerDeps, led: (self: string) => Promise<Set<string>>) {
  return async (self: string, query: HistoryQuery): Promise<ToolResult> => {
    const { path, signal } = query;
    const target = join(query.folder, path);
    const info = await stat(target).catch(() => undefined);
    const under = (file: string) => path === "" || file === path || file.startsWith(`${path}/`);
    const all = await recordedEdits(deps.cwd, under);
    const folder = info ? info.isDirectory() : all.some((edit) => edit.file.path !== path);
    const allowed = new Map<string, boolean>();
    for (const file of new Set([path, ...all.map((edit) => edit.file.path)]))
      allowed.set(file, await query.readable(join(query.folder, file)));
    if (!folder && !allowed.get(path))
      return {
        ok: false,
        output: "",
        error: "Reading this file is not allowed, so its history is not shown.",
      };
    const edits = all.filter((edit) => allowed.get(edit.file.path));
    const sessions = await sessionsOf(deps, edits);
    const family = await led(self);
    /** Other chats the reader can write to, by id. */
    const reachable = new Map<string, string>();

    const title = (chat: string) =>
      markdownValue(redact(sessions.summaries.get(chat)?.title ?? "a chat that is not saved"));
    const who = (chat: string) =>
      `${title(chat)} (chatId: ${chat || "none"})${chat === self ? ", this chat" : ""}`;
    const state = (chat: string) => {
      const summary = sessions.summaries.get(chat);
      if (!summary) return "unknown";
      const busy = deps.pool.busy(chat);
      const recent = busy || Date.now() - Date.parse(summary.updatedAt) <= 60 * 60 * 1000;
      if (chat !== self && recent && summary.stopReason !== "stopped" && !family.has(chat))
        reachable.set(chat, title(chat));
      return busy ? "working now" : `last active ${summary.updatedAt}`;
    };
    const uncertain = (edit: Edit) => {
      const others = new Set(overlapping(edit, edits, sessions.chatOf).map(sessions.chatOf));
      return others.size
        ? `attribution uncertain: ${[...others].map(who).join(" and ")} wrote this file while the command ran`
        : undefined;
    };
    const request = async (edit: Edit) => {
      const journal = await sessions.events(sessions.chatOf(edit));
      const at = Date.parse(edit.checkpoint.createdAt);
      const before = journal.filter((event) => (event.timestamp ?? 0) <= at);
      // A led chat has no message of the user: then it is what its leader or a colleague wrote.
      const event =
        before.findLast(isUserMessage) ??
        before.findLast((entry) => eventText(entry) !== undefined);
      const text = event ? eventText(event) : undefined;
      return text === undefined ? undefined : oneLine(text);
    };
    const describe = async (edit: Edit) => {
      const chat = sessions.chatOf(edit);
      const change = await changeOf(edit);
      const { tool, command, createdAt, finalizedAt } = edit.checkpoint;
      const asked = await request(edit);
      const doubt = uncertain(edit);
      return [
        `- chat: ${who(chat)}`,
        `  - state: ${state(chat)}`,
        `  - changed: ${createdAt} by ${tool}${command ? ` running ${oneLine(command)}` : ""}${finalizedAt ? "" : ", still in progress"}`,
        ...(change ? [`  - lines: +${change.add} -${change.del}`] : []),
        ...(asked ? [`  - request: ${asked}`] : []),
        ...(edit.branch
          ? [`  - in the worktree on branch ${edit.branch}, not in this checkout yet`]
          : []),
        ...(doubt ? [`  - ${doubt}`] : []),
      ].join("\n");
    };
    const next = () =>
      reachable.size
        ? [
            `Next: write to ${[...reachable].map(([id, name]) => `${name} (chatId: ${id})`).join(", ")} with message_another_chat before changing its uncommitted work.`,
          ]
        : [];
    const done = (sections: string[]): ToolResult => ({
      ok: true,
      output: [...sections, ...next()].join("\n\n"),
      provenance: { source: "file", ref: "checkpoints" },
    });
    const committed = (lines: string[]) =>
      lines.length ? [["Commits:", ...lines.map((line) => `- ${line}`)].join("\n")] : [];
    const shown = markdownValue(path || ".");

    if (folder) {
      const byChat = new Map<string, Edit[]>();
      for (const edit of edits) {
        const chat = sessions.chatOf(edit);
        byChat.set(chat, [...(byChat.get(chat) ?? []), edit]);
      }
      if (!byChat.size)
        return done([
          `No chat recorded a change under ${shown}: whatever changed there was ${OUTSIDE}.`,
        ]);
      const sections = [...byChat].slice(0, query.limit).map(([chat, own]) => {
        const files = [
          ...new Set(
            own.map(
              (edit) =>
                `${edit.file.path}${edit.branch ? ` (branch ${edit.branch}, not in this checkout yet)` : ""}${uncertain(edit) ? " (attribution uncertain)" : ""}`,
            ),
          ),
        ];
        const more = files.length - FILE_LIMIT;
        return [
          `- chat: ${who(chat)}`,
          `  - state: ${state(chat)}`,
          `  - last change: ${own[0]?.checkpoint.createdAt}`,
          `  - files: ${files
            .slice(0, FILE_LIMIT)
            .map((file) => markdownValue(redact(file)))
            .join(", ")}${more > 0 ? ` and ${more} more` : ""}`,
        ].join("\n");
      });
      return done([`# Chats that changed files under ${shown}`, sections.join("\n")]);
    }

    const current = info ? await readFile(target) : undefined;
    signal.throwIfAborted();

    if (query.line !== undefined) {
      if (!current) return { ok: false, output: "", error: `There is no file ${path}.` };
      const total = current.toString("utf8").split("\n").length;
      const from = query.line;
      const to = Math.min(query.endLine ?? from, total, from + LINES_LIMIT - 1);
      if (from > to) return { ok: false, output: "", error: `${path} has ${total} lines.` };
      const lines = Array.from({ length: to - from + 1 }, (_, index) => from + index);
      const found = await attributeLines(current, lines, edits);
      const sections = [`# Who wrote lines ${ranges(lines)} of ${shown}`];
      for (const [edit, own] of found.owned)
        sections.push(`Lines ${ranges(own)}:\n${await describe(edit)}`);
      if (found.rest.length) {
        const why =
          found.reason === "differs"
            ? `the file differs from what every recorded change left, so it was ${OUTSIDE}; who wrote these lines cannot be told from the checkpoints`
            : found.reason === "large"
              ? "the file is too large to follow line by line"
              : `no recorded change wrote them: they are older than what chats recorded, or were ${OUTSIDE}`;
        sections.push(`Lines ${ranges(found.rest)}: ${why}.`);
        sections.push(...committed(await commitsOf(query.folder, path, found.rest)));
      }
      return done(sections);
    }

    const known = current ? hashBytes(current) : undefined;
    const finished = edits.filter((edit) => edit.checkpoint.finalizedAt);
    const outside = finished.length > 0 && !finished.some((edit) => edit.file.afterHash === known);
    if (!edits.length)
      return done([
        `No chat recorded a change to ${shown}: whatever changed it was ${OUTSIDE}.`,
        ...committed(await lastCommits(query.folder, path)),
      ]);
    const sections = [`# Changes to ${shown}, newest first`];
    if (outside)
      sections.push(
        `Its current content is not what any recorded change left: since then it was ${OUTSIDE}.`,
      );
    let budget = CHANGES_LIMIT;
    for (const edit of edits.slice(0, query.limit)) {
      signal.throwIfAborted();
      sections.push(await describe(edit));
      if (!query.showChanges) continue;
      const text = (await changeOf(edit))?.hunks
        .flatMap((hunk) => [
          hunk.header,
          ...hunk.lines.map(
            (line) => `${line.kind === "add" ? "+" : line.kind === "del" ? "-" : " "}${line.text}`,
          ),
        ])
        .join("\n");
      if (!text) continue;
      sections.push(
        text.length > budget
          ? "This diff does not fit. Ask with a smaller limit, or read the file."
          : markdownData("Diff", [], text),
      );
      budget -= Math.min(text.length, budget);
    }
    if (edits.length > query.limit)
      sections.push(`${edits.length - query.limit} older changes are not shown.`);
    if (outside) sections.push(...committed(await lastCommits(query.folder, path)));
    return done(sections);
  };
}

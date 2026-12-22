import {
  LinesJournalEntrySchema,
  type LinesReactArgs,
  type LinesSayArgs,
  type LinesSayResult,
  LinesSayResultSchema,
} from "../../shared/lines";
import type { Event, ToolResult } from "../core/types";
import { iso } from "./files";
import type { Journal } from "./ledger";
import type { Line } from "./line";
import { plainText } from "./markdown";

function held(line: Line, entry: Journal): LinesSayResult["held"] {
  const { book, home } = line;
  const { presence, settings } = home;
  if (!entry.background) return;
  if (line.paused) return "paused";
  if (entry.kind === "snooze") return;
  const requested = entry.threadId && book.channels.requested.includes(entry.threadId);
  if (!book.line.initiative && !requested && entry.kind !== "first_run" && entry.kind !== "digest")
    return "initiative_off";
  if (!requested) {
    if (presence.quiet(settings)) return "quiet_hours";
    if (presence.value.state === "away") return "away";
  }
}

export function receipt(result: LinesSayResult, done: boolean): ToolResult {
  return {
    ok: true,
    output: result.delivered ? "Delivered." : "Held: " + result.held,
    terminate: done,
    data: done ? { ...result, kind: "done", summary: "", evidence: [] } : result,
  };
}

function deliver(line: Line, entry: Journal, say: Journal["says"][number]) {
  const { book, home } = line;
  const { presence, settings } = home;
  const proactive = entry.background;
  const { device, state } = presence.value;
  const resting = state === "away" || presence.quiet(settings);
  // Unread until a window shows it (lines.read) or the person writes.
  book.channels.unread++;
  if (resting && proactive) {
    book.channels.awayMessages++;
    return;
  }
  if (device === "desktop" && state === "active") return;
  const plain = plainText(say.args.text);
  if (proactive) home.push(book.line, plain.slice(0, 200));
  const origin = entry.origin;
  const channel =
    origin?.channel ??
    (presence.counts.lastWriter === "plugin"
      ? book.journal.findLast((e) => e.origin?.device === "plugin")?.origin?.channel
      : undefined);
  if (channel) home.plugins.send(channel, plain, say.args.text);
}

export async function speak(line: Line, id: string, args: LinesSayArgs) {
  const { book } = line;
  const entry = book.current;
  if (!entry) throw new Error("No active turn.");
  for (const thread of book.threads) {
    if (!args.threads.includes(thread.id)) continue;
    delete thread.wakeAt;
    if (thread.waitingOn === "lines") thread.waitingOn = null;
    thread.updatedAt = iso();
  }
  const reason = held(line, entry);
  const result = LinesSayResultSchema.parse({
    delivered: !reason,
    proactive: entry.background,
    held: reason,
  });
  const say = { id, args, result, at: iso() };
  entry.says.push(say);
  if (reason) {
    entry.reason = reason;
    book.digest.push({
      at: iso(),
      source: entry.source,
      text: args.text,
      ...(reason === "away" ? { callId: id } : {}),
    });
  } else {
    entry.toolCallId ??= id;
    deliver(line, entry, say);
  }
  await book.save("digest", "journal", "threads", "channels");
  return receipt(result, args.done);
}

/** A tapback on a message of the person: no notification, no unread, no quiet hours. */
export async function react(line: Line, args: LinesReactArgs): Promise<ToolResult> {
  const { book, home } = line;
  if (!book.current || book.current.background)
    throw new Error("react works only in a turn the person started. Use say.");
  const target = book.journal.findLast((e) => e.origin && (!args.message || e.id === args.message));
  if (!target?.origin) throw new Error("Unknown message id.");
  if (args.emoji) target.reaction = args.emoji;
  else delete target.reaction;
  const { channel, reactTo } = target.origin;
  if (channel && reactTo) home.plugins.react(channel, reactTo, args.emoji);
  await book.save("journal");
  return {
    ok: true,
    output: args.emoji ? "Reacted." : "Reaction removed.",
    terminate: args.done,
    ...(args.done ? { data: { kind: "done", summary: "", evidence: [] } } : {}),
  };
}

export function projectedMessages<T extends Event>(line: Line, events: T[]): T[] {
  const receipts = new Map(
    line.book.journal.flatMap((entry) =>
      entry.says.map((say) => [say.id, { say, entry }] as const),
    ),
  );
  return events
    .filter(
      (event) => !["message.delta", "reasoning.delta", "tool_call.progress"].includes(event.type),
    )
    .map((event) => {
      if (event.type === "message.finished") return { ...event, private: true };
      if (event.type !== "tool.finished" || event.call.name !== "say") return event;
      const record = receipts.get(event.call.id);
      if (!record) return event;
      const { say, entry } = record;
      const data = say.result.proactive
        ? {
            ...say.result,
            journal: LinesJournalEntrySchema.parse({ ...entry, toolCallId: say.id }),
          }
        : say.result;
      return { ...event, result: receipt(data, say.args.done) };
    });
}

export async function deliverOnReturn(line: Line) {
  const { book, home } = line;
  if (line.paused || home.presence.quiet(home.settings)) return;
  if (book.channels.awayMessages) {
    home.push(
      book.line,
      book.line.name + ": " + book.channels.awayMessages + " messages while you were away.",
    );
    book.channels.awayMessages = 0;
  }
  for (const item of book.digest.filter((item) => item.callId)) {
    const entry = book.journal.find((e) => e.says.some((s) => s.id === item.callId));
    const say = entry?.says.find((s) => s.id === item.callId);
    if (!entry || !say) continue;
    say.result = { delivered: true, proactive: true };
    entry.decision = "spoke";
    entry.toolCallId ??= say.id;
    deliver(line, entry, say);
    home.options.pool.publish({
      type: "tool.finished",
      sessionId: book.sessionId,
      call: { name: "say", id: say.id, args: say.args },
      result: receipt(say.result, say.args.done),
    });
    book.digest.splice(book.digest.indexOf(item), 1);
  }
  await book.save("channels", "digest", "journal");
}

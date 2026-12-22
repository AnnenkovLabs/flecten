import { z } from "zod";
import type { LinesContext, LinesMessageOrigin } from "../../shared/lines";
import type { ModelChoice } from "../../shared/model-choice";
import { sessionModelOptions } from "../app/session-model-options";
import { VOICE_SHARE_MIN } from "../core/message-time";
import { createSession, type SessionOptions } from "../core/session/session";
import type { Command, Event } from "../core/types";
import { lineTools } from "../tools/lines/tools";
import { Mutex } from "../util/mutex";
import { attached } from "./attachments";
import { iso, minute } from "./files";
import { Approval } from "./inbox";
import type { Journal } from "./ledger";
import type { Line } from "./line";
import { target, voiceProvider } from "./model";

type Run = Extract<Command, { type: "run" }>;
export function configure(line: Line, base: SessionOptions, model: ModelChoice | string | null) {
  const {
    systemParts,
    promptStamp,
    memory,
    skills,
    dictionary,
    subagentRunnerFactory,
    expandPrompt,
    takeSummaryContext,
    ...options
  } = base;
  const selected = target(line.home.options.config(), model);
  return {
    ...options,
    ...sessionModelOptions(selected, line.home.options.provider),
    role: "talker" as const,
    responseFormat: "conversation" as const,
    language: undefined,
    preflight: false,
    critic: false,
    shadowVerify: false,
    loop: { ...options.loop, parallelTools: false },
  };
}

export class Voice {
  private queue = new Mutex();
  private failedProvider = false;
  private fallback = false;
  private started = Promise.resolve();
  private release = () => {};
  constructor(readonly line: Line) {}

  async session(base: SessionOptions, events: Event[]) {
    const { book, memory } = this.line;
    const build = async () => {
      const model = this.fallback ? book.line.fallbackModel : book.line.model;
      const chosen = typeof model === "object" ? model?.reasoning : undefined;
      const config = configure(this.line, base, model);
      return {
        ...config,
        // This is a chat: the person waits for every step. Unless they chose more, deep thinking belongs to the tasks.
        reasoning: chosen
          ? chosen
          : config.reasoning === "none"
            ? ("none" as const)
            : ("low" as const),
        provider: voiceProvider(this.line, config.provider),
        system: await memory.prompt(base.cwd),
        tools: await lineTools(this.line, base),
        takeNotices: () => memory.notices(),
      };
    };
    const handle = createSession(await build(), events);
    handle.subscribe((event) => {
      if (event.type === "question.requested")
        this.line.home.inbox.add(this.line, { question: event.question });
      if (event.type === "question.resolved")
        this.line.home.inbox.clear(book.sessionId, event.resolution.id);
      if (
        event.type === "approval.requested" &&
        ["github", "desktop"].includes(event.approval.tool)
      )
        this.line.home.inbox.add(this.line, { approval: Approval.parse(event.approval) });
      if (event.type === "approval.resolved") this.line.home.inbox.clear(book.sessionId, event.id);
      if (event.type === "message.finished") Object.assign(event, { private: true });
      if (event.type === "context.compacted") memory.compact();
      if (event.type === "error" && ["provider_failed", "provider_limit"].includes(event.code))
        this.failedProvider = true;
      if (event.type === "session.started" || event.type === "steer.applied") {
        const entry = event.queueId
          ? book.journal.findLast((e) => e.id === event.queueId)
          : book.current;
        if (entry?.origin) {
          Object.assign(event, {
            origin: entry.origin,
            context: entry.context,
            channel: entry.channel,
            messageId: entry.id,
          });
          entry.sentAt = event.time?.sentAt;
        }
        if (event.type === "session.started") this.release();
      }
    });
    return {
      ...handle,
      update: () => {},
      send: async (command: Command) => {
        if (command.type === "run") handle.update(await build());
        return handle.send(command);
      },
    };
  }

  async person(command: Run, from: LinesMessageOrigin, context?: LinesContext[]) {
    const { book, home } = this.line;
    // Lines says where a message came from itself, so the share travels with the origin only.
    const { voiceShare: sent, ...rest } = command;
    let run: Run = rest;
    const share = from.voiceShare ?? sent;
    const origin: LinesMessageOrigin =
      share === undefined
        ? from
        : { ...from, voiceShare: share, input: share >= VOICE_SHARE_MIN ? "voice" : "text" };
    // What they did since their last message, fixed now so the prompt prefix never changes. The second
    // of slack keeps the press of Send, reported just after the message, out of the next one.
    const before = book.journal.findLast((e) => e.origin);
    const actions = origin.channel
      ? undefined
      : home.awareness.block(origin.device, before ? Date.parse(before.at) + 1000 : 0);
    const entry = book.entry({
      kind: "message",
      source: origin.channel ?? origin.device,
      decision: "woke",
      reason: "message",
      text: run.prompt,
      context,
      attachments: run.attachments,
      origin,
      channel: origin.channel,
      actions,
      background: false,
    });
    if (!run.prompt.trim() && context?.length)
      run = { ...run, prompt: context.map(attached).join("\n\n") };
    book.channels.unread = 0;
    const activity = home.activity(origin.device, true);
    if (book.current) {
      await this.started;
      if (home.options.pool.busy(book.sessionId)) {
        const { attachments, contexts, inlineImages } = run;
        await Promise.all([
          activity,
          book.save("journal", "channels"),
          home.options.pool.send({
            type: "queue.add",
            sessionId: book.sessionId,
            id: entry.id,
            text: run.prompt,
            mode: "steer",
            ...(attachments?.length ? { attachments } : {}),
            ...(contexts ? { contexts } : {}),
            ...(inlineImages ? { inlineImages } : {}),
          }),
        ]);
        return;
      }
    }
    await Promise.all([activity, this.run(entry, run)]);
  }

  run(entry: Journal, run: Run, due?: number) {
    return this.queue.run(async () => {
      const { home, book, signal } = this.line;
      signal.throwIfAborted();
      if (entry.background && this.line.paused) {
        entry.decision = "skipped";
        entry.reason = "paused";
        await book.save("journal");
        return;
      }
      book.current = entry;
      this.started = new Promise((resolve) => {
        this.release = resolve;
      });
      this.failedProvider = false;
      if (due) run.prompt += late(due);
      try {
        await book.save("journal");
        const execute = async () => {
          const result = await home.options.pool.send({ ...run, sessionId: book.sessionId });
          const parsed = z
            .object({
              stopReason: z.string(),
              budget: z.object({ spent: z.object({ costUsd: z.number().optional() }) }).optional(),
            })
            .parse(result);
          entry.costUsd = (entry.costUsd ?? 0) + (parsed.budget?.spent.costUsd ?? 0);
          entry.costAt = iso();
          return parsed.stopReason;
        };
        let stop = await execute();
        if (this.failedProvider && book.line.fallbackModel && stop === "error") {
          this.fallback = true;
          stop = await execute();
        }
        const first = entry.says.find((s) => s.result.delivered);
        entry.decision = first
          ? "spoke"
          : entry.says.length
            ? "held"
            : stop === "end" || stop === "done"
              ? "silent"
              : "failed";
        entry.toolCallId = first?.id;
      } catch (error) {
        entry.decision = "failed";
        throw error;
      } finally {
        this.release();
        this.fallback = false;
        book.current = undefined;
        await book.save("journal", "channels");
      }
    }, this.line.signal);
  }

  settled() {
    return this.queue.run(async () => {});
  }
}
export function late(due: number) {
  const now = Date.now();
  return now - due > 10 * minute
    ? "\nThis run was due at " +
        new Date(due).toLocaleString() +
        " and started at " +
        new Date(now).toLocaleString() +
        "."
    : "";
}

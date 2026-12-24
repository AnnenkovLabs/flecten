import { DifficultySchema } from "../../shared/difficulty";
import { InlineImagesSchema } from "../../shared/inline-images";
import { LinesMessageOriginSchema } from "../../shared/lines";
import { QuestionAnswerSchema } from "../../shared/question";
import { ChatPostSchema } from "../../shared/subagents";
import { SummaryInteractionSchema } from "../../shared/summary-interaction";
import { ContextReferencesSchema } from "../core/context-reference";
import { MessageSurfaceSchema, VoiceShareSchema } from "../core/message-time";
import type { RoutedCommand } from "../core/types";
import { isReasoningEffort } from "../core/types";
import { projectedMessages } from "../lines/delivery";
import { MoveError } from "../move/error";
import { isObject } from "../util/json";
import type { JournalReplay } from "./event-journal";
import { historyPages } from "./history-pages";
import { delegateSession } from "./line-origin";
import { type CommandInput, flag, optionalId, required, strings, text } from "./server-input";
import type { AppService } from "./service";

export type Reply = Record<string, unknown> | undefined;
export type Handler = (command: CommandInput) => Reply | Promise<Reply>;

export const SESSION_COMMANDS = [
  "approval.allowAll",
  "approval.denyAll",
  "approval.respond",
  "checkpoint.diff",
  "checkpoint.list",
  "checkpoint.restore",
  "context.compact",
  "events.replay",
  "jobs.list",
  "jobs.stop",
  "plan.set",
  "question.dismiss",
  "question.respond",
  "queue.add",
  "queue.edit",
  "queue.remove",
  "queue.send",
  "run",
  "steer",
  "stop",
  "summary.interaction",
  "tool.cancel",
  "subagent.message",
  "subagent.stop",
] as const;
export type SessionCommandType = (typeof SESSION_COMMANDS)[number];

/**
 * Commands of one task: each names its session (`sessionId`) or goes to the focused one,
 * so a window can stop, steer or approve a task while another task runs.
 */
export type RunErrorReporter = (
  message: string,
  context: { sessionId?: string; clientId?: string; code?: string },
) => void;

export function sessionHandlers(
  app: AppService,
  onRunError: RunErrorReporter,
): Record<SessionCommandType, Handler> {
  const readPage = historyPages<JournalReplay>();
  const call = (input: CommandInput, command: RoutedCommand): Promise<unknown> => {
    const sessionId = optionalId(input, "sessionId");
    return app.session.send({ ...command, ...(sessionId ? { sessionId } : {}) } as RoutedCommand);
  };
  const send = async (input: CommandInput, command: RoutedCommand): Promise<Reply> => {
    const result = await call(input, command);
    return {
      result,
      state: await call(input, { type: "status" }),
      ...(command.type === "approval.respond" ? { approval: result } : {}),
    };
  };
  const queue = async (input: CommandInput, mode: "steer" | "queue"): Promise<Reply> => {
    const attachments = strings(input.attachments);
    const contexts = ContextReferencesSchema.parse(input.contexts ?? []);
    const inlineImages = InlineImagesSchema.parse(input.inlineImages ?? []);
    const id = optionalId(input, "id");
    const voiceShare = VoiceShareSchema.optional().parse(input.voiceShare);
    const surface = MessageSurfaceSchema.optional().parse(input.surface);
    const voice = {
      ...(voiceShare === undefined ? {} : { voiceShare }),
      ...(surface === undefined ? {} : { surface }),
    };
    if (app.lines) {
      const line = app.lines.bySession(optionalId(input, "sessionId"));
      const origin = LinesMessageOriginSchema.parse(
        input.origin ?? { device: "desktop", input: "text" },
      );
      app.lines.background(
        line.voice.person(
          {
            type: "run",
            prompt: text(input, "text"),
            attachments,
            contexts,
            inlineImages,
            ...voice,
          },
          origin,
        ),
      );
      return {
        result: {},
        state: await app.session.send({ type: "status", sessionId: line.book.sessionId }),
      };
    }
    return send(input, {
      type: "queue.add",
      text: text(input, "text"),
      mode,
      ...voice,
      ...(attachments.length > 0 ? { attachments } : {}),
      ...(contexts.length > 0 ? { contexts } : {}),
      ...(inlineImages.length ? { inlineImages } : {}),
      ...(id ? { id } : {}),
    });
  };
  const ids = (input: CommandInput): string[] => {
    const list = strings(input.ids);
    if (list.length === 0) throw new Error("ids are required");
    return list;
  };

  return {
    "summary.interaction": (input) => {
      const sessionId = optionalId(input, "sessionId");
      const summaryId = optionalId(input, "summaryId");
      if (!sessionId || !summaryId) throw new Error("sessionId and summaryId are required");
      const interaction = SummaryInteractionSchema.parse(input.interaction);
      app.session.receiveSummaryInteraction(sessionId, summaryId, interaction);
      return undefined;
    },
    stop: (input) => {
      const mode = input.mode;
      if (mode !== undefined && mode !== "graceful" && mode !== "force")
        throw new Error("invalid stop mode");
      if (input.target !== undefined && input.target !== "worker")
        throw new Error("invalid stop target");
      const sessionId = optionalId(input, "sessionId") ?? app.session.getSessionId?.();
      if (sessionId) app.pulls?.requestStop(sessionId, input.target === "worker");
      if (sessionId && input.target !== "worker")
        void app.chats?.stopLed(sessionId).catch((error: unknown) => {
          onRunError(String(error), { sessionId });
        });
      return send(input, {
        type: "stop",
        ...(mode ? { mode } : {}),
        ...(input.target === "worker" ? { target: "worker" as const } : {}),
      });
    },
    steer: (input) => queue(input, "steer"),
    "queue.add": (input) => queue(input, "queue"),
    "queue.edit": (input) => {
      if (typeof input.text !== "string") throw new Error("id and text are required");
      return send(input, { type: "queue.edit", id: required(input, "id"), text: input.text });
    },
    "queue.remove": (input) => send(input, { type: "queue.remove", id: required(input, "id") }),
    "queue.send": (input) => send(input, { type: "queue.send", id: required(input, "id") }),
    "approval.respond": (input) => {
      const decision = input.decision;
      if (
        decision !== "allow_once" &&
        decision !== "allow_session" &&
        decision !== "allow_always" &&
        decision !== "deny"
      ) {
        throw new Error("invalid approval decision");
      }
      if (
        input.feedback !== undefined &&
        (typeof input.feedback !== "string" || input.feedback.length > 10000)
      )
        throw new Error("feedback must be a string up to 10000 characters");
      return send(input, {
        type: "approval.respond",
        id: required(input, "id"),
        decision,
        ...(typeof input.feedback === "string" ? { feedback: input.feedback } : {}),
      });
    },
    "approval.allowAll": (input) => send(input, { type: "approval.allowAll", ids: ids(input) }),
    "approval.denyAll": (input) => send(input, { type: "approval.denyAll", ids: ids(input) }),
    "question.respond": (input) => {
      const answers = QuestionAnswerSchema.array()
        .max(6)
        .parse(input.answers ?? []);
      if (
        input.note !== undefined &&
        (typeof input.note !== "string" || input.note.length > 4000)
      ) {
        throw new Error("note must be a string up to 4000 characters");
      }
      return send(input, {
        type: "question.respond",
        id: required(input, "id"),
        answers,
        ...(typeof input.note === "string" ? { note: input.note } : {}),
      });
    },
    "question.dismiss": (input) => {
      if (
        input.note !== undefined &&
        (typeof input.note !== "string" || input.note.length > 4000)
      ) {
        throw new Error("note must be a string up to 4000 characters");
      }
      return send(input, {
        type: "question.dismiss",
        id: required(input, "id"),
        ...(typeof input.note === "string" ? { note: input.note } : {}),
      });
    },
    "plan.set": async (input) => ({
      plan: await call(input, {
        type: "plan.set",
        active: flag(input, "active"),
        ...(typeof input.approved === "string" ? { approved: input.approved } : {}),
      }),
    }),
    "checkpoint.list": async (input) => ({
      checkpoints: (await call(input, { type: "checkpoint.list" })) ?? [],
    }),
    "checkpoint.diff": async (input) => ({
      diff: await call(input, { type: "checkpoint.diff", id: required(input, "id") }),
    }),
    "checkpoint.restore": async (input) => {
      const target =
        input.target === "before" || input.target === "after" ? input.target : undefined;
      const paths = strings(input.paths);
      const restore = await call(input, {
        type: "checkpoint.restore",
        id: required(input, "id"),
        ...(flag(input, "currentTaskOnly")
          ? { expectedSessionId: required(input, "sessionId") }
          : {}),
        ...(target ? { target } : {}),
        ...(flag(input, "force") ? { force: true } : {}),
        ...(flag(input, "includeProtected") ? { includeProtected: true } : {}),
        ...(paths.length > 0 ? { paths } : {}),
      });
      return { restore };
    },
    "context.compact": async (input) => {
      const focus = typeof input.focus === "string" ? input.focus.trim().slice(0, 2000) : "";
      const action =
        input.action === "cancel" || input.action === "check" ? input.action : undefined;
      const result = await call(input, {
        type: "context.compact",
        ...(focus ? { focus } : {}),
        ...(action ? { action } : {}),
      });
      return isObject(result) ? { ...result } : {};
    },
    "tool.cancel": (input) =>
      send(input, { type: "tool.cancel", callId: required(input, "callId") }),
    "subagent.message": (input) =>
      send(input, { type: "subagent.message", message: ChatPostSchema.parse(input.message) }),
    "subagent.stop": (input) => send(input, { type: "subagent.stop", id: required(input, "id") }),
    "jobs.list": async (input) => {
      const result = await call(input, { type: "jobs.list" });
      return isObject(result) ? { ...result } : { jobs: [] };
    },
    "jobs.stop": async (input) => {
      const result = await call(input, { type: "jobs.stop", id: required(input, "id") });
      return isObject(result) ? { ...result } : { job: null };
    },
    "events.replay": async (input) => {
      const sessionId = optionalId(input, "sessionId");
      if (!sessionId) throw new Error("sessionId is required");
      return {
        replay: await readPage(input, sessionId, () => {
          const replay = app.session.replay(sessionId);
          if (app.lines)
            replay.events = projectedMessages(app.lines.bySession(sessionId), replay.events);
          return replay;
        }),
      };
    },
    run: (input) => {
      const sessionId = optionalId(input, "sessionId");
      const clientId = optionalId(input, "clientId");
      const context = { ...(sessionId ? { sessionId } : {}), ...(clientId ? { clientId } : {}) };
      const report = (error: unknown) =>
        onRunError(error instanceof Error ? error.message : String(error), {
          ...context,
          ...(error instanceof MoveError ? { code: error.code } : {}),
        });
      try {
        const prompt = text(input, "prompt");
        const reasoning = input.reasoning;
        if (reasoning !== undefined && !isReasoningEffort(reasoning)) {
          throw new Error("reasoning is invalid");
        }
        const difficulty = DifficultySchema.optional().parse(input.difficulty);
        const voiceShare = VoiceShareSchema.optional().parse(input.voiceShare);
        const surface = MessageSurfaceSchema.optional().parse(input.surface);
        const attachments = strings(input.attachments);
        const contexts = ContextReferencesSchema.parse(input.contexts ?? []);
        const inlineImages = InlineImagesSchema.parse(input.inlineImages ?? []);
        const run = {
          type: "run" as const,
          prompt,
          ...context,
          ...(reasoning ? { reasoning } : {}),
          ...(difficulty ? { difficulty } : {}),
          ...(voiceShare === undefined ? {} : { voiceShare }),
          ...(surface === undefined ? {} : { surface }),
          ...(flag(input, "resumed") ? { resumed: true } : {}),
          ...(flag(input, "continuation") ? { continuation: true } : {}),
          ...(flag(input, "background") ? { background: true } : {}),
          ...(attachments.length > 0 ? { attachments } : {}),
          ...(contexts.length > 0 ? { contexts } : {}),
          ...(inlineImages.length ? { inlineImages } : {}),
        };
        if (app.lines) {
          const line = app.lines.bySession(sessionId);
          const origin = LinesMessageOriginSchema.parse(
            input.origin ?? { device: "desktop", input: "text" },
          );
          void line.voice.person(run, origin).catch(report);
        } else {
          if (input.origin === "lines" && sessionId) delegateSession(sessionId, input.mode);
          const peers = run.resumed || run.continuation ? undefined : app.agentHost?.peers;
          void (async () => {
            // A note on the chats working alongside travels with the message.
            if (peers) {
              const all = await peers.alongside(sessionId, contexts);
              if (all.length) run.contexts = all;
            }
            await app.session.send(run);
          })().catch(report);
        }
      } catch (error) {
        // Correlated callers receive their single negative response through the dispatcher.
        // Fire-and-forget callers need the same tagged failure as an asynchronous rejection.
        if (input.requestId || (!sessionId && !clientId)) throw error;
        report(error);
      }
      return undefined;
    },
  };
}

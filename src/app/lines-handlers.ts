import { z } from "zod";
import { LinesFeedbackSchema, LinesSnoozeUntilSchema } from "../../shared/lines";
import { LinesActionBatchSchema } from "../../shared/lines-activity";
import { undo } from "../lines/actions";
import { Send } from "../lines/attachments";
import { resolveSkill } from "../lines/proposals";
import { type CommandInput, required } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service";

export const LINES_COMMANDS = [
  "lines.actions",
  "lines.event",
  "lines.feedback",
  "lines.github.comment",
  "lines.github.connect",
  "lines.github.disconnect",
  "lines.github.login",
  "lines.github.pulls",
  "lines.github.state",
  "lines.inbox.respond",
  "lines.line.create",
  "lines.line.delete",
  "lines.line.reorder",
  "lines.line.update",
  "lines.pause",
  "lines.read",
  "lines.resume",
  "lines.send",
  "lines.settings.change",
  "lines.skill.approve",
  "lines.skill.discard",
  "lines.snooze",
  "lines.state",
  "lines.threads.close",
  "lines.threads.save",
  "lines.undo",
  "lines.watches.delete",
  "lines.watches.run",
  "lines.watches.save",
] as const;
export type LinesCommandType = (typeof LINES_COMMANDS)[number];

export function linesHandlers(app: AppService): Record<LinesCommandType, Handler> {
  async function handle(input: CommandInput) {
    const home = app.lines;
    if (!home) throw new Error("Open the Lines workspace for this command.");
    const line = () => home.find(input.lineId);
    const id = () => required(input, "id");
    switch (input.type) {
      case "lines.state":
        return { ...home.state() };
      case "lines.actions":
        await home.observe(LinesActionBatchSchema.parse(input));
        return {};
      case "lines.github.state":
        return { github: await home.github.state() };
      case "lines.github.comment":
        return {
          comment: await home.github.commentOf(
            required(input, "lineId"),
            required(input, "repo"),
            Number(required(input, "id")),
          ),
        };
      case "lines.github.connect":
        return home.github.app.connect();
      case "lines.github.disconnect":
        return home.github.app.disconnect();
      case "lines.github.login":
        await home.github.login(required(input, "login"));
        break;
      case "lines.github.pulls":
        return {
          pulls: await home.github.pulls(required(input, "lineId"), required(input, "repo")),
        };
      case "lines.inbox.respond":
        await home.inbox.respond(required(input, "itemId"), input.response);
        break;
      case "lines.read": {
        const { book } = line();
        const Count = z.number().int().nonnegative();
        const left = Count.parse(input.unread);
        // Messages that arrived after the person looked stay unread.
        const arrived = Math.max(0, book.channels.unread - Count.parse(input.known));
        if (left + arrived < book.channels.unread) {
          book.channels.unread = left + arrived;
          await book.save("channels");
        }
        break;
      }
      case "lines.send": {
        const { text, context, origin, ...media } = Send.parse(input);
        if (context.reduce((n, c) => n + c.text.length, 0) > 20000)
          throw new Error("Too much attached. Select less.");
        home.background(
          line().voice.person({ type: "run", prompt: text, ...media }, origin, context),
        );
        break;
      }
      case "lines.undo":
        await undo(line(), required(input, "entryId"));
        break;
      case "lines.snooze":
        await line().snoozes.set(
          required(input, "toolCallId"),
          LinesSnoozeUntilSchema.parse(input.until),
        );
        break;
      case "lines.settings.change":
        await home.change(input.patch);
        break;
      case "lines.line.create": {
        const { type, requestId, clientId, ...fields } = input;
        return { line: await home.create(fields) };
      }
      case "lines.line.update":
        await home.update(id(), input.patch);
        break;
      case "lines.line.reorder":
        await home.reorder(input.ids);
        break;
      case "lines.line.delete":
        await home.remove(id());
        break;
      case "lines.pause":
      case "lines.resume":
        return {
          results: await home.pause(input.lineId ?? input.id, input.type === "lines.pause"),
        };
      case "lines.threads.save":
        return { thread: await line().book.upsert(input.thread, true, false) };
      case "lines.threads.close":
        await line().book.close(
          id(),
          z.enum(["done", "cancelled"]).parse(input.status),
          required(input, "reason"),
        );
        break;
      case "lines.watches.save":
        return { id: await line().watches.save(input.watch) };
      case "lines.watches.delete":
        await line().watches.remove(id());
        break;
      case "lines.watches.run":
        home.background(line().watches.start(line().watches.get(id()), Date.now()));
        break;
      case "lines.feedback":
        await line().memory.feedback(
          required(input, "toolCallId"),
          LinesFeedbackSchema.parse(input.value),
          z.string().optional().parse(input.reason),
        );
        break;
      case "lines.skill.approve":
      case "lines.skill.discard":
        await resolveSkill(
          line().book,
          required(input, "name"),
          input.type === "lines.skill.approve",
        );
        break;
      case "lines.event":
        await home.relay(input);
        return;
    }
    return {};
  }
  return Object.fromEntries(LINES_COMMANDS.map((name) => [name, handle])) as Record<
    LinesCommandType,
    Handler
  >;
}

import { z } from "zod";
import delegate from "../../../prompts/tool-description-lines-delegate.md" with { type: "text" };
import notesText from "../../../prompts/tool-description-lines-notes.md" with { type: "text" };
import reactText from "../../../prompts/tool-description-lines-react.md" with { type: "text" };
import report from "../../../prompts/tool-description-lines-report.md" with { type: "text" };
import say from "../../../prompts/tool-description-lines-say.md" with { type: "text" };
import skillPropose from "../../../prompts/tool-description-lines-skill_propose.md" with {
  type: "text",
};
import tasks from "../../../prompts/tool-description-lines-tasks.md" with { type: "text" };
import threads from "../../../prompts/tool-description-lines-threads.md" with { type: "text" };
import watch from "../../../prompts/tool-description-lines-watch.md" with { type: "text" };
import { LinesReactArgsSchema, LinesSayArgsSchema } from "../../../shared/lines";
import type { SessionOptions } from "../../core/session/session";
import { action } from "../../lines/actions";
import { react, speak } from "../../lines/delivery";
import { desktopTool } from "../../lines/desktop";
import { githubTool } from "../../lines/github/tool";
import { handOff } from "../../lines/hand-off";
import { compact, ThreadPatch } from "../../lines/ledger";
import type { Line } from "../../lines/line";
import { Proposal, propose } from "../../lines/proposals";
import type { Notes } from "../../lines/scout";
import { Delegate, ReadTasks, TaskRequest } from "../../lines/task-requests";
import { WatchTool } from "../../lines/watches";
import { ToolRegistry } from "../registry";
import { defineTool, type Tool } from "../types";

const Thread = z.object({
  operation: z.enum(["list", "get", "upsert", "close", "hand_off"]),
  to: z.string().optional(),
  note: z.string().optional(),
  id: z.string().optional(),
  thread: ThreadPatch.optional(),
  status: z.enum(["done", "cancelled"]).optional(),
  reason: z.string().optional(),
});
/**
 * What the model is shown. `waitingOn` is listed as required because repair drops a null from an
 * optional field, and here null means nobody; validation still lets an update omit it.
 */
const ThreadParameters = Thread.extend({
  thread: ThreadPatch.required({ waitingOn: true }).optional(),
});
const NEEDS = {
  list: [],
  get: ["id"],
  upsert: ["thread"],
  close: ["id", "status", "reason"],
  hand_off: ["id", "to", "note"],
} as const;
const TASK_TIMEOUT = 36 * 60_000;
const text = (output: string) => ({ ok: true, output });
const field = z.string().min(1);
/** One error that names the operation and every field it lacks. */
function need(args: { operation: string }, names: readonly string[]) {
  const given: Record<string, unknown> = args;
  const missing = names.filter((name) => given[name] === undefined || given[name] === "");
  if (missing.length) throw new Error(`${args.operation} needs ${missing.join(", ")}.`);
}
/** A watch gets only the reading half of a tool, so its description starts by naming that half. */
function reading(tool: Tool): Tool {
  const names = z
    .object({ operation: z.object({ enum: z.string().array() }) })
    .parse(tool.parameters.properties).operation.enum;
  const list = names.slice(0, -1).join(", ") + " and " + names.at(-1);
  return {
    ...tool,
    description: `This run only reads: use operations ${list}.\n\n${tool.description}`,
  };
}
const shared = new Set(["read", "grep", "glob", "web_fetch", "web_search", "atlas"]);

function atlas(tool: Tool, line: Line, scout: boolean) {
  const base = z.object({
    operation: z.string(),
    path: z.string().optional(),
    space: z.string().optional(),
  });
  if (scout)
    return reading(
      defineTool({
        name: "atlas",
        description: tool.description,
        schema: z.object({
          operation: z.enum(["read", "list", "search"]),
          space: z.enum(["personal", "project"]).optional(),
          path: z.string().optional(),
          query: z.string().optional(),
          limit: z.number().optional(),
        }),
        execute: (input, context) => tool.execute(tool.schema.parse(input), context),
      }),
    );
  return {
    ...tool,
    execute: async (args: unknown, context: Parameters<Tool["execute"]>[1]) => {
      const { operation, path, space } = base.parse(args);
      const result = await tool.execute(args, context);
      if (result.ok && operation === "write" && path && space !== "project")
        await line.memory.changed(path, true);
      return result;
    },
  };
}

export async function lineTools(line: Line, options: SessionOptions, notes?: Notes) {
  const { book } = line;
  const tools = options.tools
    .list()
    .filter((t) => shared.has(t.name) || (!notes && ["ask", "module"].includes(t.name)))
    .map((t) => (t.name === "atlas" ? atlas(t, line, !!notes) : t));
  const taskTool = defineTool({
    name: "tasks",
    description: tasks,
    schema: notes
      ? TaskRequest.pick({ project: true, sessionId: true }).extend({ operation: ReadTasks })
      : TaskRequest,
    mutating: !notes,
    timeoutMs: () => TASK_TIMEOUT,
    async execute(args, ctx) {
      return text(await line.tasks.perform(args, ctx.signal));
    },
  });
  tools.push(notes ? reading(taskTool) : taskTool);
  if (notes) {
    if (line.book.line.github) tools.push(reading(githubTool(line, line.home.github, true)));
    tools.push(
      defineTool({
        name: "notes",
        description: notesText,
        mutating: true,
        schema: z.object({
          operation: z.enum(["list", "read", "checkpoint"]),
          path: z.string().optional(),
          text: z.string().optional(),
        }),
        async execute(args, ctx) {
          if (args.operation !== "list") need(args, [args.operation === "read" ? "path" : "text"]);
          if (args.operation === "list") return text((await notes.list()).join("\n"));
          if (args.operation === "read") return text(await notes.read(field.parse(args.path)));
          return text(await notes.checkpoint(field.parse(args.text), ctx.signal));
        },
      }),
      defineTool({
        name: "report",
        description: report,
        mutating: true,
        schema: z.object({ text: field }),
        async execute(args) {
          if (notes.report) throw new Error("Only one report per run.");
          notes.report = args.text;
          return text("Reported.");
        },
      }),
    );
  } else {
    const desktop = await desktopTool(line);
    if (desktop) tools.push(desktop);
    if (line.book.line.github) tools.push(githubTool(line, line.home.github));
    tools.push(
      defineTool({
        name: "say",
        description: say,
        schema: LinesSayArgsSchema,
        mutating: true,
        execute: (args, ctx) => speak(line, field.parse(ctx.callId), args),
      }),
      defineTool({
        name: "react",
        description: reactText,
        schema: LinesReactArgsSchema,
        mutating: true,
        execute: (args) => react(line, args),
      }),
      defineTool({
        name: "threads",
        description: threads,
        schema: Thread,
        parametersSchema: ThreadParameters,
        mutating: true,
        async execute(args) {
          need(args, NEEDS[args.operation]);
          if (args.operation === "list") return text(compact(book.open));
          if (args.operation === "upsert") {
            const previous = book.threads.find((t) => t.id === args.thread?.id);
            const thread = await book.upsert(args.thread, book.current?.background === false);
            await action(
              book,
              thread.title,
              (previous ? "Updated thread: " : "Created thread: ") + thread.title,
              { op: "thread", data: { id: thread.id, previous } },
              { act: previous ? "thread.updated" : "thread.created" },
            );
            return text(compact([thread]));
          }
          const thread = book.thread(field.parse(args.id));
          if (args.operation === "hand_off") {
            await handOff(line, thread, field.parse(args.to), field.parse(args.note));
            return text("Handed over.");
          }
          if (args.operation === "close") {
            const previous = structuredClone(thread);
            await book.close(
              thread.id,
              Thread.shape.status.unwrap().parse(args.status),
              field.parse(args.reason),
            );
            await action(
              book,
              thread.title,
              "Closed " + thread.title + ": " + args.reason,
              { op: "thread", data: { id: thread.id, previous } },
              {
                act: args.status === "done" ? "thread.done" : "thread.cancelled",
                note: args.reason,
              },
            );
          }
          return text(
            [
              compact([thread]),
              thread.description,
              thread.notes,
              "Source: " + thread.source.ref + " " + thread.source.quote,
              "Due: " + (thread.due ?? "none"),
              "Wake: " + (thread.wakeAt ?? "none"),
              "Task: " +
                (thread.task
                  ? `project ${thread.task.project}, sessionId ${thread.task.sessionId}`
                  : "none"),
              "Watch: " + (thread.watchId ?? "none"),
            ].join("\n"),
          );
        },
      }),
      defineTool({
        name: "delegate",
        description: delegate,
        schema: Delegate,
        mutating: true,
        timeoutMs: () => TASK_TIMEOUT,
        async execute(args, ctx) {
          const data = await line.tasks.delegate(args, ctx.signal);
          await line.home.github.bind(line, data.project, data.sessionId);
          return {
            ...text(
              Object.entries(data)
                .map(([k, v]) => "- " + k + ": " + v)
                .join("\n"),
            ),
            data,
          };
        },
      }),
      defineTool({
        name: "watch",
        description: watch,
        schema: WatchTool,
        mutating: true,
        async execute(args) {
          return text(await line.watches.tool(args));
        },
      }),
      defineTool({
        name: "skill_propose",
        description: skillPropose,
        schema: Proposal,
        mutating: true,
        async execute(args, ctx) {
          return text(await propose(book, args, ctx.signal));
        },
      }),
    );
  }
  return new ToolRegistry(tools, {
    limits: options.limits,
    authorize: (tool, context) =>
      options.tools.get(tool.name) ? options.tools.authorize(tool.name, context) : undefined,
  });
}

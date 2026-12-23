import { z } from "zod";
import createDescription from "../../../prompts/agent-tools/schedule_create.md" with {
  type: "text",
};
import deleteDescription from "../../../prompts/agent-tools/schedule_delete.md" with {
  type: "text",
};
import listDescription from "../../../prompts/agent-tools/schedule_list.md" with { type: "text" };
import runDescription from "../../../prompts/agent-tools/schedule_run.md" with { type: "text" };
import updateDescription from "../../../prompts/agent-tools/schedule_update.md" with {
  type: "text",
};
import wakeDescription from "../../../prompts/agent-tools/wake_me_later.md" with { type: "text" };
import { type ScheduleView, ScheduleViewSchema } from "../../../shared/schedule";
import { defineTool, type Tool, type ToolContext } from "../../tools/types";
import { localDateTime } from "../../util/local-time";
import { redact } from "../../util/redact";
import type { AgentHost } from "./host";

const OPEN = "It runs while Flecten is open.";
const chatOf = (context: ToolContext) => context.approvalSessionId ?? context.sessionId;
const roles = ["talker", "worker"] as const;

const id = z.string().min(1).describe("Schedule id from schedule_list");
const fields = {
  title: z.string().min(1).max(120).describe("Short name the user sees in the list"),
  prompt: z.string().min(1).max(8_000).describe("What to do when it runs"),
  cron: z
    .string()
    .min(1)
    .describe("Repeats: five cron fields in the user's local time, numbers only, e.g. 0 9 * * 1-5")
    .optional(),
  at: z
    .string()
    .min(1)
    .describe("Runs once: ISO 8601 with offset, e.g. 2026-12-24T09:00:00+02:00")
    .optional(),
  newChat: z.boolean().describe("A new chat for each run instead of this one").optional(),
  model: z.string().min(1).describe("provider/model for a new chat").optional(),
};

const next = (view: ScheduleView) =>
  view.nextRun ? localDateTime(Date.parse(view.nextRun)) : "none";

function described(view: ScheduleView) {
  const { paused, lastRun } = view;
  return [
    `## ${view.title}`,
    `- id: ${view.id}`,
    view.cron ? `- cron: ${view.cron} (local time)` : `- once${view.wake ? ", a wake-up" : ""}`,
    `- target: ${view.newChat ? "a new chat each run" : `chat ${view.chat}`}`,
    `- enabled: ${view.enabled}`,
    ...(paused
      ? [
          paused.reason === "missed"
            ? "- paused: missed by more than seven days"
            : `- paused: failed three times. ${paused.detail ?? ""}`,
        ]
      : []),
    `- next run: ${next(view)}`,
    ...(lastRun
      ? [
          `- last run: ${lastRun.outcome}, ${localDateTime(Date.parse(lastRun.at))}, chat ${lastRun.chat}`,
        ]
      : []),
    ...(view.model ? [`- model: ${view.model}`] : []),
    `- prompt: ${view.prompt.length > 300 ? `${view.prompt.slice(0, 300)}...` : view.prompt}`,
  ].join("\n");
}

export function scheduleTools(host: AgentHost): Tool[] {
  const save = async (args: Record<string, unknown>) => {
    const reply = await host.command("schedules.save", args);
    return ScheduleViewSchema.parse((reply as { schedule?: unknown } | undefined)?.schedule);
  };
  const act = async (type: "schedules.delete" | "schedules.run", id: string, done: string) => {
    await host.command(type, { id });
    return { ok: true, output: done };
  };
  return [
    defineTool({
      name: "wake_me_later",
      description: wakeDescription.trim(),
      group: "schedule",
      loading: "large",
      roles,
      mutating: false,
      permission: () => null,
      schema: z.strictObject({
        minutes: z.number().int().min(1).max(1440),
        reason: z.string().min(1).max(120).describe("What you wait for, shown to the user"),
        prompt: z.string().min(1).max(8_000).describe("What to check or do when you come back"),
      }),
      async execute({ minutes, reason, prompt }, context) {
        const view = await save({
          sessionId: chatOf(context),
          wake: true,
          title: reason,
          prompt,
          at: new Date(Date.now() + minutes * 60_000).toISOString(),
        });
        return {
          ok: true,
          output: `This chat continues at ${next(view)}, in ${minutes} minutes. ${OPEN} End your turn now.`,
        };
      },
    }),
    defineTool({
      name: "schedule_create",
      description: createDescription.trim(),
      group: "schedule",
      loading: "common",
      roles,
      mutating: true,
      permission: () => "write",
      schema: z.strictObject(fields),
      async execute(args, context) {
        const view = await save({ ...args, sessionId: chatOf(context) });
        return {
          ok: true,
          output: `Saved ${redact(view.title)} (id ${view.id}). Next run: ${next(view)}. ${OPEN}`,
        };
      },
    }),
    defineTool({
      name: "schedule_list",
      description: listDescription.trim(),
      group: "schedule",
      loading: "common",
      roles,
      mutating: false,
      permission: () => "read",
      schema: z.strictObject({}),
      async execute() {
        const reply = await host.command("schedules.list");
        const views = z
          .array(ScheduleViewSchema)
          .parse((reply as { schedules?: unknown } | undefined)?.schedules);
        if (!views.length) return { ok: true, output: "Nothing is scheduled." };
        return {
          ok: true,
          output: redact(views.map(described).join("\n\n")),
          provenance: { source: "file", ref: ".flecten/schedules.json" },
        };
      },
    }),
    defineTool({
      name: "schedule_update",
      description: updateDescription.trim(),
      group: "schedule",
      loading: "rare",
      roles,
      mutating: true,
      permission: () => "write",
      schema: z.strictObject({
        id,
        ...fields,
        title: fields.title.optional(),
        prompt: fields.prompt.optional(),
        enabled: z.boolean().optional(),
      }),
      async execute(args) {
        const view = await save(args);
        return {
          ok: true,
          output: `Updated ${redact(view.title)} (id ${view.id}). Enabled: ${view.enabled}. Next run: ${next(view)}.`,
        };
      },
    }),
    defineTool({
      name: "schedule_delete",
      description: deleteDescription.trim(),
      group: "schedule",
      loading: "rare",
      roles,
      mutating: true,
      permission: () => "write",
      risk: (args) => ({ label: "Delete schedule", detail: args.id }),
      schema: z.strictObject({ id }),
      execute: (args) => act("schedules.delete", args.id, `Deleted schedule ${args.id}.`),
    }),
    defineTool({
      name: "schedule_run",
      description: runDescription.trim(),
      group: "schedule",
      loading: "rare",
      roles,
      mutating: true,
      permission: () => "write",
      schema: z.strictObject({ id }),
      execute: (args) =>
        act("schedules.run", args.id, `Schedule ${args.id} runs as soon as its chat is free.`),
    }),
  ];
}

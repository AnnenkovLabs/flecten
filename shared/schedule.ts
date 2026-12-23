import { z } from "zod";

export const ScheduleOutcomeSchema = z.enum([
  "running",
  "done",
  "failed",
  "stopped",
  "interrupted",
]);

export const ScheduleEntrySchema = z.object({
  id: z.string().min(1),
  title: z.string(),
  prompt: z.string(),
  /** Five fields in local time. An entry has this or `at`. */
  cron: z.string().optional(),
  at: z.string().optional(),
  newChat: z.boolean(),
  /** The one waiting wake-up of a chat. */
  wake: z.boolean(),
  /** The chat that created it, and the target unless `newChat`. */
  chat: z.string().min(1),
  model: z.string().optional(),
  enabled: z.boolean(),
  failures: z.number().int().nonnegative(),
  paused: z
    .object({ reason: z.enum(["failures", "missed"]), detail: z.string().optional() })
    .optional(),
  lastRun: z
    .object({ at: z.string(), chat: z.string(), outcome: ScheduleOutcomeSchema })
    .optional(),
  nextRun: z.string().optional(),
});
export type ScheduleEntry = z.infer<typeof ScheduleEntrySchema>;

/** When an entry runs, ready to be put into words. */
export const ScheduleWhenSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("once"), at: z.string() }),
  /** `days` are 0 (Sunday) to 6. */
  z.object({ kind: z.literal("days"), time: z.string(), days: z.array(z.number().int()) }),
  z.object({ kind: z.literal("monthly"), time: z.string(), day: z.number().int() }),
  z.object({ kind: z.literal("minutes"), every: z.number().int() }),
  z.object({ kind: z.literal("hours"), every: z.number().int(), minute: z.number().int() }),
  z.object({ kind: z.literal("cron"), expression: z.string() }),
]);
export type ScheduleWhen = z.infer<typeof ScheduleWhenSchema>;

export const ScheduleViewSchema = ScheduleEntrySchema.extend({ when: ScheduleWhenSchema });
export type ScheduleView = z.infer<typeof ScheduleViewSchema>;

export const SchedulesEventSchema = z.object({
  type: z.literal("schedules.changed"),
  schedules: z.array(ScheduleViewSchema),
});

/** `schedules.save`: without `id` it creates, with `id` it changes the named fields. */
export const ScheduleSaveSchema = z.object({
  id: z.string().min(1).optional(),
  sessionId: z.string().min(1).optional(),
  title: z.string().trim().min(1).max(120).optional(),
  prompt: z.string().trim().min(1).max(8_000).optional(),
  cron: z.string().trim().min(1).max(120).optional(),
  at: z.iso.datetime({ offset: true, error: "needs an ISO time with an offset" }).optional(),
  newChat: z.boolean().optional(),
  wake: z.boolean().optional(),
  model: z.string().min(1).optional(),
  enabled: z.boolean().optional(),
});
export type ScheduleSave = z.infer<typeof ScheduleSaveSchema>;

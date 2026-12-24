import { z } from "zod";

/** What an entry records, so the interface can say it in the person's language. */
export const LinesActSchema = z.enum([
  "thread.created",
  "thread.updated",
  "thread.done",
  "thread.cancelled",
  "thread.handed",
  "watch.created",
  "watch.updated",
  "watch.deleted",
  "watch.paused",
  "watch.resumed",
  "watch.expired",
  "task.approved",
  "task.finished",
  "task.failed",
  "task.interrupted",
  "task.asked",
  "sandbox.applied",
  "desktop.asked",
  "person.allowed",
  "person.denied",
  "person.answered",
  "person.done",
  "person.cancelled",
  "undone",
]);

/** The reason of an entry whose wake check broke; the line is woken to be safe. */
export const LINES_GATE_FAILED = "gate failed";

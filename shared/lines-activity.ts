import { z } from "zod";
import { LinesDeviceSchema } from "./lines";

/** One thing the person did in Flecten, as the UI reports it. Kept in memory only. */
export const LinesActionSchema = z.object({
  /** Epoch ms on the device's clock; the batch carries its `now` to correct the skew. */
  at: z.number(),
  kind: z.enum(["press", "open", "error", "run"]),
  screen: z.string().max(80),
  region: z.string().max(80).optional(),
  role: z.string().max(40).optional(),
  /** Accessible name, what was opened, the error text or the run's outcome. */
  name: z.string().max(300),
  state: z.string().max(80).optional(),
  disabled: z.boolean().optional(),
  /** For errors: where it happened, so the right line hears of it and its own tasks do not repeat. */
  project: z.string().optional(),
  sessionId: z.string().optional(),
});
export const LinesActionBatchSchema = z.object({
  device: LinesDeviceSchema,
  now: z.number(),
  actions: z.array(LinesActionSchema).max(200),
});

export type LinesAction = z.infer<typeof LinesActionSchema>;
export type LinesActionBatch = z.infer<typeof LinesActionBatchSchema>;

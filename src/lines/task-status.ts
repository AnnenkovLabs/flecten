import { z } from "zod";
import { SessionStateSchema } from "../../shared/session-state";
import { Approval } from "./inbox";

/** What the daemon answers to `status` for one session of a task. */
export const Status = z.object({
  /** The access mode of the computer that runs the task. */
  info: z.object({ accessMode: z.string() }).optional(),
  state: z.object({
    running: z.boolean(),
    phase: z.string().optional(),
    sessionState: SessionStateSchema.optional(),
    worker: z
      .object({
        running: z.boolean(),
        state: SessionStateSchema.optional(),
        watchdog: z.array(z.object({ kind: z.string(), incidentId: z.string() })),
      })
      .optional(),
  }),
});
export const Message = z.looseObject({
  type: z.string(),
  text: z.string().optional(),
  private: z.boolean().optional(),
});

/** The approvals and questions a task really waits on, from its live session state. */
export function pendingOf(status: z.infer<typeof Status>) {
  const states = [status.state.sessionState, status.state.worker?.state];
  return [
    ...states.flatMap((s) => s?.approvals.map((a) => ({ approval: Approval.parse(a) })) ?? []),
    ...states.flatMap((s) => s?.questions?.map((question) => ({ question })) ?? []),
  ];
}

export function changedFiles(events: unknown[]) {
  const paths = new Set<string>();
  for (const item of events) {
    const entry = z.object({ event: z.unknown().optional() }).parse(item);
    const parsed = z
      .object({
        type: z.literal("tool.finished"),
        call: z.object({ name: z.enum(["write", "edit", "apply_patch", "notebook_edit"]) }),
        result: z.object({
          ok: z.literal(true),
          data: z.object({
            path: z.string().optional(),
            files: z.object({ path: z.string() }).array().optional(),
          }),
        }),
      })
      .safeParse(entry.event ?? item);
    if (parsed.success) {
      const { path, files } = parsed.data.result.data;
      if (path) paths.add(path);
      for (const file of files ?? []) paths.add(file.path);
    }
  }
  return paths.size;
}

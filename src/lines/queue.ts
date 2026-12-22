import { z } from "zod";
import { LinesTaskSchema } from "../../shared/lines";
import { iso } from "./files";
import type { Ledger } from "./ledger";
import { createSandbox, removeSandbox } from "./task-sandbox";
import type { Tasks } from "./tasks";

/** A delegated task that has not started because its computer is offline. */
export const Queued = z.object({
  sessionId: z.string(),
  project: z.string(),
  title: z.string(),
  prompt: z.string(),
  sandbox: z.boolean(),
  mode: z.enum(["standard", "sprint", "deep"]).optional(),
  threadId: z.string(),
  computer: z.string(),
  createdAt: LinesTaskSchema.shape.startedAt,
});
export type Queued = z.infer<typeof Queued>;

/** A queued task has no session yet: it can be asked about and stopped, nothing else. */
export async function queuedOperation(
  book: Ledger,
  queue: Queued[],
  item: Queued,
  operation: string,
) {
  if (operation === "status")
    return "Queued: Waiting for " + item.computer + " to come online.\nChanged files: 0";
  if (operation !== "stop") throw new Error("This task is queued and has not started.");
  queue.splice(queue.indexOf(item), 1);
  book.tasks.splice(
    book.tasks.findIndex((t) => t.sessionId === item.sessionId),
    1,
  );
  await book.close(item.threadId, "cancelled", "Stopped before it started.");
  await Promise.all([book.save("tasks"), book.files.save("queue.json", queue)]);
  return "Removed the queued task.";
}

const starting = new WeakSet<Queued>();

export async function startQueued(tasks: Tasks, signal: AbortSignal) {
  const computers = await tasks.computers(signal);
  for (const item of [...tasks.queue]) {
    const computer = computers.find((c) => c.projects.some((p) => p.path === item.project));
    if (!computer?.online) continue;
    const task = tasks.book.tasks.find((t) => t.sessionId === item.sessionId);
    const thread = tasks.book.threads.find((t) => t.id === item.threadId);
    // It stays queued until it runs, so a restart meanwhile loses nothing.
    const queued = () => tasks.queue.includes(item);
    const leave = () => queued() && tasks.queue.splice(tasks.queue.indexOf(item), 1);
    if (!queued() || starting.has(item)) continue;
    starting.add(item);
    try {
      const send = await tasks.connect(item.project, signal);
      const box = item.sandbox
        ? await createSandbox(tasks, item.project, { label: item.title }, signal)
        : undefined;
      if (!queued()) {
        // Stopped while it was starting.
        if (box) await removeSandbox(send, box.sandbox.id);
        continue;
      }
      const sessionId = box?.sessionId ?? "s_" + crypto.randomUUID();
      if (task)
        Object.assign(task, {
          sessionId,
          state: "running",
          updatedAt: iso(),
          ...(box ? { sandboxId: box.sandbox.id } : {}),
        });
      if (thread) {
        thread.task = { project: item.project, sessionId };
        thread.source.ref = item.project + "/" + sessionId;
        thread.notes = (thread.notes + "\n- Started when " + item.computer + " came online.").slice(
          -6000,
        );
      }
      // Before the run, so its first progress already finds the GitHub comment.
      await tasks.renamed(item.project, item.sessionId, sessionId);
      await send("run", { prompt: item.prompt, sessionId, origin: "lines", mode: item.mode });
      leave();
    } catch (error) {
      // The line is stopping: a task that has not started stays queued for the next start.
      if (!queued() || (signal.aborted && task?.state === "queued")) continue;
      leave();
      if (task) Object.assign(task, { state: "failed", updatedAt: iso() });
      if (thread)
        thread.notes = (thread.notes + "\n- Could not start: " + String(error)).slice(-6000);
    } finally {
      starting.delete(item);
    }
    await Promise.all([
      tasks.book.save("tasks", "threads"),
      tasks.book.files.save("queue.json", tasks.queue),
    ]);
  }
}

import { z } from "zod";
import { SandboxRecordSchema } from "../sandbox/registry";
import { abortable } from "../util/abort";
import type { Tasks } from "./tasks";

const Created = z.object({ sandbox: z.object({ id: z.string() }), sessionId: z.string() });

/** Making a sandbox cannot be called off, so one that arrives after the wait ended is removed. */
export async function createSandbox(
  tasks: Tasks,
  project: string,
  args: { label: string; base?: string | undefined },
  signal: AbortSignal,
) {
  const send = await tasks.connect(project, new AbortController().signal);
  const created = send("sandboxes.create", args).then((reply) => Created.parse(reply));
  try {
    return await abortable(created, signal);
  } catch (error) {
    if (signal.aborted)
      void created.then(
        ({ sandbox }) => removeSandbox(send, sandbox.id),
        () => {},
      );
    throw error;
  }
}

/** Best effort: a linked computer keeps its own sandboxes and refuses this. */
export async function removeSandbox(send: Awaited<ReturnType<Tasks["connect"]>>, id: string) {
  await send("sandboxes.remove", { id, force: true }).catch(() => undefined);
}

/** The sandbox of a finished task of this line, on this computer. Running work is never published. */
export async function finishedSandbox(
  tasks: Tasks,
  project: string,
  sandboxId: string,
  signal: AbortSignal,
) {
  const { path, computer } = await tasks.locate(project, signal);
  tasks.check(path);
  const task = tasks.book.tasks.find((t) => t.project === path && t.sandboxId === sandboxId);
  if (
    computer ||
    !task ||
    ["running", "queued", "waiting_answer", "waiting_approval"].includes(task.state)
  )
    throw new Error(
      "Only the sandbox of a finished task of yours, on this computer, can be published.",
    );
  const send = await tasks.connect(path, signal);
  const { sandboxes } = z
    .object({ sandboxes: SandboxRecordSchema.array() })
    .parse(await send("sandboxes.list"));
  const record = sandboxes.find((s) => s.id === sandboxId);
  if (!record) throw new Error("The sandbox is gone.");
  return record;
}

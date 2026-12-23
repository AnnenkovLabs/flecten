import { resolve } from "node:path";
import { z } from "zod";
import type { SessionOptions } from "../core/session/options";
import type { SessionEvent } from "../core/types";
import type { ToolContext } from "../tools/types";

const receipt = z.object({
  checkpointId: z.string().optional(),
  checkpoint: z.object({ id: z.string().optional() }).optional(),
});

/** A model can choose only the last receipt observed from an owning Worker tool. */
export class WorkerRollback {
  checkpointId: string | undefined;
  busy = false;

  observe(event: SessionEvent) {
    if (event.type !== "tool.finished") return;
    if (
      !["bash", "terminal", "write", "edit", "apply_patch", "notebook_edit"].includes(
        event.call.name,
      )
    )
      return;
    const parsed = receipt.safeParse(event.result.data);
    const id = parsed.data?.checkpointId ?? parsed.data?.checkpoint?.id;
    if (id) this.checkpointId = id;
  }

  async restore(id: string, workerId: string, options: SessionOptions, context: ToolContext) {
    const store = options.checkpoints;
    if (this.busy || !store || id !== this.checkpointId || store.cwd !== options.cwd)
      throw new Error("No matching Worker checkpoint");
    this.busy = true;
    try {
      const signal = AbortSignal.any([context.signal, AbortSignal.timeout(15_000)]);
      const manifest = await store.get(id);
      if (manifest.sessionId !== workerId || !manifest.finalizedAt || manifest.gap)
        throw new Error("Checkpoint is incomplete or belongs to another Worker");
      const paths = manifest.files.map((file) => file.path);
      for (const name of paths) {
        signal.throwIfAborted();
        const path = resolve(options.cwd, name);
        const sandbox = options.security?.().sandbox ?? options.sandbox;
        if (sandbox && !(await sandbox.checkWrite(path)).allowed)
          throw new Error("Checkpoint contains a protected path");
        const decision = options.permissions?.check({
          action: "write",
          tool: "write",
          cwd: options.cwd,
          path,
          paths: [path],
          safety: "bounded",
          sessionId: context.sessionId,
        });
        if (decision && decision.policy !== "allow")
          throw new Error("Checkpoint needs separate authorization. Use manual undo.");
      }
      signal.throwIfAborted();
      const result = await store.restore(id, "before", { signal, paths });
      this.checkpointId = undefined;
      return result;
    } finally {
      options.reads?.clear();
      context.reads.clear();
      this.busy = false;
    }
  }
}

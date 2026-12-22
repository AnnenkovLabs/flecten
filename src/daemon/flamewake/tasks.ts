import { z } from "zod";
import { allow, body, notFound } from "../http";
import type { LinesObserver } from "../lines";
import { DaemonError, json } from "../problem";
import type { Flamewake } from "./engine";

const Task = z.object({ lineId: z.string(), from: z.string(), text: z.string().min(1) });

export class DesktopTasks {
  private open = new Map<string, z.infer<typeof Task>>();

  constructor(private lines: LinesObserver) {}

  finish(id: string, ok: boolean, text: string) {
    const task = this.open.get(id);
    if (!task) return;
    this.open.delete(id);
    const state = ok ? "finished" : "failed";
    this.lines.send({
      lineId: task.lineId,
      kind: "task",
      source: "Flamewake",
      state,
      reason: state,
      body: text,
      trust: "relay",
      dedupeKey: id,
      gate: false,
    });
  }

  failAll() {
    for (const id of this.open.keys()) this.finish(id, false, "Flamewake stopped working.");
  }

  async route(engine: Flamewake, request: Request, parts: string[]) {
    const [, , resource, id] = parts;
    if (!resource) {
      allow(request, "GET");
      return json({
        ...engine.status,
        state: engine.history.latest.get("state"),
        tasks: Array.from(this.open, ([id, task]) => ({ id, ...task })),
      });
    }
    if (resource !== "tasks") throw notFound();
    if (id) {
      allow(request, "DELETE");
      if (!this.open.has(id)) throw notFound();
      engine.send({ type: "drop", id });
      return json({});
    }
    allow(request, "POST");
    const parsed = Task.safeParse(await body(request));
    if (!parsed.success) throw new DaemonError(422, "invalid_command", "Invalid desktop task.");
    const task = crypto.randomUUID();
    const { from, text } = parsed.data;
    engine.send({ type: "task", id: task, from, text });
    this.open.set(task, parsed.data);
    return json({ id: task });
  }
}

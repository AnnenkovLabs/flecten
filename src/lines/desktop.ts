import { z } from "zod";
import description from "../../prompts/tool-description-lines-desktop.md" with { type: "text" };
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { FlamewakeStatusSchema, FlamewakeTellSchema } from "../../shared/flamewake";
import { DaemonClient } from "../daemon/client";
import { defineTool } from "../tools/types";
import { action } from "./actions";
import { askPerson } from "./ask-person";
import type { Line } from "./line";

const Args = z.object({
  operation: z.enum(["do", "status", "stop"]),
  text: z.string().optional(),
  id: z.string().optional(),
});
const Task = z.object({ id: z.string(), lineId: z.string(), text: z.string() });
const Status = FlamewakeStatusSchema.extend({
  state: FlamewakeTellSchema.optional(),
  tasks: Task.array(),
});
const route = "/v1/flamewake";
/** Whether this machine can have Flamewake at all. Asked once: the tool list must not move. */
const installed = new WeakMap<Line, boolean>();

export async function desktopTool(line: Line) {
  const record = readDaemonRecord(line.tasks.profile);
  if (!record) return;
  const client = new DaemonClient(record);
  const timeout = (signal: AbortSignal) => AbortSignal.any([signal, AbortSignal.timeout(20_000)]);
  const state = async (signal: AbortSignal) =>
    Status.parse(await client.call("GET", route, undefined, timeout(signal)));
  if (!installed.has(line)) {
    const current = await state(line.signal).catch(() => undefined);
    // No answer keeps the tool and asks again next time.
    if (current) installed.set(line, current.status !== "missing");
  }
  if (installed.get(line) === false) return;

  return defineTool({
    name: "desktop",
    description,
    schema: Args,
    mutating: true,
    async execute({ operation, text, id }, ctx) {
      const { book } = line;
      const { id: lineId, name: from } = book.line;
      if (operation === "do") {
        if (!text) throw new Error("Give the task in text.");
        const { status } = await state(ctx.signal);
        if (status !== "on" && status !== "starting")
          throw new Error("Flamewake is off. It can be switched on in Settings.");
        const target = "Work on your screen: " + text;
        if (book.current?.background !== false)
          await askPerson(ctx, { tool: "desktop", action: "shell", target });
        const data = Task.pick({ id: true }).parse(
          await client.call("POST", route + "/tasks", { lineId, from, text }, timeout(ctx.signal)),
        );
        await action(book, "Flamewake", target, undefined, { act: "desktop.asked", note: text });
        return { ok: true, output: "Task id: " + data.id, data };
      }
      const { status, state: live, tasks } = await state(ctx.signal);
      const own = tasks.filter((task) => task.lineId === lineId);
      if (operation === "stop") {
        if (!own.some((task) => task.id === id)) throw new Error("Unknown desktop task.");
        await client.call("DELETE", route + "/tasks/" + id, undefined, timeout(ctx.signal));
        return { ok: true, output: "Stop requested." };
      }
      const activity = live?.type === "state" ? [live.state, live.text].join(" ").trim() : status;
      return {
        ok: true,
        output: [activity, ...own.map((task) => task.id + ": " + task.text)].join("\n"),
      };
    },
  });
}

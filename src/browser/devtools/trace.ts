import type { CDPSession } from "playwright-core";
import { z } from "zod";

const CATEGORIES = [
  "devtools.timeline",
  "disabled-by-default-devtools.timeline",
  "disabled-by-default-devtools.timeline.stack",
  "v8.execute",
  "blink.user_timing",
  "loading",
];

const TraceEventSchema = z.object({
  name: z.string(),
  ph: z.string(),
  ts: z.number(),
  dur: z.number().optional(),
  pid: z.number(),
  tid: z.number(),
  args: z.record(z.string(), z.unknown()).optional(),
});
export type TraceEvent = z.infer<typeof TraceEventSchema>;

export async function startTrace(cdp: CDPSession): Promise<void> {
  await cdp.send("Tracing.start", {
    transferMode: "ReturnAsStream",
    traceConfig: { includedCategories: CATEGORIES, excludedCategories: ["*"] },
  });
}

/** Ends the trace, writes it to `path` in the DevTools trace format and returns its events. */
export async function stopTrace(cdp: CDPSession, path: string): Promise<TraceEvent[]> {
  const done = new Promise<string | undefined>((resolve) => {
    cdp.once("Tracing.tracingComplete", (event) => resolve(event.stream));
  });
  await cdp.send("Tracing.end");
  const handle = await done;
  if (!handle) throw new Error("Chrome returned no trace. Run the operation again.");
  const writer = Bun.file(path).writer();
  for (;;) {
    const chunk = await cdp.send("IO.read", { handle, size: 1 << 20 });
    writer.write(chunk.base64Encoded ? Buffer.from(chunk.data, "base64") : chunk.data);
    if (chunk.eof) break;
  }
  await writer.end();
  await cdp.send("IO.close", { handle });
  const trace: unknown = await Bun.file(path).json();
  const events = Array.isArray(trace)
    ? trace
    : z.object({ traceEvents: z.array(z.unknown()) }).parse(trace).traceEvents;
  return events.flatMap((event) => {
    const parsed = TraceEventSchema.safeParse(event);
    return parsed.success ? [parsed.data] : [];
  });
}

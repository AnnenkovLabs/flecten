import { z } from "zod";
import { fileName } from "./format";
import type { TraceEvent } from "./trace";

const LONG_US = 50_000;
const SCRIPT = new Set(["FunctionCall", "EvaluateScript", "v8.compile", "v8.evaluateModule"]);
const WORK: Record<string, string> = {
  FunctionCall: "script",
  EvaluateScript: "script",
  "v8.compile": "compile",
  "v8.evaluateModule": "script",
  Layout: "layout",
  UpdateLayoutTree: "style",
  ParseHTML: "parse",
  ParseAuthorStyleSheet: "parse",
  Paint: "paint",
};

const Data = z.object({
  data: z
    .object({
      url: z.string().optional(),
      functionName: z.string().optional(),
      lineNumber: z.number().optional(),
    })
    .optional(),
  beginData: z
    .object({
      stackTrace: z
        .array(z.object({ functionName: z.string(), url: z.string(), lineNumber: z.number() }))
        .optional(),
    })
    .optional(),
});

export interface LongTask {
  /** Milliseconds after the navigation started, or after the recording did. */
  start: number;
  duration: number;
  culprit: string;
  work: string;
}

export interface TraceInsights {
  longTasks: LongTask[];
  /** Total blocking time: what of each long task lies beyond 50 ms. */
  blocking: number;
  forced: { where: string; count: number; total: number }[];
  /** Script time in ms by script address. */
  scripts: Map<string, number>;
}

const data = (event: TraceEvent) => {
  const parsed = Data.safeParse(event.args ?? {});
  return parsed.success ? parsed.data : {};
};

function culprit(event: TraceEvent): string | undefined {
  const call = data(event).data;
  if (!call?.url) return call?.functionName || undefined;
  const line = call.lineNumber === undefined ? "" : `:${call.lineNumber + 1}`;
  return `${call.functionName || "(top level)"} (${fileName(call.url)}${line})`;
}

export function traceInsights(events: readonly TraceEvent[]): TraceInsights {
  const main = new Set(
    events
      .filter((event) => event.name === "thread_name" && event.args?.name === "CrRendererMain")
      .map((event) => `${event.pid}:${event.tid}`),
  );
  const timed = events
    .filter((event) => event.ph === "X" && main.has(`${event.pid}:${event.tid}`))
    .sort((a, b) => a.ts - b.ts);
  const origin =
    events.find(
      (event) => event.name === "navigationStart" && main.has(`${event.pid}:${event.tid}`),
    )?.ts ??
    timed[0]?.ts ??
    0;
  const longTasks: LongTask[] = [];
  const forced = new Map<string, { count: number; total: number }>();
  const scripts = new Map<string, number>();
  let blocking = 0;
  for (const [index, event] of timed.entries()) {
    const duration = event.dur ?? 0;
    if (SCRIPT.has(event.name)) {
      const url = data(event).data?.url;
      if (url) scripts.set(url, (scripts.get(url) ?? 0) + duration / 1_000);
    }
    const stack = data(event).beginData?.stackTrace?.[0];
    // Frames without an address belong to injected scripts, not to the page.
    if (stack?.url && (event.name === "Layout" || event.name === "UpdateLayoutTree")) {
      const where = `${stack.functionName || "(anonymous)"} (${fileName(stack.url)}:${stack.lineNumber})`;
      const known = forced.get(where) ?? { count: 0, total: 0 };
      forced.set(where, { count: known.count + 1, total: known.total + duration / 1_000 });
    }
    if (!event.name.endsWith("RunTask") || duration <= LONG_US) continue;
    blocking += (duration - LONG_US) / 1_000;
    const end = event.ts + duration;
    const work = new Map<string, number>();
    let worst: TraceEvent | undefined;
    for (let next = index + 1; next < timed.length; next += 1) {
      const child = timed[next];
      if (!child || child.ts >= end) break;
      if (child.pid !== event.pid || child.tid !== event.tid) continue;
      const kind = WORK[child.name];
      if (kind) work.set(kind, (work.get(kind) ?? 0) + (child.dur ?? 0) / 1_000);
      if (SCRIPT.has(child.name) && culprit(child) && (child.dur ?? 0) > (worst?.dur ?? 0))
        worst = child;
    }
    longTasks.push({
      start: (event.ts - origin) / 1_000,
      duration: duration / 1_000,
      culprit: (worst && culprit(worst)) ?? "browser work (parsing, style, layout or paint)",
      work: [...work]
        .sort((a, b) => b[1] - a[1])
        .map(([kind, time]) => `${kind} ${Math.round(time)}ms`)
        .join(", "),
    });
  }
  return {
    longTasks: longTasks.sort((a, b) => b.duration - a.duration),
    blocking,
    forced: [...forced]
      .map(([where, value]) => ({ where, ...value }))
      .sort((a, b) => b.total - a.total),
    scripts,
  };
}
